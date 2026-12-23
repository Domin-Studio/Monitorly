//! Executes plugins.
//!
//! Every call gets a fresh instance, so nothing leaks from one call to the next. The guest runs on a
//! blocking thread in small fuel slices; between slices the runtime checks the deadline, which is what
//! stops an endless loop without help from the guest.

use std::{
    future::Future,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    time::{Duration, Instant},
};

use monitorly_core::{Error, Result, now_ms};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::{runtime::Handle, sync::Semaphore};
use wasmi::{
    Caller, Config, Engine, Extern, ExternType, Linker, Module, Store, StoreLimits, StoreLimitsBuilder,
    TypedFunc, TypedResumableCall,
};

use crate::{
    HostServices, HttpRequest, LogLevel, Manifest, Package, Permissions, schema::with_defaults,
    wire::check_output,
};

const IMPORT_MODULE: &str = "monitorly";
/// Longest deadline a caller can ask for.
const MAX_DEADLINE: Duration = Duration::from_secs(120);
/// Headers the guest may not set: they would reroute the request or corrupt its framing.
const FORBIDDEN_HEADERS: [&str; 8] = [
    "host",
    "connection",
    "content-length",
    "transfer-encoding",
    "upgrade",
    "te",
    "trailer",
    "proxy-authorization",
];

/// Resource limits for one call, except the two concurrency limits.
#[derive(Debug, Clone)]
pub struct Limits {
    pub memory_bytes: usize,
    /// Roughly one unit per WebAssembly instruction.
    pub fuel: u64,
    /// Instructions between two deadline checks.
    pub fuel_slice: u64,
    pub max_input: usize,
    pub max_output: usize,
    pub max_host_calls: u32,
    pub max_http_calls: u32,
    pub max_http_response: usize,
    pub max_kv_key: usize,
    pub max_kv_value: usize,
    pub max_log_lines: u32,
    pub max_log_line: usize,
    /// Calls running at once, over all plugins. Bounds memory use together with `memory_bytes`.
    pub concurrency: usize,
    /// Calls running at once for one plugin, so a slow plugin cannot starve the others.
    pub concurrency_per_plugin: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            memory_bytes: 32 * 1024 * 1024,
            fuel: 1_000_000_000,
            fuel_slice: 1_000_000,
            max_input: 1024 * 1024,
            max_output: 1024 * 1024,
            max_host_calls: 1000,
            max_http_calls: 25,
            max_http_response: 2 * 1024 * 1024,
            max_kv_key: 256,
            max_kv_value: 256 * 1024,
            max_log_lines: 100,
            max_log_line: 2000,
            concurrency: 16,
            concurrency_per_plugin: 4,
        }
    }
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum CallError {
    /// The plugin itself reported a failure, e.g. a chat service answered 403.
    #[error("{message}")]
    Failed { message: String, retryable: bool },
    #[error("the plugin does not provide {0}")]
    Unsupported(String),
    #[error("the plugin has not been granted the permission \"{0}\"")]
    NotPermitted(&'static str),
    #[error("the plugin did not finish in time")]
    Timeout,
    #[error("the plugin used more processing time than allowed")]
    OutOfFuel,
    #[error("the plugin crashed: {0}")]
    Crashed(String),
    #[error("the plugin returned an invalid result: {0}")]
    InvalidOutput(String),
    #[error("the input is too large for the plugin")]
    InputTooLarge,
    /// All slots stayed occupied until the deadline.
    #[error("too many plugin calls are running")]
    Busy,
}

impl CallError {
    /// Whether the plugin misbehaved, as opposed to reporting a failure or not having run at all.
    pub fn is_fault(&self) -> bool {
        matches!(self, Self::Timeout | Self::OutOfFuel | Self::Crashed(_) | Self::InvalidOutput(_))
    }

    /// Whether the same call may succeed later.
    pub fn is_retryable(&self) -> bool {
        match self {
            Self::Failed { retryable, .. } => *retryable,
            Self::Timeout | Self::Busy | Self::Crashed(_) => true,
            _ => false,
        }
    }
}

/// Why a host function stopped the guest.
#[derive(Debug, Clone)]
enum HostFault {
    Deadline,
    Violation(&'static str),
}

impl std::fmt::Display for HostFault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Deadline => "deadline exceeded",
            Self::Violation(what) => what,
        })
    }
}

impl std::error::Error for HostFault {}
impl wasmi::errors::HostError for HostFault {}

fn violation(what: &'static str) -> wasmi::Error {
    wasmi::Error::host(HostFault::Violation(what))
}

struct HostState {
    plugin_id: Arc<str>,
    permissions: Arc<Permissions>,
    services: Arc<dyn HostServices>,
    /// Absent during the trial instantiation, which makes no host calls.
    handle: Option<Handle>,
    deadline: Instant,
    limits: Arc<Limits>,
    store_limits: StoreLimits,
    /// Result of the last host call, waiting for the guest to `read` it.
    response: Vec<u8>,
    host_calls: u32,
    http_calls: u32,
    log_lines: u32,
}

/// A compiled plugin with the permissions it was loaded with. Load it again after changing them.
pub struct LoadedPlugin {
    pub manifest: Manifest,
    id: Arc<str>,
    permissions: Arc<Permissions>,
    module: Module,
    slots: Arc<Semaphore>,
    failures: AtomicU32,
}

impl std::fmt::Debug for LoadedPlugin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "LoadedPlugin({} {})", self.id, self.manifest.version)
    }
}

impl LoadedPlugin {
    /// Permissions in effect: requested by the manifest *and* granted.
    pub fn permissions(&self) -> &Permissions {
        &self.permissions
    }

    /// Faults ([`CallError::is_fault`]) since the last call that completed. The server disables a
    /// plugin when this passes its threshold.
    pub fn consecutive_failures(&self) -> u32 {
        self.failures.load(Ordering::Relaxed)
    }

    pub fn reset_failures(&self) {
        self.failures.store(0, Ordering::Relaxed);
    }
}

pub struct Runtime {
    engine: Engine,
    linker: Arc<Linker<HostState>>,
    services: Arc<dyn HostServices>,
    limits: Arc<Limits>,
    slots: Arc<Semaphore>,
}

impl Runtime {
    pub fn new(services: Arc<dyn HostServices>, limits: Limits) -> Self {
        let mut config = Config::default();
        config
            .consume_fuel(true)
            // Without start functions, instantiation cannot run guest code outside the metered call.
            .allow_start_fn(false)
            .ignore_custom_sections(true)
            .wasm_multi_memory(false)
            .wasm_custom_page_sizes(false);
        let engine = Engine::new(&config);
        let linker = Arc::new(build_linker(&engine));
        let slots = Arc::new(Semaphore::new(limits.concurrency.max(1)));
        Self { engine, linker, services, limits: Arc::new(limits), slots }
    }

    /// Validates and compiles a package. Takes CPU time proportional to the module size; call it from
    /// a blocking context for large modules.
    pub fn load(&self, package: &Package, granted: &[String]) -> Result<Arc<LoadedPlugin>> {
        let invalid = |m: String| Error::invalid(format!("the plugin cannot be loaded: {m}"));
        if package.manifest.api_version != crate::API_VERSION {
            return Err(invalid(format!("plugin API {} is not supported", package.manifest.api_version)));
        }
        let module = Module::new(&self.engine, &package.wasm).map_err(|e| invalid(e.to_string()))?;
        for i in module.imports() {
            if i.module() != IMPORT_MODULE || !matches!(i.ty(), ExternType::Func(_)) {
                return Err(invalid(format!(
                    "it imports {}.{}, which Monitorly does not provide",
                    i.module(),
                    i.name()
                )));
            }
        }
        let plugin = LoadedPlugin {
            id: package.manifest.id.as_str().into(),
            permissions: Arc::new(package.manifest.permissions.restrict(granted)),
            manifest: package.manifest.clone(),
            module,
            slots: Arc::new(Semaphore::new(self.limits.concurrency_per_plugin.max(1))),
            failures: AtomicU32::new(0),
        };
        // A trial instantiation finds wrong import types, missing exports and oversized memories now
        // rather than on the first check. It runs no guest code.
        self.instantiate(&plugin, Instant::now(), None).map_err(invalid)?;
        Ok(Arc::new(plugin))
    }

    fn instantiate(
        &self,
        plugin: &LoadedPlugin,
        deadline: Instant,
        handle: Option<Handle>,
    ) -> Result<Guest, String> {
        let state = HostState {
            plugin_id: plugin.id.clone(),
            permissions: plugin.permissions.clone(),
            services: self.services.clone(),
            handle,
            deadline,
            limits: self.limits.clone(),
            store_limits: StoreLimitsBuilder::new()
                .memory_size(self.limits.memory_bytes)
                .table_elements(100_000)
                .instances(1)
                .memories(1)
                .tables(8)
                .build(),
            response: Vec::new(),
            host_calls: 0,
            http_calls: 0,
            log_lines: 0,
        };
        let mut store = Store::new(&self.engine, state);
        store.limiter(|s| &mut s.store_limits);
        // Segment initialisation is metered too.
        store.set_fuel(self.limits.fuel).map_err(|e| e.to_string())?;
        let instance =
            self.linker.instantiate_and_start(&mut store, &plugin.module).map_err(|e| e.to_string())?;
        let missing = |what: &str| format!("it does not export {what}");
        let memory = instance.get_memory(&store, "memory").ok_or_else(|| missing("its memory"))?;
        let alloc = instance
            .get_typed_func(&store, "monitorly_alloc")
            .map_err(|_| missing("monitorly_alloc(i32) -> i32"))?;
        let call = instance
            .get_typed_func(&store, "monitorly_call")
            .map_err(|_| missing("monitorly_call(i32, i32) -> i64"))?;
        store.set_fuel(0).map_err(|e| e.to_string())?;
        Ok(Guest { store, memory, alloc, call, fuel: self.limits.fuel })
    }

    /// Calls a plugin method and returns its checked result. Defaults from the capability's schema are
    /// filled in; validating the configuration is up to whoever stores it. See docs/plugin-development.md for the
    /// payload of each method. `deadline` is relative and covers waiting for a free slot.
    pub async fn call(
        &self,
        plugin: &LoadedPlugin,
        method: &str,
        input: Value,
        settings: &Value,
        deadline: Duration,
    ) -> Result<Value, CallError> {
        let result = self.call_inner(plugin, method, input, settings, deadline).await;
        match &result {
            Err(e) if e.is_fault() => {
                plugin.failures.fetch_add(1, Ordering::Relaxed);
                self.services.log(&plugin.id, LogLevel::Error, &format!("{method}: {e}"));
            }
            Ok(_) | Err(CallError::Failed { .. }) => plugin.reset_failures(),
            Err(_) => {}
        }
        result
    }

    async fn call_inner(
        &self,
        plugin: &LoadedPlugin,
        method: &str,
        mut input: Value,
        settings: &Value,
        deadline: Duration,
    ) -> Result<Value, CallError> {
        let unsupported = || CallError::Unsupported(method.to_owned());
        if method == "event" {
            if !plugin.manifest.permissions.events {
                return Err(unsupported());
            }
        } else {
            let selector = match method {
                "provider.fetch" => "provider",
                "widget.render" => "widget",
                "status.render" => "component",
                "source.fetch" => "source",
                _ => "action",
            };
            let id = input.get(selector).and_then(Value::as_str);
            let capability = plugin.manifest.capability(method, id).ok_or_else(unsupported)?;
            let field = if method == "action.run" { "input" } else { "config" };
            if let (Some(schema), Some(map)) = (capability.schema(), input.as_object_mut()) {
                let config = with_defaults(schema, map.get(field).unwrap_or(&Value::Null));
                map.insert(field.to_owned(), config);
            }
        }
        if method == "event" && !plugin.permissions.events {
            return Err(CallError::NotPermitted("events"));
        }
        if method == "auth.authenticate" && !plugin.permissions.authenticate {
            return Err(CallError::NotPermitted("authenticate"));
        }
        let request = json!({ "method": method, "input": input, "settings": settings }).to_string();
        if request.len() > self.limits.max_input {
            return Err(CallError::InputTooLarge);
        }

        let deadline = Instant::now() + deadline.min(MAX_DEADLINE);
        let acquire = async {
            // Own slot first: waiting for it must not occupy a shared one.
            let own = plugin.slots.clone().acquire_owned().await;
            (own, self.slots.clone().acquire_owned().await)
        };
        let (Ok(own), Ok(shared)) =
            tokio::time::timeout_at(deadline.into(), acquire).await.map_err(|_| CallError::Busy)?
        else {
            return Err(CallError::Busy);
        };
        let mut guest =
            self.instantiate(plugin, deadline, Some(Handle::current())).map_err(CallError::Crashed)?;

        let cancelled = Arc::new(AtomicBool::new(false));
        // Stops the guest at its next slice when the caller drops this future.
        let _guard = CancelOnDrop(cancelled.clone());
        let output = tokio::task::spawn_blocking(move || {
            let _slots = (own, shared);
            guest.run(request.as_bytes(), &cancelled)
        })
        .await
        .map_err(|_| CallError::Crashed("the sandbox failed".into()))??;

        #[derive(Deserialize)]
        #[serde(rename_all = "snake_case")]
        enum Reply {
            Ok(Value),
            Error {
                message: String,
                #[serde(default)]
                retryable: bool,
                #[serde(default)]
                unsupported: bool,
            },
        }
        match serde_json::from_slice(&output).map_err(|e| CallError::InvalidOutput(e.to_string()))? {
            Reply::Ok(v) => check_output(method, v).map_err(CallError::InvalidOutput),
            Reply::Error { unsupported: true, .. } => Err(unsupported()),
            Reply::Error { mut message, retryable, .. } => {
                if let Some((at, _)) = message.char_indices().nth(500) {
                    message.truncate(at);
                }
                Err(CallError::Failed { message, retryable })
            }
        }
    }
}

struct CancelOnDrop(Arc<AtomicBool>);

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

struct Guest {
    store: Store<HostState>,
    memory: wasmi::Memory,
    alloc: TypedFunc<i32, i32>,
    call: TypedFunc<(i32, i32), i64>,
    /// Fuel not yet handed to the store.
    fuel: u64,
}

impl Guest {
    fn run(&mut self, input: &[u8], cancelled: &AtomicBool) -> Result<Vec<u8>, CallError> {
        let outside = || CallError::Crashed("it passed an address outside its memory".into());
        let len = i32::try_from(input.len()).map_err(|_| CallError::InputTooLarge)?;
        let ptr = self.execute(self.alloc, len, cancelled)?;
        self.memory.write(&mut self.store, ptr as u32 as usize, input).map_err(|_| outside())?;
        // The packed result is `pointer << 32 | length`.
        let packed = self.execute(self.call, (ptr, len), cancelled)? as u64;
        let (ptr, len) = ((packed >> 32) as usize, (packed & 0xffff_ffff) as usize);
        let max = self.store.data().limits.max_output;
        if len > max {
            return Err(CallError::InvalidOutput(format!("it is larger than {} KiB", max / 1024)));
        }
        let out = ptr
            .checked_add(len)
            .and_then(|end| self.memory.data(&self.store).get(ptr..end))
            .ok_or_else(outside)?;
        Ok(out.to_vec())
    }

    fn execute<P, R>(
        &mut self,
        func: TypedFunc<P, R>,
        params: P,
        cancelled: &AtomicBool,
    ) -> Result<R, CallError>
    where
        P: wasmi::WasmParams,
        R: wasmi::WasmResults,
    {
        self.refuel(0)?;
        let mut call = func.call_resumable(&mut self.store, params).map_err(|e| crashed(&e))?;
        loop {
            match call {
                TypedResumableCall::Finished(r) => return Ok(r),
                TypedResumableCall::HostTrap(t) => return Err(crashed(t.host_error())),
                TypedResumableCall::OutOfFuel(paused) => {
                    if cancelled.load(Ordering::Relaxed) || Instant::now() >= self.store.data().deadline {
                        return Err(CallError::Timeout);
                    }
                    // One bulk memory instruction can cost more than a slice.
                    self.refuel(paused.required_fuel())?;
                    call = paused.resume(&mut self.store).map_err(|e| crashed(&e))?;
                }
            }
        }
    }

    /// Tops the store up to one slice, or to `required` when that is more.
    fn refuel(&mut self, required: u64) -> Result<(), CallError> {
        let left = self.store.get_fuel().map_err(|e| crashed(&e))?;
        let target = self.store.data().limits.fuel_slice.max(required).max(1);
        let add = target.saturating_sub(left).min(self.fuel);
        if left + add < required.max(1) {
            return Err(CallError::OutOfFuel);
        }
        self.fuel -= add;
        self.store.set_fuel(left + add).map_err(|e| crashed(&e))
    }
}

fn crashed(e: &wasmi::Error) -> CallError {
    if let Some(HostFault::Deadline) = e.downcast_ref::<HostFault>() {
        return CallError::Timeout;
    }
    if e.as_trap_code() == Some(wasmi::TrapCode::OutOfFuel) {
        return CallError::OutOfFuel;
    }
    CallError::Crashed(e.to_string())
}

type HostResult<T> = std::result::Result<T, wasmi::Error>;

fn guest_memory(caller: &Caller<'_, HostState>) -> HostResult<wasmi::Memory> {
    caller.get_export("memory").and_then(Extern::into_memory).ok_or_else(|| violation("it has no memory"))
}

fn read_guest(caller: &Caller<'_, HostState>, ptr: i32, len: i32, max: usize) -> HostResult<Vec<u8>> {
    let (ptr, len) = (ptr as u32 as usize, len as u32 as usize);
    if len > max {
        return Err(violation("it passed too much data to a host function"));
    }
    let memory = guest_memory(caller)?;
    let data = memory.data(caller);
    ptr.checked_add(len)
        .and_then(|end| data.get(ptr..end))
        .map(<[u8]>::to_vec)
        .ok_or_else(|| violation("it passed an address outside its memory"))
}

/// Counts a host call and stops a guest that is out of time or makes too many.
fn enter(caller: &mut Caller<'_, HostState>) -> HostResult<()> {
    let s = caller.data_mut();
    s.host_calls += 1;
    if s.host_calls > s.limits.max_host_calls {
        return Err(violation("it made too many host calls"));
    }
    if Instant::now() >= s.deadline {
        return Err(wasmi::Error::host(HostFault::Deadline));
    }
    Ok(())
}

/// Runs an async service call on this blocking thread, bounded by the deadline.
fn wait<T>(s: &HostState, future: impl Future<Output = T>) -> HostResult<T> {
    let deadline = s.deadline.into();
    let handle = s.handle.as_ref().ok_or_else(|| violation("host calls are not available"))?;
    handle
        // Built inside the runtime context, which the timer needs.
        .block_on(async { tokio::time::timeout_at(deadline, future).await })
        .map_err(|_| wasmi::Error::host(HostFault::Deadline))
}

/// A host function that takes a JSON object and leaves `{"ok": …}` or `{"error": "…"}` for `read`.
/// Errors the guest can handle are values; only violations of the ABI stop it.
fn json_call<A: serde::de::DeserializeOwned>(
    mut caller: Caller<'_, HostState>,
    ptr: i32,
    len: i32,
    f: impl FnOnce(&mut HostState, A) -> HostResult<Result<Value, String>>,
) -> HostResult<i32> {
    enter(&mut caller)?;
    let max = caller.data().limits.max_input;
    let raw = read_guest(&caller, ptr, len, max)?;
    let state = caller.data_mut();
    let result = match serde_json::from_slice(&raw) {
        Ok(args) => f(state, args)?,
        Err(e) => Err(format!("invalid arguments: {e}")),
    };
    let reply = match result {
        Ok(v) => json!({ "ok": v }),
        Err(m) => json!({ "error": m }),
    };
    state.response = reply.to_string().into_bytes();
    i32::try_from(state.response.len()).map_err(|_| violation("a host response was too large"))
}

fn denied(s: &HostState, permission: &str) -> String {
    let message = format!("permission \"{permission}\" has not been granted");
    s.services.log(&s.plugin_id, LogLevel::Warn, &message);
    message
}

fn http(s: &mut HostState, mut request: HttpRequest) -> HostResult<Result<Value, String>> {
    s.http_calls += 1;
    if s.http_calls > s.limits.max_http_calls {
        return Ok(Err(format!("only {} HTTP requests are allowed per call", s.limits.max_http_calls)));
    }
    let url = match url::Url::parse(&request.url) {
        Ok(u) if matches!(u.scheme(), "http" | "https") => u,
        Ok(_) => return Ok(Err("only http and https URLs are supported".into())),
        Err(e) => return Ok(Err(format!("invalid URL: {e}"))),
    };
    if !url.username().is_empty() || url.password().is_some() {
        return Ok(Err("credentials in the URL are not supported; use an Authorization header".into()));
    }
    let host = url.host_str().unwrap_or_default();
    if !s.permissions.allows_host(host) {
        return Ok(Err(denied(s, &format!("http:{host}"))));
    }
    if let Some(h) =
        request.headers.keys().find(|h| FORBIDDEN_HEADERS.contains(&h.to_ascii_lowercase().as_str()))
    {
        return Ok(Err(format!("the header {h} cannot be set")));
    }
    // Forward the URL that was checked, not the text it was parsed from.
    request.url = url.into();
    // Leave the guest a tenth of the remaining time to handle a timeout itself.
    let left = s.deadline.saturating_duration_since(Instant::now()).as_millis() as u64;
    request.timeout_ms = request.timeout_ms.clamp(1, (left * 9 / 10).max(1));
    let allow_private = s.permissions.private_network;
    let response = wait(s, s.services.http(&s.plugin_id, request, allow_private))?;
    Ok(response.and_then(|r| {
        if r.body.len() > s.limits.max_http_response {
            return Err(format!("the response is larger than {} KiB", s.limits.max_http_response / 1024));
        }
        serde_json::to_value(r).map_err(|e| e.to_string())
    }))
}

#[derive(Deserialize)]
struct KeyArgs {
    key: String,
}

#[derive(Deserialize)]
struct SetArgs {
    key: String,
    value: String,
}

#[derive(Deserialize)]
struct SecretArgs {
    name: String,
}

fn storage_check(s: &HostState, key: &str) -> Result<(), String> {
    if !s.permissions.storage {
        return Err(denied(s, "storage"));
    }
    if key.is_empty() || key.len() > s.limits.max_kv_key {
        return Err(format!("keys must have 1 to {} bytes", s.limits.max_kv_key));
    }
    Ok(())
}

fn build_linker(engine: &Engine) -> Linker<HostState> {
    type C<'a> = Caller<'a, HostState>;
    let mut l = Linker::new(engine);
    let mut define = || -> std::result::Result<(), wasmi::errors::LinkerError> {
        l.func_wrap(IMPORT_MODULE, "http", |c: C<'_>, ptr: i32, len: i32| json_call(c, ptr, len, http))?;
        l.func_wrap(IMPORT_MODULE, "kv_get", |c: C<'_>, ptr: i32, len: i32| {
            json_call(c, ptr, len, |s, a: KeyArgs| {
                if let Err(e) = storage_check(s, &a.key) {
                    return Ok(Err(e));
                }
                Ok(wait(s, s.services.kv_get(&s.plugin_id, &a.key))?.map(|v| json!(v)))
            })
        })?;
        l.func_wrap(IMPORT_MODULE, "kv_set", |c: C<'_>, ptr: i32, len: i32| {
            json_call(c, ptr, len, |s, a: SetArgs| {
                if let Err(e) = storage_check(s, &a.key) {
                    return Ok(Err(e));
                }
                if a.value.len() > s.limits.max_kv_value {
                    return Ok(Err(format!("values can have at most {} KiB", s.limits.max_kv_value / 1024)));
                }
                Ok(wait(s, s.services.kv_set(&s.plugin_id, &a.key, a.value))?.map(|()| Value::Null))
            })
        })?;
        l.func_wrap(IMPORT_MODULE, "kv_delete", |c: C<'_>, ptr: i32, len: i32| {
            json_call(c, ptr, len, |s, a: KeyArgs| {
                if let Err(e) = storage_check(s, &a.key) {
                    return Ok(Err(e));
                }
                Ok(wait(s, s.services.kv_delete(&s.plugin_id, &a.key))?.map(|()| Value::Null))
            })
        })?;
        l.func_wrap(IMPORT_MODULE, "secret", |c: C<'_>, ptr: i32, len: i32| {
            json_call(c, ptr, len, |s, a: SecretArgs| {
                if !s.permissions.secrets.contains(&a.name) {
                    return Ok(Err(denied(s, &format!("secret:{}", a.name))));
                }
                Ok(Ok(json!(wait(s, s.services.secret(&s.plugin_id, &a.name))?)))
            })
        })?;
        // Copies the pending response into guest memory and returns the number of bytes.
        l.func_wrap(IMPORT_MODULE, "read", |mut c: C<'_>, ptr: i32, len: i32| -> HostResult<i32> {
            let memory = guest_memory(&c)?;
            let response = std::mem::take(&mut c.data_mut().response);
            let n = response.len().min(len as u32 as usize);
            memory
                .write(&mut c, ptr as u32 as usize, &response[..n])
                .map_err(|_| violation("it passed an address outside its memory"))?;
            Ok(n as i32)
        })?;
        l.func_wrap(
            IMPORT_MODULE,
            "log",
            |mut c: C<'_>, level: i32, ptr: i32, len: i32| -> HostResult<()> {
                enter(&mut c)?;
                let max = c.data().limits.max_log_line;
                // Long lines are cut, not refused: losing the end of a log line should not stop a plugin.
                let raw = read_guest(&c, ptr, (len as u32).min(max as u32) as i32, max)?;
                let s = c.data_mut();
                s.log_lines += 1;
                if s.log_lines <= s.limits.max_log_lines {
                    let level = match level {
                        0 => LogLevel::Debug,
                        2 => LogLevel::Warn,
                        3 => LogLevel::Error,
                        _ => LogLevel::Info,
                    };
                    s.services.log(&s.plugin_id, level, &String::from_utf8_lossy(&raw));
                }
                Ok(())
            },
        )?;
        l.func_wrap(IMPORT_MODULE, "now", |_: C<'_>| now_ms())?;
        l.func_wrap(IMPORT_MODULE, "random", |mut c: C<'_>, ptr: i32, len: i32| -> HostResult<()> {
            enter(&mut c)?;
            let mut buf = [0u8; 256];
            let buf = buf
                .get_mut(..len as u32 as usize)
                .ok_or_else(|| violation("it asked for too much random data"))?;
            getrandom::fill(buf).map_err(|_| violation("random data is not available"))?;
            guest_memory(&c)?
                .write(&mut c, ptr as u32 as usize, buf)
                .map_err(|_| violation("it passed an address outside its memory"))
        })?;
        Ok(())
    };
    define().expect("host function names are distinct");
    l
}
