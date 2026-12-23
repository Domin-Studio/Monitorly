//! `agent.toml`: where the server is, and what it may ask this machine to do.

use std::{
    collections::BTreeMap,
    fmt, fs,
    io::Write,
    net::IpAddr,
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::{Context, Result, bail, ensure};
use ipnet::IpNet;
use serde::Deserialize;
use url::Url;

/// Every kind an agent can execute, see `CheckSpec::agent_capable`.
pub const KINDS: &[&str] = &[
    "http",
    "tcp",
    "udp",
    "ping",
    "dns",
    "tls",
    "domain",
    "websocket",
    "database",
    "game",
    "steps",
    "docker",
    "system",
    "process",
    "script",
];

pub const DEFAULT_RELEASE_URL: &str = "https://api.github.com/repos/Domin-Studio/Monitorly/releases/latest";

/// A token that cannot be printed by accident.
#[derive(Clone, Default, PartialEq, Deserialize)]
#[serde(transparent)]
pub struct Token(String);

impl Token {
    pub fn new(s: impl Into<String>) -> Self {
        Self(s.into())
    }
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Token(hidden)")
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub server: String,
    pub token: Option<Token>,
    pub token_file: Option<PathBuf>,
    /// Permit an unencrypted connection to a server that is not on this machine.
    pub insecure_transport: bool,
    /// PEM file with an additional certificate authority for the server connection.
    pub ca_file: Option<PathBuf>,
    pub state_dir: Option<PathBuf>,
    /// Write the log here instead of to standard error.
    pub log_file: Option<PathBuf>,
    /// Lets the update timer install releases. The agent process itself never replaces its binary.
    pub auto_update: bool,
    pub update_url: String,
    pub policy: Policy,
    pub scripts: BTreeMap<String, Script>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Policy {
    /// `None` permits every kind that the other settings make available.
    pub allowed_kinds: Option<Vec<String>>,
    pub allow_private: bool,
    pub allowed_networks: Vec<IpNet>,
    pub denied_networks: Vec<IpNet>,
    pub max_concurrent: usize,
    pub max_timeout_secs: u64,
    /// Docker socket, e.g. `/var/run/docker.sock`.
    pub docker: Option<String>,
    /// Host metrics and `system` checks.
    pub system: bool,
    /// `process` checks reveal whether a named process runs, so they are opt-in.
    pub process: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Script {
    /// Program and arguments. No shell is involved.
    pub command: Vec<String>,
    #[serde(default)]
    pub timeout_secs: Option<u64>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            server: String::new(),
            token: None,
            token_file: None,
            insecure_transport: false,
            ca_file: None,
            state_dir: None,
            log_file: None,
            auto_update: false,
            update_url: DEFAULT_RELEASE_URL.into(),
            policy: Policy::default(),
            scripts: BTreeMap::new(),
        }
    }
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            allowed_kinds: None,
            allow_private: true,
            allowed_networks: vec![],
            denied_networks: vec![],
            max_concurrent: 32,
            max_timeout_secs: 120,
            docker: None,
            system: true,
            process: false,
        }
    }
}

impl Policy {
    pub fn max_timeout(&self) -> Duration {
        Duration::from_secs(self.max_timeout_secs)
    }
}

/// Values taken from the environment, separated out so tests need not change process state.
#[derive(Debug, Default)]
pub struct Overrides {
    pub server: Option<String>,
    pub token: Option<String>,
    pub token_file: Option<PathBuf>,
    pub state_dir: Option<PathBuf>,
}

impl Overrides {
    pub fn from_env() -> Self {
        let var = |n: &str| std::env::var(n).ok().filter(|v| !v.trim().is_empty());
        Self {
            server: var("MONITORLY_AGENT_SERVER"),
            token: var("MONITORLY_AGENT_TOKEN"),
            token_file: var("MONITORLY_AGENT_TOKEN_FILE").map(Into::into),
            state_dir: var("MONITORLY_AGENT_STATE_DIR").map(Into::into),
        }
    }
}

pub fn default_path() -> PathBuf {
    if cfg!(windows) { program_data().join("agent.toml") } else { "/etc/monitorly/agent.toml".into() }
}

fn program_data() -> PathBuf {
    std::env::var_os("ProgramData").map_or_else(|| "C:\\ProgramData".into(), PathBuf::from).join("Monitorly")
}

impl Config {
    /// Reads, completes and validates the configuration. A missing file is fine when the environment
    /// supplies the server and token, which is how containers are usually configured.
    pub fn load(path: &Path, env: Overrides) -> Result<Self> {
        let mut c = match fs::read_to_string(path) {
            Ok(text) => Self::parse(&text).with_context(|| format!("{} is not valid", path.display()))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                ensure!(
                    env.server.is_some() && (env.token.is_some() || env.token_file.is_some()),
                    "{} does not exist. Create it with `monitorly-agent init`, or set \
                     MONITORLY_AGENT_SERVER and MONITORLY_AGENT_TOKEN.",
                    path.display()
                );
                Self::default()
            }
            Err(e) => return Err(e).with_context(|| format!("could not read {}", path.display())),
        };
        c.apply(env)?;
        c.validate()?;
        Ok(c)
    }

    /// The parser's own message quotes the offending line, which could be the token.
    pub fn parse(text: &str) -> Result<Self> {
        toml::from_str(text).map_err(|e| {
            let line = e.span().map_or(1, |s| text[..s.start.min(text.len())].matches('\n').count() + 1);
            anyhow::anyhow!("line {line}: {}", e.message())
        })
    }

    fn apply(&mut self, env: Overrides) -> Result<()> {
        if let Some(s) = env.server {
            self.server = s;
        }
        if let Some(t) = env.token {
            (self.token, self.token_file) = (Some(Token(t)), None);
        } else if let Some(f) = env.token_file {
            (self.token, self.token_file) = (None, Some(f));
        }
        if env.state_dir.is_some() {
            self.state_dir = env.state_dir;
        }
        match (&self.token, &self.token_file) {
            (Some(_), Some(_)) => bail!("set either `token` or `token_file`, not both"),
            (None, Some(f)) => {
                let t = fs::read_to_string(f)
                    .with_context(|| format!("could not read the token file {}", f.display()))?;
                self.token = Some(Token(t.trim().to_owned()));
            }
            (Some(t), None) => self.token = Some(Token(t.0.trim().to_owned())),
            (None, None) => bail!("no token is set; add `token` or `token_file`"),
        }
        Ok(())
    }

    fn validate(&self) -> Result<()> {
        self.connect_url()?;
        let t = self.token();
        ensure!(
            t.starts_with("mag_") && t.len() <= 256 && t.bytes().all(|b| b.is_ascii_graphic()),
            "the token is not an agent token; agent tokens start with `mag_` and are shown when the agent \
             is created in the dashboard"
        );
        let p = &self.policy;
        ensure!((1..=1024).contains(&p.max_concurrent), "policy.max_concurrent must be between 1 and 1024");
        ensure!(
            (1..=3600).contains(&p.max_timeout_secs),
            "policy.max_timeout_secs must be between 1 and 3600"
        );
        for k in p.allowed_kinds.iter().flatten() {
            ensure!(
                KINDS.contains(&k.as_str()),
                "policy.allowed_kinds: `{k}` is not a check an agent can run. Known kinds: {}",
                KINDS.join(", ")
            );
        }
        for (name, s) in &self.scripts {
            ensure!(
                !name.is_empty()
                    && name.len() <= 64
                    && name.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c)),
                "scripts.{name}: use at most 64 letters, digits, dots, dashes and underscores"
            );
            let Some(program) = s.command.first() else { bail!("scripts.{name}: `command` is empty") };
            ensure!(
                Path::new(program).is_absolute(),
                "scripts.{name}: the program must be an absolute path, not `{program}`"
            );
            ensure!(s.timeout_secs != Some(0), "scripts.{name}: timeout_secs must be at least 1");
        }
        let u = Url::parse(&self.update_url).context("update_url is not a valid URL")?;
        ensure!(
            u.scheme() == "https" || (u.scheme() == "http" && is_loopback(&u)),
            "update_url must start with https://"
        );
        Ok(())
    }

    pub fn token(&self) -> &str {
        self.token.as_ref().map_or("", Token::expose)
    }

    /// Turns the configured address into the WebSocket endpoint and refuses to expose the token.
    pub fn connect_url(&self) -> Result<Url> {
        ensure!(!self.server.trim().is_empty(), "`server` is not set, e.g. https://monitorly.example.com");
        let mut u = Url::parse(self.server.trim())
            .with_context(|| format!("`server` is not a valid URL: {}", self.server))?;
        let scheme = match u.scheme() {
            "https" | "wss" => "wss",
            "http" | "ws" => "ws",
            other => bail!("`server` must start with https://, not {other}://"),
        };
        ensure!(u.host_str().is_some_and(|h| !h.is_empty()), "`server` has no host name");
        ensure!(
            u.username().is_empty() && u.password().is_none(),
            "`server` must not contain a user name or password"
        );
        if scheme == "ws" && !is_loopback(&u) && !self.insecure_transport {
            bail!(
                "`server` uses an unencrypted connection, which would expose the token and check \
                 credentials. Use https://, or set `insecure_transport = true` if the network is trusted."
            );
        }
        // `set_scheme` refuses to cross between special and other schemes, but all four are special.
        u.set_scheme(scheme).map_err(|()| anyhow::anyhow!("`server` is not a valid URL"))?;
        u.set_query(None);
        u.set_fragment(None);
        if !u.path().ends_with("/api/v1/agent/connect") {
            let path = format!("{}/api/v1/agent/connect", u.path().trim_end_matches('/'));
            u.set_path(&path);
        }
        Ok(u)
    }

    /// Kinds the server may use: the allow list, minus anything this machine does not offer.
    pub fn effective_kinds(&self) -> Vec<String> {
        let p = &self.policy;
        KINDS
            .iter()
            .filter(|k| p.allowed_kinds.as_ref().is_none_or(|a| a.iter().any(|a| a == *k)))
            .filter(|k| match **k {
                "docker" => p.docker.is_some(),
                "system" => p.system,
                "process" => p.process,
                "script" => !self.scripts.is_empty(),
                _ => true,
            })
            .map(|k| (*k).to_owned())
            .collect()
    }

    /// Shared by the service and by `status`, which often runs as a different user.
    pub fn state_dir(&self) -> PathBuf {
        if let Some(d) = &self.state_dir {
            return d.clone();
        }
        let system = if cfg!(windows) {
            program_data().join("state")
        } else {
            PathBuf::from("/var/lib/monitorly-agent")
        };
        if system.is_dir() {
            return system;
        }
        let var = |n: &str| std::env::var_os(n).filter(|v| !v.is_empty()).map(PathBuf::from);
        let base = if cfg!(windows) {
            var("LOCALAPPDATA")
        } else {
            var("XDG_STATE_HOME").or_else(|| var("HOME").map(|h| h.join(".local/state")))
        };
        base.unwrap_or_else(std::env::temp_dir).join("monitorly-agent")
    }

    /// Problems worth fixing that do not prevent the agent from running.
    pub fn warnings(&self, path: &Path) -> Vec<String> {
        let mut out = Vec::new();
        for f in [Some(path), self.token_file.as_deref()].into_iter().flatten() {
            if mode(f).is_some_and(|m| m & 0o004 != 0) {
                out.push(format!(
                    "{} can be read by every user on this machine; run: chmod 600 {}",
                    f.display(),
                    f.display()
                ));
            }
        }
        for (name, s) in &self.scripts {
            for arg in s.command.iter().map(Path::new).filter(|a| a.is_absolute()) {
                if mode(arg).is_some_and(|m| m & 0o002 != 0) {
                    out.push(format!("scripts.{name}: {} can be changed by every user", arg.display()));
                }
            }
            if s.command.first().is_some_and(|p| !Path::new(p).exists()) {
                out.push(format!("scripts.{name}: {} does not exist", s.command[0]));
            }
        }
        if let Ok(u) = self.connect_url()
            && u.scheme() == "ws"
            && !is_loopback(&u)
        {
            out.push("the connection to the server is not encrypted (insecure_transport = true)".into());
        }
        for k in self.policy.allowed_kinds.iter().flatten() {
            let missing = match k.as_str() {
                "docker" if self.policy.docker.is_none() => "policy.docker is not set",
                "system" if !self.policy.system => "policy.system is false",
                "process" if !self.policy.process => "policy.process is false",
                "script" if self.scripts.is_empty() => "no [scripts.<name>] is defined",
                _ => continue,
            };
            out.push(format!("policy.allowed_kinds contains `{k}`, but {missing}"));
        }
        out
    }
}

pub(crate) fn is_loopback(u: &Url) -> bool {
    match u.host() {
        Some(url::Host::Domain(d)) => d.eq_ignore_ascii_case("localhost"),
        Some(url::Host::Ipv4(ip)) => IpAddr::V4(ip).is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    }
}

#[cfg(unix)]
fn mode(p: &Path) -> Option<u32> {
    use std::os::unix::fs::MetadataExt;
    // Symbolic links are followed: the target's mode is what counts.
    fs::metadata(p).ok().map(|m| m.mode())
}
#[cfg(not(unix))]
fn mode(_: &Path) -> Option<u32> {
    None
}

/// Answers collected by `monitorly-agent init`.
#[derive(Debug, Default)]
pub struct Init {
    pub server: String,
    pub token: String,
    pub docker: Option<String>,
    pub process: bool,
    pub insecure_transport: bool,
    pub log_file: Option<PathBuf>,
}

impl Init {
    pub fn render(&self) -> String {
        let q = |s: &str| toml::Value::String(s.to_owned()).to_string();
        let docker = match &self.docker {
            Some(d) => format!("docker = {}", q(d)),
            None => "# docker = \"/var/run/docker.sock\"".into(),
        };
        let insecure = if self.insecure_transport {
            "\n# The server is reached without encryption. Only acceptable on a trusted network.\ninsecure_transport = true\n"
        } else {
            ""
        };
        let log = match &self.log_file {
            Some(f) => format!(
                "\n# Rotated at 5 MiB; one older file is kept.\nlog_file = {}\n",
                q(&f.to_string_lossy())
            ),
            None => String::new(),
        };
        format!(
            r#"# Monitorly agent. Reference: docs/agents.md
# This file contains a credential: keep it readable by the agent only.

server = {server}
token = {token}
{insecure}{log}
# Let the update timer install new signed releases.
auto_update = false

# What the server may ask this machine to do. Only this file can widen it.
[policy]
# Permitted check kinds. Leave it out to permit all kinds that are available.
# allowed_kinds = ["http", "tcp", "ping", "dns", "tls", "system"]

# Checks may reach private addresses. Cloud metadata services are always blocked.
allow_private = true
# denied_networks = ["10.0.99.0/24"]

max_concurrent = 32

# Host metrics (CPU, memory, disks, network) and `system` checks.
system = true
# `process` checks: tell the server whether a named process is running.
process = {process}
# `docker` checks. Access to this socket is equivalent to root on this machine.
{docker}

# Scripts the server may start by name. It never sees or supplies the command.
# [scripts.backup-age]
# command = ["/usr/local/bin/check-backup-age", "--max-hours", "26"]
# timeout_secs = 30
"#,
            server = q(&self.server),
            token = q(&self.token),
            process = self.process,
        )
    }

    /// Writes the file for its owner only. An existing file is kept unless `force` is set.
    pub fn write(&self, path: &Path, force: bool) -> Result<()> {
        let text = self.render();
        let mut c = Config::parse(&text)?;
        c.apply(Overrides::default())?;
        c.validate()?;
        ensure!(force || !path.exists(), "{} already exists; use --force to replace it", path.display());
        write_private(path, text.as_bytes())
    }
}

/// Atomically writes a file that only its owner can read, from the moment it exists.
pub fn write_private(path: &Path, data: &[u8]) -> Result<()> {
    let dir = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    fs::create_dir_all(dir).with_context(|| format!("could not create {}", dir.display()))?;
    let err = || format!("could not write {}", path.display());
    // tempfile creates files with mode 0600.
    let mut tmp = tempfile::NamedTempFile::new_in(dir).with_context(err)?;
    restrict_acl(tmp.path());
    tmp.write_all(data).with_context(err)?;
    tmp.as_file().sync_all().with_context(err)?;
    tmp.persist(path).map_err(|e| e.error).with_context(err)?;
    Ok(())
}

/// `%ProgramData%` is readable by every user, and the standard library cannot edit Windows ACLs.
#[cfg(windows)]
fn restrict_acl(path: &Path) {
    let system32 = std::env::var_os("SystemRoot").map_or_else(|| "C:\\Windows".into(), PathBuf::from);
    let user = format!(
        "{}\\{}:F",
        std::env::var("USERDOMAIN").unwrap_or_default(),
        std::env::var("USERNAME").unwrap_or_default()
    );
    let ok = std::process::Command::new(system32.join("System32\\icacls.exe"))
        .arg(path)
        .args(["/inheritance:r", "/grant:r", "*S-1-5-18:F", "*S-1-5-32-544:F", &user])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    if !ok {
        eprintln!("warning: could not restrict access to {}; check its permissions", path.display());
    }
}
#[cfg(not(windows))]
fn restrict_acl(_: &Path) {}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKEN: &str = "mag_abcdefghijklmnopqrstuvwxyz0123456789";

    fn cfg(extra: &str) -> Result<Config> {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("agent.toml");
        fs::write(&p, format!("server = \"https://m.example.com\"\ntoken = \"{TOKEN}\"\n{extra}")).unwrap();
        Config::load(&p, Overrides::default())
    }

    fn url(server: &str, insecure: bool) -> Result<String> {
        let c = Config { server: server.into(), insecure_transport: insecure, ..Config::default() };
        c.connect_url().map(|u| u.to_string())
    }

    #[test]
    fn server_address_becomes_the_endpoint() {
        assert_eq!(url("https://m.example.com", false).unwrap(), "wss://m.example.com/api/v1/agent/connect");
        assert_eq!(url("https://x.com/mon/", false).unwrap(), "wss://x.com/mon/api/v1/agent/connect");
        assert_eq!(
            url("wss://x.com:8443/api/v1/agent/connect", false).unwrap(),
            "wss://x.com:8443/api/v1/agent/connect"
        );
        assert_eq!(url("http://127.0.0.1:3000", false).unwrap(), "ws://127.0.0.1:3000/api/v1/agent/connect");
        assert_eq!(url("ws://[::1]:3000", false).unwrap(), "ws://[::1]:3000/api/v1/agent/connect");
    }

    #[test]
    fn plain_transport_needs_consent() {
        assert!(url("http://10.0.0.5:3000", false).unwrap_err().to_string().contains("insecure_transport"));
        assert!(url("ws://localhost.evil.com", false).is_err());
        assert!(url("http://10.0.0.5:3000", true).is_ok());
        for bad in ["", "m.example.com", "ftp://x", "https://u:p@x.com"] {
            assert!(url(bad, true).is_err(), "{bad}");
        }
    }

    #[test]
    fn defaults_are_strict_about_local_access() {
        let c = cfg("").unwrap();
        let kinds = c.effective_kinds();
        assert!(kinds.contains(&"http".into()) && kinds.contains(&"system".into()));
        for k in ["docker", "process", "script"] {
            assert!(!kinds.contains(&k.into()), "{k}");
        }
        assert!(c.policy.allow_private && !c.auto_update);
    }

    #[test]
    fn allowed_kinds_are_intersected_with_what_is_available() {
        let c = cfg("[policy]\nallowed_kinds = [\"http\", \"docker\", \"script\"]\n").unwrap();
        assert_eq!(c.effective_kinds(), ["http"]);
        assert_eq!(c.warnings(Path::new("missing")).len(), 2);
    }

    #[test]
    fn mistakes_are_rejected() {
        let abs = if cfg!(windows) { "C:/x.exe" } else { "/x" };
        for (bad, hint) in [
            ("polcy = 1".to_owned(), "polcy"),
            ("[policy]\nallow_privat = true".into(), "allow_privat"),
            ("[policy]\nallowed_kinds = [\"htp\"]".into(), "htp"),
            ("[policy]\nallowed_kinds = [\"heartbeat\"]".into(), "heartbeat"),
            ("[policy]\nmax_concurrent = 0".into(), "max_concurrent"),
            ("[policy]\ndenied_networks = [\"10.0.0.0/99\"]".into(), "line"),
            ("[scripts.a]\ncommand = []".into(), "empty"),
            ("[scripts.a]\ncommand = [\"ls\"]".into(), "absolute"),
            (format!("[scripts.a]\ncommand = [\"{abs}\"]\ntimeout_secs = 0"), "timeout_secs"),
            ("token_file = \"x\"".into(), "either"),
            ("update_url = \"http://example.com/x\"".into(), "https"),
        ] {
            let e = format!("{:#}", cfg(&bad).unwrap_err());
            assert!(e.contains(hint), "{bad}: {e}");
        }
    }

    #[test]
    fn parse_errors_do_not_echo_the_token() {
        let e = Config::parse(&format!("server = \"x\"\ntoken = \"{TOKEN}")).unwrap_err().to_string();
        assert!(e.starts_with("line 2") && !e.contains(TOKEN), "{e}");
        assert!(!format!("{:?}", cfg("").unwrap()).contains(TOKEN));
    }

    #[test]
    fn environment_overrides_and_replaces_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("none.toml");
        assert!(Config::load(&missing, Overrides::default()).is_err());
        let c = Config::load(
            &missing,
            Overrides {
                server: Some("https://env.example.com".into()),
                token: Some(format!(" {TOKEN}\n")),
                ..Overrides::default()
            },
        )
        .unwrap();
        assert_eq!((c.server.as_str(), c.token()), ("https://env.example.com", TOKEN));

        let tf = dir.path().join("token");
        fs::write(&tf, format!("{TOKEN}\n")).unwrap();
        let p = dir.path().join("agent.toml");
        fs::write(&p, "server = \"https://m.example.com\"\ntoken = \"mag_file\"").unwrap();
        let c = Config::load(&p, Overrides { token_file: Some(tf), ..Overrides::default() }).unwrap();
        assert_eq!(c.token(), TOKEN);
        let e = Config::load(&p, Overrides { token: Some("mly_wrong".into()), ..Overrides::default() });
        assert!(!format!("{:#}", e.unwrap_err()).contains("mly_wrong"));
    }

    #[test]
    fn init_writes_a_loadable_private_file_once() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("etc/agent.toml");
        let init = Init {
            server: "https://m.example.com".into(),
            token: TOKEN.into(),
            docker: Some("/var/run/docker.sock".into()),
            process: true,
            insecure_transport: false,
            log_file: Some("C:\\logs\\agent.log".into()),
        };
        init.write(&p, false).unwrap();
        let c = Config::load(&p, Overrides::default()).unwrap();
        assert!(c.effective_kinds().iter().any(|k| k == "docker") && c.policy.process);
        assert_eq!(c.log_file, init.log_file);
        assert!(init.write(&p, false).is_err());
        init.write(&p, true).unwrap();
        assert!(c.warnings(&p).is_empty());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(mode(&p).unwrap() & 0o777, 0o600);
            fs::set_permissions(&p, fs::Permissions::from_mode(0o644)).unwrap();
            assert_eq!(c.warnings(&p).len(), 1);
        }
        let injected = Init { server: "https://x.com\"\nauto_update = true\n#".into(), ..init };
        assert!(injected.write(&dir.path().join("b.toml"), false).is_err());
    }
}
