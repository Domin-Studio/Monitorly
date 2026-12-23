//! Check executors for every monitor type.
//!
//! The server and the agent share this crate. A [`Checker`] turns a [`CheckSpec`] into a
//! [`CheckOutcome`] and never fails itself: whatever goes wrong becomes a `Down` outcome with a
//! [`FailureKind`] and one short, specific sentence.
//!
//! Connections to user-chosen targets are resolved through the caller's [`NetPolicy`] and opened to the
//! addresses it returned. Checks that read the local machine need the matching [`LocalAccess`] switch.

mod assertion;
mod database;
mod dns;
mod docker;
mod domain;
mod game;
mod http;
mod net;
mod ping;
mod script;
mod socket;
mod system;
mod tls;

use std::{
    collections::BTreeMap,
    panic::AssertUnwindSafe,
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

use futures_util::FutureExt;
use monitorly_core::{
    agent::HostMetrics,
    check::{CheckOutcome, CheckSpec, FailureKind},
};
use monitorly_security::NetPolicy;
use serde::{Deserialize, Serialize};

pub use net::LOCAL_LIMIT;
pub use rustls::pki_types::CertificateDer;

use crate::net::Fail;

/// Everything a check needs besides its specification.
#[derive(Debug, Clone)]
pub struct CheckContext {
    pub policy: NetPolicy,
    /// Upper bound for the whole check, including name resolution.
    pub timeout: Duration,
    pub local: LocalAccess,
}

/// What the machine's operator allows. The default, used by the server, allows nothing.
#[derive(Debug, Default, Clone)]
pub struct LocalAccess {
    /// Docker endpoint: a Unix socket path, `npipe:////./pipe/docker_engine` or `http://host:port`.
    pub docker: Option<String>,
    pub system: bool,
    pub process: bool,
    pub scripts: BTreeMap<String, LocalScript>,
}

/// A script declared by the operator. Checks refer to it by name and cannot pass arguments.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalScript {
    /// Program and arguments. Executed directly, never through a shell.
    pub command: Vec<String>,
    #[serde(default)]
    pub timeout_secs: Option<u64>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
}

/// Runs checks. Clones share the trust store, the RDAP cache and the host sampler.
#[derive(Clone)]
pub struct Checker {
    inner: Arc<Inner>,
}

struct Inner {
    tls: net::Trust,
    rdap: domain::Rdap,
    sampler: Arc<system::Sampler>,
}

impl Default for Checker {
    fn default() -> Self {
        Self::new()
    }
}

/// State of one running check.
pub(crate) struct Run<'a> {
    pub policy: &'a NetPolicy,
    pub local: &'a LocalAccess,
    pub timeout: Duration,
    pub started: Instant,
    pub tls: &'a net::Trust,
    /// What the check is waiting for, so that a timeout can say more than "timed out".
    stage: Mutex<&'static str>,
}

impl Run<'_> {
    pub fn stage(&self, what: &'static str) {
        *self.stage.lock().unwrap_or_else(PoisonError::into_inner) = what;
    }

    pub fn remaining(&self) -> Duration {
        self.timeout.saturating_sub(self.started.elapsed())
    }

    fn timed_out(&self) -> CheckOutcome {
        let stage = *self.stage.lock().unwrap_or_else(PoisonError::into_inner);
        let after = net::seconds(self.timeout);
        CheckOutcome::down(FailureKind::Timeout, format!("Timed out after {after} while {stage}"))
    }
}

impl Checker {
    /// Trusts the Mozilla root certificates plus those installed on this machine.
    pub fn new() -> Self {
        Self::with_extra_roots(&[])
    }

    /// Additionally trusts `roots`, e.g. the certificate authority of a private network.
    pub fn with_extra_roots(roots: &[CertificateDer<'static>]) -> Self {
        Self {
            inner: Arc::new(Inner {
                tls: net::Trust::new(roots),
                rdap: domain::Rdap::default(),
                sampler: Arc::default(),
            }),
        }
    }

    /// Executes one check. Always returns within roughly `ctx.timeout`.
    pub async fn run(&self, spec: &CheckSpec, ctx: &CheckContext) -> CheckOutcome {
        let run = Run {
            policy: &ctx.policy,
            local: &ctx.local,
            timeout: ctx.timeout,
            started: Instant::now(),
            tls: &self.inner.tls,
            stage: Mutex::new("starting"),
        };
        let work = AssertUnwindSafe(self.dispatch(spec, &run)).catch_unwind();
        match tokio::time::timeout(ctx.timeout, work).await {
            Ok(Ok(Ok(outcome))) => outcome,
            Ok(Ok(Err(fail))) => fail.into_outcome(),
            Ok(Err(_)) => {
                tracing::error!(kind = spec.kind(), "check panicked");
                CheckOutcome::down(FailureKind::Internal, "The checker failed unexpectedly")
            }
            Err(_) => run.timed_out(),
        }
    }

    async fn dispatch(&self, spec: &CheckSpec, run: &Run<'_>) -> Result<CheckOutcome, Fail> {
        match spec {
            CheckSpec::Http(c) => http::check(run, c).await,
            CheckSpec::Steps(c) => http::steps(run, c).await,
            CheckSpec::Tcp(c) => socket::tcp(run, c).await,
            CheckSpec::Udp(c) => socket::udp(run, c).await,
            CheckSpec::Websocket(c) => socket::websocket(run, c).await,
            CheckSpec::Ping(c) => ping::check(run, c).await,
            CheckSpec::Dns(c) => dns::check(run, c).await,
            CheckSpec::Tls(c) => tls::check(run, c).await,
            CheckSpec::Domain(c) => self.inner.rdap.check(run, c).await,
            CheckSpec::Database(c) => database::check(run, c).await,
            CheckSpec::Game(c) => game::check(run, c).await,
            CheckSpec::Docker(c) => docker::check(run, c).await,
            CheckSpec::System(c) => system::check(run, &self.inner.sampler, c).await,
            CheckSpec::Process(c) => system::process(run, c).await,
            CheckSpec::Script(c) => script::check(run, c).await,
            CheckSpec::Heartbeat(_) => {
                Err(Fail::new(FailureKind::Internal, "Heartbeat monitors wait for signals and cannot be run"))
            }
            CheckSpec::Plugin(_) => {
                Err(Fail::new(FailureKind::Internal, "Plugin checks only run on the Monitorly server"))
            }
        }
    }

    /// Current resource usage of this machine. The first call blocks for about 250 ms because CPU and
    /// network rates need two readings; later calls reuse the previous one.
    pub fn host_metrics(&self) -> HostMetrics {
        self.inner.sampler.sample().metrics
    }
}
