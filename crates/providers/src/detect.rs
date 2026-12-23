//! Finds out who hosts a target: from its name, its DNS aliases, the reverse names of its addresses
//! and finally from the public registration (RDAP) of its network.

use std::{net::IpAddr, sync::LazyLock, time::Duration};

use futures_util::StreamExt;
use hickory_resolver::{
    TokioResolver,
    proto::rr::{RData, RecordType},
};
use monitorly_security::NetPolicy;
use regex::Regex;
use serde_json::Value;

use crate::catalogue;

const TIMEOUT: Duration = Duration::from_secs(12);
const MAX_RDAP_BYTES: usize = 512 * 1024;
/// ARIN redirects to the registry that is responsible for an address.
const RDAP: &[&str] = &["https://rdap.arin.net/registry/ip/", "https://rdap.org/ip/"];

/// OVHcloud's default reverse names look like `ip10.ip-51-75-10.eu`.
static OVH_REVERSE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^ip\d+\.ip-\d+-\d+-\d+\.(?:eu|net)$").expect("constant pattern"));

/// Returns the provider's id and a sentence saying how it was recognised. `None` when the host is
/// not permitted by the policy, does not resolve or belongs to nobody in the catalogue.
pub async fn detect_provider(host: &str, policy: &NetPolicy) -> Option<(String, String)> {
    tokio::time::timeout(TIMEOUT, detect(host, policy)).await.ok().flatten()
}

async fn detect(host: &str, policy: &NetPolicy) -> Option<(String, String)> {
    let host = host.trim().trim_start_matches('[').trim_end_matches([']', '.']).to_ascii_lowercase();
    if host.is_empty() || host.len() > 253 {
        return None;
    }
    let addresses = policy.resolve(&host, 443).await.ok()?;
    if let Some(id) = by_name(&host) {
        return Some((id.into(), format!("{host} is a {} address", provider_name(id))));
    }
    let resolver = resolver();
    if host.parse::<IpAddr>().is_err()
        && let Some(r) = &resolver
        && let Ok(answer) = r.lookup(format!("{host}."), RecordType::A).await
    {
        for record in answer.answers() {
            if let RData::CNAME(target) = &record.data {
                let target = target.0.to_string().trim_end_matches('.').to_ascii_lowercase();
                if let Some(id) = by_name(&target) {
                    return Some((id.into(), format!("{host} is an alias of {target}")));
                }
            }
        }
    }
    let ip = addresses.first()?.ip();
    if let Some(r) = &resolver
        && let Ok(answer) = r.reverse_lookup(ip).await
    {
        for record in answer.answers() {
            if let RData::PTR(name) = &record.data {
                let name = name.0.to_string().trim_end_matches('.').to_ascii_lowercase();
                if let Some(id) = by_name(&name) {
                    return Some((id.into(), format!("The reverse DNS name of {ip} is {name}")));
                }
            }
        }
    }
    // Registries only know public addresses, and private ones are nobody else's business.
    NetPolicy::public_only().check_ip(ip).ok()?;
    let client = policy.http_client(4).timeout(Duration::from_secs(6)).build().ok()?;
    for base in RDAP {
        if let Some(doc) = rdap(&client, &format!("{base}{ip}")).await
            && let Some((id, network)) = by_registration(&doc)
        {
            return Some((id.into(), format!("{ip} belongs to the network {network}")));
        }
    }
    None
}

fn resolver() -> Option<TokioResolver> {
    TokioResolver::builder_tokio().ok()?.build().ok()
}

async fn rdap(client: &reqwest::Client, url: &str) -> Option<Value> {
    let response = client.get(url).header("accept", "application/rdap+json").send().await.ok()?;
    if !response.status().is_success() {
        return None;
    }
    let mut body = vec![];
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        body.extend_from_slice(&chunk.ok()?);
        if body.len() > MAX_RDAP_BYTES {
            return None;
        }
    }
    serde_json::from_slice(&body).ok()
}

fn provider_name(id: &str) -> &str {
    catalogue::entry(id).map_or(id, |e| e.name)
}

/// Matches whole labels: `x.fly.dev` is Fly.io, `notfly.dev` is not.
fn by_name(name: &str) -> Option<&'static str> {
    if OVH_REVERSE.is_match(name) {
        return Some("ovhcloud");
    }
    let is_under = |d: &str| name.strip_suffix(d).is_some_and(|rest| rest.is_empty() || rest.ends_with('.'));
    catalogue::catalogue().iter().find(|e| e.domains.iter().any(|d| is_under(d))).map(|e| e.id)
}

/// Compares the network's name and then its registrants with the catalogue. Contacts for abuse and
/// the like are left out because they often belong to somebody else.
fn by_registration(doc: &Value) -> Option<(&'static str, String)> {
    let name = doc.get("name").and_then(Value::as_str).unwrap_or_default();
    let holders = doc.get("entities").and_then(Value::as_array).into_iter().flatten().filter(|e| {
        let roles = e.get("roles").and_then(Value::as_array);
        roles.is_some_and(|r| r.iter().any(|r| r == "registrant"))
    });
    let holder_names = holders.filter_map(|e| {
        let card = e.get("vcardArray")?.get(1)?.as_array()?;
        card.iter().find(|f| f.get(0).is_some_and(|n| n == "fn"))?.get(3)?.as_str()
    });
    std::iter::once(name).chain(holder_names).find_map(|text| {
        let upper = text.to_uppercase();
        let hit =
            catalogue::catalogue().iter().find(|e| e.networks.iter().any(|n| starts_word(&upper, n)))?;
        let shown =
            if text == name || name.is_empty() { text.to_owned() } else { format!("{name} ({text})") };
        Some((hit.id, crate::text::truncate(&shown, 120)))
    })
}

fn starts_word(text: &str, needle: &str) -> bool {
    text.match_indices(needle).any(|(i, _)| !text[..i].ends_with(char::is_alphanumeric))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn names_are_matched_by_whole_labels() {
        for (name, id) in [
            ("static.1.1.216.95.clients.your-server.de", "hetzner"),
            ("ip10.ip-51-75-10.eu", "ovhcloud"),
            ("45.76.1.1.vultrusercontent.com", "vultr"),
            ("1.1.90.34.bc.googleusercontent.com", "gcp"),
            ("51-15-1-1.rev.poneytelecom.eu", "scaleway"),
            ("ec2-1-2-3-4.eu-west-1.compute.amazonaws.com", "aws"),
            ("fly.dev", "flyio"),
        ] {
            assert_eq!(by_name(name), Some(id), "{name}");
        }
        for name in ["notfly.dev", "fly.dev.example.com", "example.com", ""] {
            assert_eq!(by_name(name), None, "{name}");
        }
    }

    #[test]
    fn registrations() {
        // Names and registrants as returned by the registries.
        let doc = |name: &str, role: &str, holder: &str| json!({ "name": name, "entities": [{ "roles": [role], "vcardArray": ["vcard", [["version", {}, "text", "4.0"], ["fn", {}, "text", holder]]] }] });
        for (name, holder, id) in [
            ("HETZNER-hel1-dc2", "HOS-GUN", "hetzner"),
            ("OVH_851326", "Someone Else", "ovhcloud"),
            ("NET-45-76-0-0-23", "Vultr Holdings, LLC", "vultr"),
            ("AT-88-Z", "Amazon Technologies Inc.", "aws"),
            ("ONLINE_NET_DEDICATED_SERVERS_NL", "ONLINE SAS NL", "scaleway"),
            ("GOOGL-2", "Google LLC", "gcp"),
            ("OPC1", "Oracle Corporation", "oracle"),
            ("AIBV", "Akamai International, BV", "akamai"),
        ] {
            assert_eq!(by_registration(&doc(name, "registrant", holder)).map(|r| r.0), Some(id), "{name}");
        }
        assert!(by_registration(&doc("GOGL", "registrant", "Google LLC")).is_none());
        assert!(by_registration(&doc("NET-1", "abuse", "Hetzner Online GmbH")).is_none());
        assert!(
            by_registration(
                &json!({ "entities": [{ "roles": 3 }, 4, { "roles": ["registrant"], "vcardArray": [] }] })
            )
            .is_none()
        );
        assert!(by_registration(&json!([])).is_none());
    }

    #[tokio::test]
    async fn refused_and_unusable_hosts_are_not_looked_up() {
        let p = NetPolicy::public_only();
        for host in ["127.0.0.1", "10.0.0.1", "[::1]", "", " ", "169.254.169.254"] {
            assert_eq!(detect_provider(host, &p).await, None, "{host}");
        }
    }
}
