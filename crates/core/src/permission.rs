//! Organisation roles and API token scopes.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Viewer,
    Editor,
    Admin,
    Owner,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Viewer => "viewer",
            Self::Editor => "editor",
            Self::Admin => "admin",
            Self::Owner => "owner",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "viewer" => Self::Viewer,
            "editor" => Self::Editor,
            "admin" => Self::Admin,
            "owner" => Self::Owner,
            _ => return None,
        })
    }

    pub fn allows(self, scope: Scope) -> bool {
        use Scope::*;
        let needed = match scope {
            MonitorsRead | IncidentsRead | StatusPagesRead | AgentsRead | ProvidersRead | AnalyticsRead
            | NotificationsRead | AutomationsRead | PluginsRead => Self::Viewer,
            MonitorsWrite | IncidentsWrite | StatusPagesWrite | ProvidersWrite | NotificationsWrite
            | AutomationsWrite => Self::Editor,
            AgentsWrite | SecretsRead | SecretsWrite | MembersRead | MembersWrite | AuditRead | OrgWrite => {
                Self::Admin
            }
        };
        self >= needed
    }
}

macro_rules! scopes {
    ($($v:ident => $s:literal),+ $(,)?) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        pub enum Scope { $(#[serde(rename = $s)] $v),+ }
        impl Scope {
            pub const ALL: &'static [Scope] = &[$(Scope::$v),+];
            pub fn as_str(self) -> &'static str { match self { $(Scope::$v => $s),+ } }
            pub fn parse(s: &str) -> Option<Self> { match s { $($s => Some(Scope::$v),)+ _ => None } }
        }
    };
}

scopes! {
    MonitorsRead => "monitors:read",
    MonitorsWrite => "monitors:write",
    IncidentsRead => "incidents:read",
    IncidentsWrite => "incidents:write",
    StatusPagesRead => "status_pages:read",
    StatusPagesWrite => "status_pages:write",
    AgentsRead => "agents:read",
    AgentsWrite => "agents:write",
    ProvidersRead => "providers:read",
    ProvidersWrite => "providers:write",
    NotificationsRead => "notifications:read",
    NotificationsWrite => "notifications:write",
    AutomationsRead => "automations:read",
    AutomationsWrite => "automations:write",
    AnalyticsRead => "analytics:read",
    PluginsRead => "plugins:read",
    SecretsRead => "secrets:read",
    SecretsWrite => "secrets:write",
    MembersRead => "members:read",
    MembersWrite => "members:write",
    AuditRead => "audit:read",
    OrgWrite => "org:write",
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn viewer_can_never_write_and_owner_can_do_everything() {
        for s in Scope::ALL {
            assert!(Role::Owner.allows(*s));
            if s.as_str().ends_with(":write") {
                assert!(!Role::Viewer.allows(*s), "{}", s.as_str());
            }
            assert_eq!(Scope::parse(s.as_str()), Some(*s));
        }
        assert!(!Role::Editor.allows(Scope::SecretsRead));
    }
}
