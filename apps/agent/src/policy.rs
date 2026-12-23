//! The local decision whether a task may run. The server is trusted to schedule, not to be harmless.

use std::time::Duration;

use monitorly_core::check::{CheckOutcome, CheckSpec, FailureKind};
use monitorly_security::{NetPolicy, Redactor};
use serde_json::Value;

use crate::config::{Config, KINDS};

const MIN_TIMEOUT: Duration = Duration::from_millis(500);
const MAX_MESSAGE: usize = 2_000;
const MAX_DETAILS: usize = 64 * 1024;

#[derive(Debug, Clone)]
pub struct TaskPolicy {
    allowed: Vec<String>,
    scripts: Vec<String>,
    max_timeout: Duration,
}

impl TaskPolicy {
    pub fn new(cfg: &Config) -> Self {
        Self {
            allowed: cfg.effective_kinds(),
            scripts: cfg.scripts.keys().cloned().collect(),
            max_timeout: cfg.policy.max_timeout(),
        }
    }

    pub fn allowed_kinds(&self) -> &[String] {
        &self.allowed
    }

    /// Names only, and only when the server could use them.
    pub fn scripts(&self) -> Vec<String> {
        if self.allowed.iter().any(|k| k == "script") { self.scripts.clone() } else { vec![] }
    }

    /// Returns the timeout to use, or the outcome to report instead of running the check.
    pub fn admit(&self, spec: &CheckSpec, timeout_ms: u64) -> Result<Duration, Box<CheckOutcome>> {
        let kind = spec.kind();
        let refuse = |k, m: String| Err(Box::new(CheckOutcome::down(k, m)));
        if !spec.agent_capable() || !KINDS.contains(&kind) {
            return refuse(FailureKind::Internal, format!("Agents cannot run {kind} checks"));
        }
        if !self.allowed.iter().any(|k| k == kind) {
            return refuse(
                FailureKind::Blocked,
                format!(
                    "The agent's local policy does not allow {kind} checks; see agent.toml on that machine"
                ),
            );
        }
        if let CheckSpec::Script(s) = spec
            && !self.scripts.contains(&s.name)
        {
            return refuse(
                FailureKind::Blocked,
                format!("No script named `{}` is defined in agent.toml on that machine", clip(&s.name, 64)),
            );
        }
        if let Err(e) = spec.validate() {
            return refuse(FailureKind::Internal, format!("The check is not valid: {e}"));
        }
        Ok(Duration::from_millis(timeout_ms).clamp(MIN_TIMEOUT, self.max_timeout.max(MIN_TIMEOUT)))
    }
}

pub fn net_policy(cfg: &Config) -> NetPolicy {
    NetPolicy {
        allow_private: cfg.policy.allow_private,
        allowed: cfg.policy.allowed_networks.clone(),
        denied: cfg.policy.denied_networks.clone(),
    }
}

/// Collects the credentials in a spec so that they can be removed from whatever the check reports.
pub fn redactor(spec: &CheckSpec) -> Redactor {
    let mut r = Redactor::default();
    for (_, v) in spec.clone().sensitive_fields_mut() {
        r.add(v);
    }
    if let CheckSpec::Database(d) = spec
        && let Some(p) = url::Url::parse(&d.url).ok().as_ref().and_then(url::Url::password)
    {
        r.add(p);
    }
    r
}

/// Bounds what one result can occupy in memory and on the wire.
pub fn bound(mut o: CheckOutcome) -> CheckOutcome {
    if o.message.len() > MAX_MESSAGE {
        o.message = format!("{}…", clip(&o.message, MAX_MESSAGE));
    }
    if serde_json::to_vec(&o.details).map_or(true, |d| d.len() > MAX_DETAILS) {
        o.details.clear();
        o.details.insert("truncated".into(), Value::Bool(true));
    }
    o
}

fn clip(s: &str, max: usize) -> &str {
    let end = (0..=max.min(s.len())).rev().find(|i| s.is_char_boundary(*i)).unwrap_or(0);
    &s[..end]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(s: &str) -> CheckSpec {
        serde_json::from_str(s).unwrap()
    }

    fn policy(toml: &str) -> TaskPolicy {
        TaskPolicy::new(&Config::parse(toml).unwrap())
    }

    #[test]
    fn clamps_timeouts() {
        let p = policy("[policy]\nmax_timeout_secs = 30");
        let s = spec(r#"{"type":"tcp","host":"db","port":5432}"#);
        assert_eq!(p.admit(&s, 10_000).unwrap(), Duration::from_secs(10));
        assert_eq!(p.admit(&s, 0).unwrap(), MIN_TIMEOUT);
        assert_eq!(p.admit(&s, u64::MAX).unwrap(), Duration::from_secs(30));
    }

    #[test]
    fn refuses_what_is_not_allowed_or_not_valid() {
        let p = policy(
            "[policy]\nallowed_kinds = [\"tcp\", \"script\"]\n[scripts.ok]\ncommand = [\"/bin/true\"]",
        );
        for (s, kind) in [
            (r#"{"type":"http","url":"https://x.com"}"#, FailureKind::Blocked),
            (r#"{"type":"docker","container":"x"}"#, FailureKind::Blocked),
            (r#"{"type":"script","name":"other"}"#, FailureKind::Blocked),
            (r#"{"type":"heartbeat","interval_secs":60,"grace_secs":5}"#, FailureKind::Internal),
            (r#"{"type":"plugin","plugin_id":"x"}"#, FailureKind::Internal),
            (r#"{"type":"tcp","host":"a b","port":1}"#, FailureKind::Internal),
        ] {
            assert_eq!(p.admit(&spec(s), 1000).unwrap_err().failure, Some(kind), "{s}");
        }
        assert!(p.admit(&spec(r#"{"type":"script","name":"ok"}"#), 1000).is_ok());
        assert_eq!(p.scripts(), ["ok"]);
        let p = policy("[policy]\nallowed_kinds = [\"tcp\"]\n[scripts.ok]\ncommand = [\"/bin/true\"]");
        assert!(p.scripts().is_empty());
    }

    #[test]
    fn metadata_stays_blocked_and_denied_networks_apply() {
        let n = net_policy(&Config::parse("[policy]\ndenied_networks = [\"10.9.0.0/16\"]").unwrap());
        assert!(n.check_ip("192.168.1.10".parse().unwrap()).is_ok());
        assert!(n.check_ip("10.9.1.1".parse().unwrap()).is_err());
        assert!(n.check_ip("169.254.169.254".parse().unwrap()).is_err());
    }

    #[test]
    fn redacts_database_passwords_and_bounds_results() {
        let r =
            redactor(&spec(r#"{"type":"database","engine":"postgres","url":"postgres://u:hunter22@db/x"}"#));
        assert!(!r.text("password hunter22 rejected").contains("hunter22"));
        let big = CheckOutcome::up(1.0, "ż".repeat(5_000)).with("x", "y".repeat(100_000));
        let o = bound(big);
        assert!(o.message.len() < 2_010 && o.details.len() == 1);
    }
}
