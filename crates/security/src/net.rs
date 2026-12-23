//! SSRF guard.
//!
//! Users choose what Monitorly connects to, so every outbound connection made on their behalf goes
//! through a [`NetPolicy`]. The policy is applied to *resolved addresses at connect time*, not to host
//! names: that is what defeats DNS rebinding and redirects to internal services.

use std::{
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    sync::Arc,
    time::Duration,
};

use ipnet::IpNet;

/// Which addresses a connection may reach.
#[derive(Debug, Clone, Default)]
pub struct NetPolicy {
    /// Permit loopback, private and link-local ranges. Cloud metadata services stay blocked.
    pub allow_private: bool,
    /// Ranges that are always permitted, e.g. a trusted LAN declared by the instance operator.
    pub allowed: Vec<IpNet>,
    /// Ranges that are always refused. Takes precedence over everything else.
    pub denied: Vec<IpNet>,
}

#[derive(Debug, Clone, thiserror::Error)]
pub enum NetError {
    #[error("{0} is a restricted address; an administrator has to allow private addresses here")]
    Blocked(IpAddr),
    #[error("cloud metadata address {0} can never be monitored")]
    Metadata(IpAddr),
    #[error("could not resolve {host}: {reason}")]
    Resolve { host: String, reason: String },
    #[error("invalid URL: {0}")]
    Url(String),
}

/// Reduces IPv4-mapped, NAT64, 6to4 and Teredo forms to the IPv4 address they reach.
fn embedded_v4(ip: Ipv6Addr) -> Option<Ipv4Addr> {
    if let Some(v4) = ip.to_ipv4_mapped() {
        return Some(v4);
    }
    let s = ip.segments();
    let v4 = |a: u16, b: u16| Ipv4Addr::from((u32::from(a) << 16) | u32::from(b));
    match s {
        [0x64, 0xff9b, 0, 0, 0, 0, a, b] => Some(v4(a, b)),
        [0x2002, a, b, ..] => Some(v4(a, b)),
        [0x2001, 0, _, _, _, _, a, b] => Some(v4(!a, !b)),
        [0, 0, 0, 0, 0, 0, a, b] if a != 0 => Some(v4(a, b)),
        _ => None,
    }
}

fn is_metadata(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => {
            matches!(
                v.octets(),
                // AWS/GCP/Azure/OpenStack, AWS ECS and EKS, Alibaba, Azure wire server.
                [169, 254, 169, 254] | [169, 254, 170, 2 | 23] | [100, 100, 100, 200] | [168, 63, 129, 16]
            )
        }
        IpAddr::V6(v) => {
            // fd00:ec2::254, fd00:ec2::23, fd20:ce::254
            matches!(
                v.segments(),
                [0xfd00, 0xec2, 0, 0, 0, 0, 0, 0x254 | 0x23] | [0xfd20, 0xce, 0, 0, 0, 0, 0, 0x254]
            ) || embedded_v4(v).is_some_and(|v4| is_metadata(v4.into()))
        }
    }
}

fn is_restricted(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => {
            let o = v.octets();
            v.is_loopback()
                || v.is_private()
                || v.is_link_local()
                || v.is_broadcast()
                || v.is_multicast()
                || v.is_documentation()
                || o[0] == 0
                || o[0] >= 240
                || (o[0] == 100 && (64..128).contains(&o[1])) // carrier-grade NAT
                || (o[0] == 192 && o[1] == 0 && o[2] == 0)
                || (o[0] == 198 && (o[1] == 18 || o[1] == 19)) // benchmarking
        }
        IpAddr::V6(v) => {
            let s = v.segments();
            v.is_loopback()
                || v.is_unspecified()
                || v.is_multicast()
                || (s[0] & 0xfe00) == 0xfc00 // unique local
                || (s[0] & 0xffc0) == 0xfe80 // link local
                || (s[0] & 0xffc0) == 0xfec0 // site local
                || (s[0] == 0x2001 && s[1] == 0xdb8)
                || (s[0] == 0x64 && s[1] == 0xff9b && s[2] == 1)
                || s[0] == 0x100
                || embedded_v4(v).is_some_and(|v4| is_restricted(v4.into()))
        }
    }
}

impl NetPolicy {
    /// Public internet only.
    pub fn public_only() -> Self {
        Self::default()
    }

    pub fn permissive() -> Self {
        Self { allow_private: true, ..Self::default() }
    }

    pub fn check_ip(&self, ip: IpAddr) -> Result<(), NetError> {
        let effective = match ip {
            IpAddr::V6(v) => embedded_v4(v).map_or(ip, IpAddr::V4),
            v4 => v4,
        };
        let listed = |nets: &[IpNet]| nets.iter().any(|n| n.contains(&ip) || n.contains(&effective));
        if listed(&self.denied) {
            return Err(NetError::Blocked(ip));
        }
        if is_metadata(ip) {
            return Err(NetError::Metadata(ip));
        }
        if self.allow_private || listed(&self.allowed) || !is_restricted(ip) {
            Ok(())
        } else {
            Err(NetError::Blocked(ip))
        }
    }

    /// Resolves a host and returns only permitted addresses. Fails when any address is refused, so a
    /// name that mixes public and private records cannot be used to probe.
    pub async fn resolve(&self, host: &str, port: u16) -> Result<Vec<SocketAddr>, NetError> {
        let bare = host.trim_start_matches('[').trim_end_matches(']');
        if let Ok(ip) = bare.parse::<IpAddr>() {
            self.check_ip(ip)?;
            return Ok(vec![SocketAddr::new(ip, port)]);
        }
        let failed = |reason: String| NetError::Resolve { host: host.to_owned(), reason };
        let addrs: Vec<SocketAddr> =
            tokio::net::lookup_host((bare, port)).await.map_err(|e| failed(e.to_string()))?.collect();
        if addrs.is_empty() {
            return Err(failed("no addresses".into()));
        }
        for a in &addrs {
            self.check_ip(a.ip())?;
        }
        Ok(addrs)
    }

    /// Checks a URL whose host is an IP literal. Names are checked when they are resolved.
    pub fn check_url(&self, url: &url::Url) -> Result<(), NetError> {
        match url.host() {
            Some(url::Host::Ipv4(ip)) => self.check_ip(ip.into()),
            Some(url::Host::Ipv6(ip)) => self.check_ip(ip.into()),
            Some(url::Host::Domain(_)) => Ok(()),
            None => Err(NetError::Url("missing host".into())),
        }
    }

    /// An HTTP client builder that enforces this policy for the initial request, for every DNS
    /// lookup and for every redirect. Proxy environment variables are ignored because a proxy would
    /// connect on our behalf without the policy.
    ///
    /// Callers must still pass the initial URL to [`NetPolicy::check_url`]: IP literals skip DNS.
    pub fn http_client(&self, max_redirects: usize) -> reqwest::ClientBuilder {
        let policy = self.clone();
        let redirect = reqwest::redirect::Policy::custom(move |attempt| {
            if attempt.previous().len() > max_redirects {
                return attempt.error("too many redirects");
            }
            if !matches!(attempt.url().scheme(), "http" | "https") {
                return attempt.error("redirect to an unsupported scheme");
            }
            match policy.check_url(attempt.url()) {
                Ok(()) => attempt.follow(),
                Err(e) => attempt.error(e),
            }
        });
        crate::install_crypto_provider();
        reqwest::Client::builder()
            .no_proxy()
            .redirect(if max_redirects == 0 { reqwest::redirect::Policy::none() } else { redirect })
            .dns_resolver(Arc::new(GuardedResolver(self.clone())))
            .connect_timeout(Duration::from_secs(10))
            .user_agent(concat!("Monitorly/", env!("CARGO_PKG_VERSION")))
    }
}

struct GuardedResolver(NetPolicy);

impl reqwest::dns::Resolve for GuardedResolver {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let policy = self.0.clone();
        Box::pin(async move {
            let addrs = policy.resolve(name.as_str(), 0).await?;
            Ok(Box::new(addrs.into_iter()) as reqwest::dns::Addrs)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INTERNAL: &[&str] = &[
        "127.0.0.1",
        "10.0.0.1",
        "172.16.5.4",
        "192.168.1.1",
        "169.254.1.1",
        "0.0.0.0",
        "100.64.0.1",
        "224.0.0.1",
        "255.255.255.255",
        "::1",
        "::",
        "fe80::1",
        "fd12::1",
        "::ffff:127.0.0.1",
        "::ffff:10.0.0.1",
        "64:ff9b::7f00:1",
        "2002:7f00:1::",
        "2002:c0a8:101::",
        "::127.0.0.1",
    ];
    const METADATA: &[&str] = &[
        "169.254.169.254",
        "169.254.170.2",
        "100.100.100.200",
        "fd00:ec2::254",
        "::ffff:169.254.169.254",
        "64:ff9b::a9fe:a9fe",
    ];

    #[test]
    fn public_policy_blocks_internal_ranges() {
        let p = NetPolicy::public_only();
        for ip in INTERNAL.iter().chain(METADATA) {
            assert!(p.check_ip(ip.parse().unwrap()).is_err(), "{ip}");
        }
        for ip in ["1.1.1.1", "8.8.8.8", "2606:4700:4700::1111", "172.32.0.1"] {
            assert!(p.check_ip(ip.parse().unwrap()).is_ok(), "{ip}");
        }
    }

    #[test]
    fn metadata_is_blocked_even_when_private_targets_are_allowed() {
        let mut p = NetPolicy::permissive();
        p.allowed.push("169.254.0.0/16".parse().unwrap());
        for ip in METADATA {
            assert!(p.check_ip(ip.parse().unwrap()).is_err(), "{ip}");
        }
        assert!(p.check_ip("10.0.0.1".parse().unwrap()).is_ok());
    }

    #[test]
    fn allow_and_deny_lists() {
        let p = NetPolicy {
            allow_private: false,
            allowed: vec!["10.1.0.0/16".parse().unwrap()],
            denied: vec!["10.1.9.0/24".parse().unwrap(), "1.1.1.1/32".parse().unwrap()],
        };
        assert!(p.check_ip("10.1.2.3".parse().unwrap()).is_ok());
        assert!(p.check_ip("::ffff:10.1.2.3".parse().unwrap()).is_ok());
        assert!(p.check_ip("10.1.9.1".parse().unwrap()).is_err());
        assert!(p.check_ip("10.2.0.1".parse().unwrap()).is_err());
        assert!(p.check_ip("1.1.1.1".parse().unwrap()).is_err());
    }

    #[test]
    fn numeric_url_tricks_are_normalised_before_the_check() {
        let p = NetPolicy::public_only();
        for u in [
            "http://2130706433/",
            "http://0x7f.1/",
            "http://127.1/",
            "http://[::ffff:7f00:1]/",
            "http://0177.0.0.1/",
        ] {
            assert!(p.check_url(&u.parse().unwrap()).is_err(), "{u}");
        }
    }

    #[tokio::test]
    async fn names_are_checked_after_resolution() {
        assert!(matches!(NetPolicy::public_only().resolve("localhost", 80).await, Err(NetError::Blocked(_))));
        assert!(NetPolicy::permissive().resolve("localhost", 80).await.is_ok());
        let c = NetPolicy::public_only().http_client(3).build().unwrap();
        assert!(c.get("http://localhost:9/").send().await.is_err());
    }
}
