//! `manifest.json`: identity, capabilities and requested permissions.

use std::collections::{BTreeMap, BTreeSet};

use monitorly_core::{Error, Result};
use semver::{Version, VersionReq};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::schema::validate_schema;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    /// Dot-separated slug such as `example.matrix`, at most 60 characters. Never changes.
    pub id: String,
    pub name: String,
    pub version: Version,
    pub api_version: u32,
    /// Monitorly versions this plugin works with, e.g. `>=0.1.0`.
    pub min_monitorly: VersionReq,
    pub description: String,
    pub author: String,
    #[serde(default)]
    pub homepage: Option<String>,
    #[serde(default)]
    pub license: Option<String>,
    #[serde(default)]
    pub categories: Vec<String>,
    pub capabilities: Vec<Capability>,
    #[serde(default)]
    pub permissions: Permissions,
    /// Instance-wide settings, passed to every call. `null` when there are none.
    #[serde(default)]
    pub settings_schema: Value,
    /// https URLs.
    #[serde(default)]
    pub screenshots: Vec<String>,
    /// What changed in this version.
    #[serde(default)]
    pub changelog: Option<String>,
    /// Plugins that must be installed, with accepted versions.
    #[serde(default)]
    pub dependencies: BTreeMap<String, VersionReq>,
}

/// Something a plugin adds. The method each one answers is listed in [`Capability::method`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Capability {
    /// One monitor type per plugin.
    Monitor {
        name: String,
        #[serde(default)]
        description: String,
        #[serde(default)]
        config_schema: Value,
    },
    /// One notification channel type per plugin.
    Notifier {
        name: String,
        #[serde(default)]
        config_schema: Value,
    },
    /// A feed of third-party incidents and maintenance.
    Provider { id: String, name: String, website: String },
    /// A dashboard widget.
    Widget { id: String, title: String },
    /// A block for public status pages.
    StatusComponent {
        id: String,
        name: String,
        #[serde(default)]
        config_schema: Value,
    },
    /// Tabular data for other features to read.
    DataSource {
        id: String,
        name: String,
        #[serde(default)]
        config_schema: Value,
    },
    /// Verifies sign-in credentials. One per plugin.
    AuthProvider { name: String },
    /// A step for automations.
    Action {
        id: String,
        name: String,
        #[serde(default)]
        input_schema: Value,
    },
}

impl Capability {
    /// The guest method that implements this capability.
    pub fn method(&self) -> &'static str {
        match self {
            Self::Monitor { .. } => "monitor.check",
            Self::Notifier { .. } => "notifier.send",
            Self::Provider { .. } => "provider.fetch",
            Self::Widget { .. } => "widget.render",
            Self::StatusComponent { .. } => "status.render",
            Self::DataSource { .. } => "source.fetch",
            Self::AuthProvider { .. } => "auth.authenticate",
            Self::Action { .. } => "action.run",
        }
    }

    /// Identifier within the plugin; `None` for capabilities a plugin can declare only once.
    pub fn id(&self) -> Option<&str> {
        match self {
            Self::Provider { id, .. }
            | Self::Widget { id, .. }
            | Self::StatusComponent { id, .. }
            | Self::DataSource { id, .. }
            | Self::Action { id, .. } => Some(id),
            Self::Monitor { .. } | Self::Notifier { .. } | Self::AuthProvider { .. } => None,
        }
    }

    pub fn name(&self) -> &str {
        match self {
            Self::Monitor { name, .. }
            | Self::Notifier { name, .. }
            | Self::Provider { name, .. }
            | Self::StatusComponent { name, .. }
            | Self::DataSource { name, .. }
            | Self::AuthProvider { name }
            | Self::Action { name, .. } => name,
            Self::Widget { title, .. } => title,
        }
    }

    /// Schema of the `config` (or action `input`) this capability receives.
    pub fn schema(&self) -> Option<&Value> {
        match self {
            Self::Monitor { config_schema, .. }
            | Self::Notifier { config_schema, .. }
            | Self::StatusComponent { config_schema, .. }
            | Self::DataSource { config_schema, .. } => Some(config_schema),
            Self::Action { input_schema, .. } => Some(input_schema),
            _ => None,
        }
    }
}

/// What a plugin asks for. Unknown keys are an error: silently ignoring one would hide a request.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Permissions {
    /// Hosts the plugin may contact: `api.example.com`, `*.example.com` (subdomains only) or `*`.
    pub http: Vec<String>,
    /// A small private key-value store.
    pub storage: bool,
    /// Names of stored secrets the plugin may read with the `secret` host function.
    pub secrets: Vec<String>,
    /// Receive every monitor and incident event.
    pub events: bool,
    /// Receive credentials typed at sign-in.
    pub authenticate: bool,
    /// Allow the HTTP permission to reach private and loopback addresses.
    pub private_network: bool,
}

/// One consent question. `id` is what goes into the granted list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PermissionPrompt {
    pub id: String,
    pub title: String,
    pub detail: String,
    pub sensitive: bool,
}

impl Permissions {
    /// The requested permissions as consent prompts, in a fixed order.
    pub fn prompts(&self) -> Vec<PermissionPrompt> {
        let mut out = Vec::new();
        let mut add = |id: String, title: String, detail: &str, sensitive| {
            out.push(PermissionPrompt { id, title, detail: detail.into(), sensitive });
        };
        for h in &self.http {
            match h.strip_prefix("*.") {
                _ if h == "*" => add(
                    "http:*".into(),
                    "Connect to any website".into(),
                    "Can send data to any host on the internet, for example one you enter in its settings.",
                    true,
                ),
                Some(domain) => add(
                    format!("http:{h}"),
                    format!("Connect to subdomains of {domain}"),
                    "Can send and receive data over HTTP with these hosts.",
                    false,
                ),
                None => add(
                    format!("http:{h}"),
                    format!("Connect to {h}"),
                    "Can send and receive data over HTTP with this host.",
                    false,
                ),
            }
        }
        if self.private_network {
            add(
                "private_network".into(),
                "Reach your private network".into(),
                "HTTP requests may go to private and loopback addresses, not only the public internet.",
                true,
            );
        }
        for s in &self.secrets {
            add(
                format!("secret:{s}"),
                format!("Read the secret {s}"),
                "Can read this stored value in plain text.",
                true,
            );
        }
        if self.authenticate {
            add(
                "authenticate".into(),
                "Check sign-in credentials".into(),
                "Receives the username and password of people who sign in with this provider, and decides who they are.",
                true,
            );
        }
        if self.events {
            add(
                "events".into(),
                "Receive events".into(),
                "Is told about status changes, incidents and maintenance, including monitor names and targets.",
                true,
            );
        }
        if self.storage {
            add(
                "storage".into(),
                "Store data".into(),
                "Keeps a small amount of its own data in Monitorly.",
                false,
            );
        }
        out
    }

    /// The subset of the requested permissions that was granted. Granting something the manifest does
    /// not request has no effect.
    pub fn restrict(&self, granted: &[String]) -> Permissions {
        let has = |id: &str| granted.iter().any(|g| g == id);
        Permissions {
            http: self.http.iter().filter(|h| has(&format!("http:{h}"))).cloned().collect(),
            storage: self.storage && has("storage"),
            secrets: self.secrets.iter().filter(|s| has(&format!("secret:{s}"))).cloned().collect(),
            events: self.events && has("events"),
            authenticate: self.authenticate && has("authenticate"),
            private_network: self.private_network && has("private_network"),
        }
    }

    pub fn allows_host(&self, host: &str) -> bool {
        let host = host.trim_end_matches('.').trim_matches(['[', ']']).to_ascii_lowercase();
        self.http.iter().any(|p| match p.strip_prefix('*') {
            Some("") => true,
            // `suffix` keeps its leading dot, so `*.a.com` matches neither `a.com` nor `ba.com`.
            Some(suffix) => host.len() > suffix.len() && host.ends_with(suffix),
            None => host == *p,
        })
    }
}

fn is_slug(s: &str) -> bool {
    !s.is_empty()
        && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
        && !s.starts_with(['-', '_'])
        && !s.ends_with(['-', '_'])
}

pub(crate) fn is_plugin_id(s: &str) -> bool {
    s.len() <= 60 && s.split('.').all(is_slug)
}

fn is_host_pattern(p: &str) -> bool {
    if p == "*" || p.parse::<std::net::IpAddr>().is_ok() {
        return true;
    }
    let (name, min_labels) = p.strip_prefix("*.").map_or((p, 1), |rest| (rest, 2));
    name.len() <= 253 && name.split('.').count() >= min_labels && name.split('.').all(is_slug)
}

pub(crate) fn is_web_url(s: &str) -> bool {
    s.len() <= 2048
        && url::Url::parse(s).is_ok_and(|u| {
            matches!(u.scheme(), "http" | "https")
                && u.has_host()
                && u.username().is_empty()
                && u.password().is_none()
        })
}

impl Manifest {
    pub fn parse(json: &[u8]) -> Result<Self> {
        let m: Self =
            serde_json::from_slice(json).map_err(|e| Error::invalid(format!("manifest.json: {e}")))?;
        m.validate()?;
        Ok(m)
    }

    pub fn validate(&self) -> Result<()> {
        let bad = |m: String| Err(Error::invalid(format!("manifest.json: {m}")));
        let text = |field: &str, v: &str, max: usize, required: bool| {
            if required && v.trim().is_empty() {
                return Err(Error::invalid(format!("manifest.json: {field} is required")));
            }
            if v.chars().count() > max {
                return Err(Error::invalid(format!(
                    "manifest.json: {field} is longer than {max} characters"
                )));
            }
            Ok(())
        };
        if !is_plugin_id(&self.id) {
            return bad(format!(
                "id \"{}\" must be a dot-separated slug of lower-case letters, digits, - and _, at most 60 characters",
                self.id
            ));
        }
        text("name", &self.name, 60, true)?;
        text("description", &self.description, 500, true)?;
        text("author", &self.author, 100, true)?;
        text("license", self.license.as_deref().unwrap_or_default(), 100, false)?;
        text("changelog", self.changelog.as_deref().unwrap_or_default(), 4000, false)?;
        if self.homepage.iter().chain(&self.screenshots).any(|u| !is_web_url(u)) {
            return bad("homepage and screenshots must be http or https URLs".into());
        }
        if self.categories.len() > 5 || self.screenshots.len() > 8 {
            return bad("at most 5 categories and 8 screenshots are allowed".into());
        }
        if let Some(c) = self.categories.iter().find(|c| !is_slug(c) || c.len() > 30) {
            return bad(format!("category \"{c}\" must be a lower-case slug"));
        }
        if self.capabilities.is_empty() && !self.permissions.events {
            return bad("declare at least one capability, or the events permission".into());
        }
        if self.capabilities.len() > 32 {
            return bad("at most 32 capabilities are allowed".into());
        }
        let mut seen = BTreeSet::new();
        for c in &self.capabilities {
            text("capability name", c.name(), 80, true)?;
            if c.id().is_some_and(|id| !is_slug(id) || id.len() > 40) {
                return bad(format!("capability id \"{}\" must be a slug", c.id().unwrap_or_default()));
            }
            if !seen.insert((c.method(), c.id())) {
                return bad(match c.id() {
                    Some(id) => format!("{} \"{id}\" is declared twice", c.method()),
                    None => format!("only one {} capability is allowed", c.method()),
                });
            }
            if let Capability::Provider { website, .. } = c
                && !is_web_url(website)
            {
                return bad("provider website must be an http or https URL".into());
            }
            if let Some(s) = c.schema() {
                validate_schema(s)
                    .map_err(|e| Error::invalid(format!("manifest.json: {}: {e}", c.name())))?;
            }
        }
        validate_schema(&self.settings_schema)
            .map_err(|e| Error::invalid(format!("manifest.json: settings_schema: {e}")))?;

        let p = &self.permissions;
        if p.http.len() > 32 || p.secrets.len() > 32 {
            return bad("at most 32 hosts and 32 secrets can be requested".into());
        }
        if let Some(h) = p.http.iter().find(|h| !is_host_pattern(h)) {
            return bad(format!("\"{h}\" is not a host pattern; use a.example.com, *.example.com or *"));
        }
        if let Some(s) = p.secrets.iter().find(|s| {
            s.is_empty()
                || s.len() > 64
                || !s.bytes().all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b))
        }) {
            return bad(format!("\"{s}\" is not a valid secret name"));
        }
        if p.private_network && p.http.is_empty() {
            return bad("private_network has no effect without an http permission".into());
        }
        if self.capabilities.iter().any(|c| matches!(c, Capability::AuthProvider { .. })) && !p.authenticate {
            return bad("an auth_provider needs the authenticate permission".into());
        }
        if self.dependencies.len() > 16 {
            return bad("at most 16 dependencies are allowed".into());
        }
        if let Some(d) = self.dependencies.keys().find(|d| !is_plugin_id(d) || **d == self.id) {
            return bad(format!("dependency \"{d}\" is not valid"));
        }
        Ok(())
    }

    /// The capability answering `method`, and `id` where a plugin can declare several.
    pub fn capability(&self, method: &str, id: Option<&str>) -> Option<&Capability> {
        self.capabilities.iter().find(|c| c.method() == method && (c.id().is_none() || c.id() == id))
    }
}

/// Why this combination cannot run; empty means compatible.
pub(crate) fn version_problems(
    api_version: u32,
    min_monitorly: &VersionReq,
    monitorly: &Version,
) -> Vec<String> {
    let mut out = Vec::new();
    if api_version != crate::API_VERSION {
        out.push(format!(
            "It uses plugin API {api_version}; this Monitorly supports API {}.",
            crate::API_VERSION
        ));
    }
    // Pre-releases never match a plain requirement in semver, but 0.2.0-beta.1 can run what 0.2.0 can.
    let release = Version::new(monitorly.major, monitorly.minor, monitorly.patch);
    if !min_monitorly.matches(&release) {
        out.push(format!("It needs Monitorly {min_monitorly}; this is {monitorly}."));
    }
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use serde_json::json;

    use super::*;

    pub fn sample() -> Value {
        json!({
            "id": "example.demo", "name": "Demo", "version": "1.2.0", "api_version": 1,
            "min_monitorly": ">=0.1.0", "description": "Demo plugin", "author": "Example",
            "capabilities": [{ "type": "action", "id": "run", "name": "Run" }],
        })
    }

    fn with(patch: Value) -> Result<Manifest> {
        let mut m = sample();
        m.as_object_mut().unwrap().extend(patch.as_object().unwrap().clone());
        Manifest::parse(m.to_string().as_bytes())
    }

    #[test]
    fn valid_manifest_round_trips() {
        let m = with(json!({})).unwrap();
        assert_eq!(Manifest::parse(&serde_json::to_vec(&m).unwrap()).unwrap(), m);
        assert!(m.capability("action.run", Some("run")).is_some());
        assert!(m.capability("action.run", Some("other")).is_none());
        assert!(m.capability("monitor.check", None).is_none());
    }

    #[test]
    fn invalid_manifests() {
        for bad in [
            json!({"id": "../etc"}),
            json!({"id": "Example.Demo"}),
            json!({"id": "a..b"}),
            json!({"id": "a".repeat(61)}),
            json!({"name": " "}),
            json!({"version": "one"}),
            json!({"homepage": "javascript:alert(1)"}),
            json!({"screenshots": ["data:image/png;base64,AA"]}),
            json!({"capabilities": []}),
            json!({"capabilities": [{"type": "teleport"}]}),
            json!({"capabilities": [{"type": "widget", "id": "a", "title": "A"}, {"type": "widget", "id": "a", "title": "B"}]}),
            json!({"capabilities": [{"type": "notifier", "name": "A"}, {"type": "notifier", "name": "B"}]}),
            json!({"capabilities": [{"type": "auth_provider", "name": "A"}]}),
            json!({"capabilities": [{"type": "action", "id": "a b", "name": "A"}]}),
            json!({"settings_schema": {"type": "object", "properties": {"a": {"type": "date"}}}}),
            json!({"permissions": {"filesystem": true}}),
            json!({"permissions": {"http": ["https://a.com"]}}),
            json!({"permissions": {"http": ["*.com"]}}),
            json!({"permissions": {"http": ["a.*.com"]}}),
            json!({"permissions": {"http": ["A.com"]}}),
            json!({"permissions": {"private_network": true}}),
            json!({"permissions": {"secrets": ["a b"]}}),
            json!({"dependencies": {"example.demo": "*"}}),
        ] {
            assert!(with(bad.clone()).is_err(), "{bad}");
        }
    }

    #[test]
    fn host_patterns() {
        let p = Permissions {
            http: vec!["api.example.com".into(), "*.example.org".into(), "10.0.0.1".into(), "::1".into()],
            ..Default::default()
        };
        for ok in [
            "api.example.com",
            "API.example.com",
            "api.example.com.",
            "a.example.org",
            "a.b.example.org",
            "10.0.0.1",
            "[::1]",
        ] {
            assert!(p.allows_host(ok), "{ok}");
        }
        for no in [
            "example.com",
            "example.org",
            "evilexample.org",
            "api.example.com.evil.net",
            "10.0.0.2",
            ".example.org",
            "",
        ] {
            assert!(!p.allows_host(no), "{no}");
        }
        assert!(Permissions { http: vec!["*".into()], ..Default::default() }.allows_host("anything.net"));
    }

    #[test]
    fn grants_only_narrow() {
        let p = Permissions {
            http: vec!["a.com".into(), "b.com".into()],
            storage: true,
            secrets: vec!["T".into()],
            ..Default::default()
        };
        let ids: Vec<_> = p.prompts().into_iter().map(|p| p.id).collect();
        assert_eq!(ids, ["http:a.com", "http:b.com", "secret:T", "storage"]);
        assert_eq!(p.restrict(&ids), p);
        assert_eq!(p.restrict(&[]), Permissions::default());
        let some =
            p.restrict(&["http:b.com".into(), "events".into(), "http:*".into(), "secret:OTHER".into()]);
        assert_eq!(some, Permissions { http: vec!["b.com".into()], ..Default::default() });
    }

    #[test]
    fn version_rules() {
        let v = |s: &str| Version::parse(s).unwrap();
        let req = VersionReq::parse(">=0.2.0").unwrap();
        assert!(version_problems(1, &req, &v("0.2.0")).is_empty());
        assert!(version_problems(1, &req, &v("0.2.0-beta.1")).is_empty());
        assert_eq!(version_problems(1, &req, &v("0.1.9")).len(), 1);
        assert_eq!(version_problems(2, &req, &v("0.1.9")).len(), 2);
    }
}
