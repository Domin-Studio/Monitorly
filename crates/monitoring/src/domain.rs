//! Domain registration checks through RDAP (RFC 9082/9083), the structured successor of WHOIS.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use monitorly_core::{
    Millis,
    check::{CheckOutcome, CheckStatus, DomainCheck, FailureKind},
    time,
};
use serde_json::Value;

use crate::{
    Run, http,
    net::{self, Fail, Result, clip, date, days, days_until},
};

const BOOTSTRAP: &str = "https://data.iana.org/rdap/dns.json";
const BOOTSTRAP_TTL: Duration = Duration::from_secs(24 * 3600);
/// Registrations change rarely and registries throttle eager clients.
const RECORD_TTL: Duration = Duration::from_secs(15 * 60);

type Servers = Arc<BTreeMap<String, String>>;

/// RDAP client with an in-memory cache of the server list and of recent answers.
pub(crate) struct Rdap {
    bootstrap: String,
    servers: Mutex<Option<(Instant, Servers)>>,
    records: Mutex<HashMap<String, (Instant, Arc<Registration>)>>,
}

impl Default for Rdap {
    fn default() -> Self {
        Self { bootstrap: BOOTSTRAP.into(), servers: Mutex::default(), records: Mutex::default() }
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Debug, Default, PartialEq)]
struct Registration {
    expires_at: Option<Millis>,
    registrar: Option<String>,
    nameservers: BTreeSet<String>,
    status: Vec<String>,
}

fn host(s: &str) -> String {
    s.trim().trim_end_matches('.').to_lowercase()
}

fn timestamp(s: &str) -> Option<Millis> {
    let s = s.trim();
    time::parse_rfc3339(s)
        // Some registries omit the time zone or the time.
        .or_else(|| time::parse(s, "%Y-%m-%dT%H:%M:%S%f"))
        .or_else(|| time::parse(s, "%Y -%m -%d "))
}

impl Registration {
    fn parse(v: &Value) -> Self {
        let list = |v: &Value, key: &str| v[key].as_array().cloned().unwrap_or_default();
        let has = |v: &Value, key: &str, want: &str| {
            list(v, key).iter().any(|r| r.as_str().is_some_and(|r| r.eq_ignore_ascii_case(want)))
        };
        // The registry's own date wins: registrars may report a later one that was not paid for yet.
        let expires_at = list(v, "events")
            .iter()
            .find(|e| e["eventAction"].as_str().is_some_and(|a| a.eq_ignore_ascii_case("expiration")))
            .and_then(|e| timestamp(e["eventDate"].as_str()?));
        let registrar = list(v, "entities").iter().find(|e| has(e, "roles", "registrar")).and_then(|e| {
            let field = e["vcardArray"][1].as_array()?.iter().find(|f| f[0] == "fn")?;
            Some(clip(field[3].as_str()?, 200)).filter(|s| !s.is_empty())
        });
        let nameservers =
            list(v, "nameservers").iter().filter_map(|n| n["ldhName"].as_str()).map(host).take(50).collect();
        let status =
            list(v, "status").iter().filter_map(|s| s.as_str()).map(|s| clip(s, 60)).take(20).collect();
        Self { expires_at, registrar, nameservers, status }
    }

    fn details(&self) -> BTreeMap<String, Value> {
        let mut d = BTreeMap::from([
            ("nameservers".to_owned(), self.nameservers.iter().cloned().collect::<Vec<_>>().into()),
            ("domain_status".to_owned(), self.status.clone().into()),
        ]);
        if let Some(at) = self.expires_at {
            d.insert("domain_expires_at".into(), at.into());
            d.insert("days_left".into(), days_until(at).into());
        }
        if let Some(r) = &self.registrar {
            d.insert("registrar".into(), r.clone().into());
        }
        d
    }
}

impl Rdap {
    async fn servers(&self, run: &Run<'_>) -> Result<Servers> {
        if let Some((at, servers)) = &*lock(&self.servers)
            && at.elapsed() < BOOTSTRAP_TTL
        {
            return Ok(servers.clone());
        }
        let unavailable = |why: String| {
            Fail::new(FailureKind::Internal, format!("Could not load the list of domain registries: {why}"))
        };
        let r =
            http::get(run, &self.bootstrap, "application/json").await.map_err(|f| unavailable(f.message))?;
        if !r.status.is_success() {
            return Err(unavailable(format!("IANA answered with status {}", r.status.as_u16())));
        }
        let mut servers = BTreeMap::new();
        for service in r.json()?["services"].as_array().into_iter().flatten() {
            let urls: Vec<_> =
                service[1].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
            let url = urls.iter().find(|u| u.starts_with("https://")).or(urls.first());
            for tld in service[0].as_array().into_iter().flatten().filter_map(Value::as_str) {
                if let Some(url) = url {
                    servers.insert(host(tld), format!("{}/", url.trim_end_matches('/')));
                }
            }
        }
        if servers.is_empty() {
            return Err(unavailable("the answer was empty".into()));
        }
        let servers = Arc::new(servers);
        *lock(&self.servers) = Some((Instant::now(), servers.clone()));
        Ok(servers)
    }

    /// Returns the registration and how long the registry took, unless it was cached.
    async fn lookup(&self, run: &Run<'_>, domain: &str) -> Result<(Arc<Registration>, Option<Duration>)> {
        if let Some((at, record)) = lock(&self.records).get(domain)
            && at.elapsed() < RECORD_TTL
        {
            return Ok((record.clone(), None));
        }
        let tld = domain.rsplit('.').next().unwrap_or(domain);
        let servers = self.servers(run).await?;
        // Registries may serve deeper zones such as `co.uk` separately; the longest match applies.
        let zones = domain.match_indices('.').map(|(i, _)| &domain[i + 1..]);
        let base = zones.into_iter().find_map(|z| servers.get(z)).ok_or_else(|| {
            Fail::protocol(format!(
                "The .{tld} registry does not offer RDAP, so the expiry date cannot be checked"
            ))
        })?;
        let r = http::get(run, &format!("{base}domain/{domain}"), "application/rdap+json, application/json")
            .await?;
        let status = r.status.as_u16();
        match status {
            200..=299 => {}
            400 | 404 | 422 => {
                let message = format!("{domain} is not registered; enter the domain without subdomains");
                return Err(Fail::new(FailureKind::Status, message));
            }
            429 => {
                return Err(Fail::new(
                    FailureKind::Status,
                    "The registry is limiting requests; check less often",
                ));
            }
            _ => {
                let message = format!("The .{tld} registry answered with status {status}");
                return Err(Fail::new(FailureKind::Status, message));
            }
        }
        let record =
            r.json().ok().filter(|v| v.is_object()).map(|v| Arc::new(Registration::parse(v))).ok_or_else(
                || Fail::protocol(format!("The .{tld} registry sent an answer that is not valid RDAP")),
            )?;
        let mut records = lock(&self.records);
        if records.len() >= 1000 {
            records.retain(|_, (at, _)| at.elapsed() < RECORD_TTL);
        }
        if records.len() < 1000 {
            records.insert(domain.to_owned(), (Instant::now(), record.clone()));
        }
        Ok((record, Some(r.total)))
    }

    pub async fn check(&self, run: &Run<'_>, c: &DomainCheck) -> Result<CheckOutcome> {
        let invalid = || Fail::protocol(format!("`{}` is not a domain name", clip(&c.domain, 100)));
        // Also converts internationalised names to their ASCII form.
        let domain = match url::Host::parse(&host(&c.domain)) {
            Ok(url::Host::Domain(d)) if d.contains('.') => d,
            _ => return Err(invalid()),
        };
        let (record, latency) = self.lookup(run, &domain).await?;
        let expired =
            |s: &String| matches!(s.to_lowercase().as_str(), "redemption period" | "pending delete");
        let expected: BTreeSet<_> =
            c.expected_nameservers.iter().map(|n| host(n)).filter(|n| !n.is_empty()).collect();
        let left = record.expires_at.map(days_until);
        let remaining = |n: i64| format!("The registration of {domain} expires in {}", days(n));
        let (status, kind, message) = if let Some(s) = record.status.iter().find(|s| expired(s)) {
            let message = format!("The registration of {domain} has lapsed ({s})");
            (CheckStatus::Down, Some(FailureKind::Expiry), message)
        } else if let (Some(..0), Some(at)) = (left, record.expires_at) {
            let message = format!("The registration of {domain} expired on {}", date(at));
            (CheckStatus::Down, Some(FailureKind::Expiry), message)
        } else if let Some(n) = left.filter(|n| *n < i64::from(c.critical_days)) {
            (CheckStatus::Down, Some(FailureKind::Expiry), remaining(n))
        } else if !expected.is_empty() && expected != record.nameservers {
            let found = record.nameservers.iter().cloned().collect::<Vec<_>>().join(", ");
            let found = if found.is_empty() { "none".into() } else { clip(&found, 160) };
            let message = format!("The registry lists different nameservers: {found}");
            (CheckStatus::Down, Some(FailureKind::Assertion), message)
        } else if let Some(n) = left {
            if n < i64::from(c.warn_days) {
                (CheckStatus::Degraded, Some(FailureKind::Expiry), remaining(n))
            } else {
                (CheckStatus::Up, None, format!("{domain} is registered for another {}", days(n)))
            }
        } else if expected.is_empty() {
            let tld = domain.rsplit('.').next().unwrap_or(&domain);
            let message = format!("The .{tld} registry does not publish expiry dates");
            return Err(Fail::protocol(message).with_all(record.details()));
        } else {
            (
                CheckStatus::Up,
                None,
                "The nameservers match; the registry does not publish an expiry date".into(),
            )
        };
        Ok(net::outcome(status, kind, latency, message, record.details()))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use monitorly_core::{check::CheckSpec, now_ms};
    use monitorly_security::NetPolicy;
    use serde_json::json;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    use super::*;
    use crate::{CheckContext, Checker, Inner, LocalAccess};

    fn record(days: i64) -> Value {
        let at = time::rfc3339(now_ms() + days * 86_400_000 + 60_000).unwrap();
        json!({
            "objectClassName": "domain",
            "events": [
                {"eventAction": "registration", "eventDate": "1995-08-14T04:00:00Z"},
                {"eventAction": "expiration", "eventDate": at},
            ],
            "entities": [
                {"roles": ["abuse"], "vcardArray": ["vcard", [["fn", {}, "text", "Abuse desk"]]]},
                {"roles": ["registrar"], "vcardArray": ["vcard", [["version", {}, "text", "4.0"], ["fn", {}, "text", "Example Registrar"]]]},
            ],
            "nameservers": [{"ldhName": "NS1.EXAMPLE.NET"}, {"ldhName": "ns2.example.net."}],
            "status": ["client transfer prohibited"],
        })
    }

    #[test]
    fn registry_dates_may_lack_the_zone_or_the_time() {
        for s in ["2027-01-19T00:00:00Z", " 2027-01-19T01:00:00+01:00", "2027-01-19T00:00:00.0", "2027-01-19"]
        {
            assert_eq!(timestamp(s), Some(1_800_316_800_000), "{s}");
        }
        assert_eq!(timestamp("9999-12-31T23:59:59Z"), Some(253_402_300_799_000));
        for s in ["", "never", "2027-02-30", "20270119", "2027-01-19T00:00"] {
            assert_eq!(timestamp(s), None, "{s}");
        }
        assert_eq!(net::date(253_402_300_799_000), "31 December 9999");
        assert_eq!(net::date(i64::MAX), "an unknown date");
    }

    /// Serves the bootstrap file and a few registrations; returns a checker that uses it and a counter.
    async fn registry() -> (Checker, Arc<AtomicUsize>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let hits = Arc::new(AtomicUsize::new(0));
        let (counter, own) = (hits.clone(), base.clone());
        tokio::spawn(async move {
            loop {
                let (mut s, _) = listener.accept().await.unwrap();
                counter.fetch_add(1, Ordering::SeqCst);
                let mut buf = vec![0; 4096];
                let n = s.read(&mut buf).await.unwrap();
                let request = String::from_utf8_lossy(&buf[..n]).into_owned();
                let path = request.split(' ').nth(1).unwrap_or_default();
                let mut lapsed = record(200);
                lapsed["status"] = json!(["redemption period"]);
                let mut undated = record(1);
                undated["events"] = json!([]);
                let (code, body) = match path {
                    "/dns.json" => {
                        (200, json!({"services": [[["test"], [own]], [["other"], []]]}).to_string())
                    }
                    "/domain/good.test" => (200, record(200).to_string()),
                    "/domain/warn.test" => (200, record(20).to_string()),
                    "/domain/critical.test" => (200, record(1).to_string()),
                    "/domain/expired.test" => (200, record(-10).to_string()),
                    "/domain/lapsed.test" => (200, lapsed.to_string()),
                    "/domain/undated.test" => (200, undated.to_string()),
                    "/domain/broken.test" => (200, "<html>".into()),
                    "/domain/busy.test" => (429, String::new()),
                    _ => (404, String::new()),
                };
                let head = format!("HTTP/1.1 {code} X\r\nContent-Length: {}\r\n\r\n", body.len());
                let _ = s.write_all(format!("{head}{body}").as_bytes()).await;
            }
        });
        let rdap = Rdap { bootstrap: format!("{base}/dns.json"), ..Rdap::default() };
        let inner = Inner { tls: net::Trust::new(&[]), rdap, sampler: Arc::default() };
        (Checker { inner: Arc::new(inner) }, hits)
    }

    async fn run(checker: &Checker, spec: Value) -> CheckOutcome {
        let spec: CheckSpec = serde_json::from_value(spec).unwrap();
        let ctx = CheckContext {
            policy: NetPolicy::permissive(),
            timeout: Duration::from_secs(5),
            local: LocalAccess::default(),
        };
        checker.run(&spec, &ctx).await
    }

    #[tokio::test]
    async fn verdicts() {
        let (checker, _) = registry().await;
        for (domain, status, kind, message) in [
            ("good.test", CheckStatus::Up, None, "good.test is registered for another 200 days"),
            ("GOOD.test.", CheckStatus::Up, None, "good.test is registered for another 200 days"),
            (
                "warn.test",
                CheckStatus::Degraded,
                Some(FailureKind::Expiry),
                "The registration of warn.test expires in 20 days",
            ),
            (
                "critical.test",
                CheckStatus::Down,
                Some(FailureKind::Expiry),
                "The registration of critical.test expires in 1 day",
            ),
            (
                "lapsed.test",
                CheckStatus::Down,
                Some(FailureKind::Expiry),
                "The registration of lapsed.test has lapsed (redemption period)",
            ),
            (
                "undated.test",
                CheckStatus::Down,
                Some(FailureKind::Protocol),
                "The .test registry does not publish expiry dates",
            ),
            (
                "broken.test",
                CheckStatus::Down,
                Some(FailureKind::Protocol),
                "The .test registry sent an answer that is not valid RDAP",
            ),
            (
                "busy.test",
                CheckStatus::Down,
                Some(FailureKind::Status),
                "The registry is limiting requests; check less often",
            ),
            (
                "none.test",
                CheckStatus::Down,
                Some(FailureKind::Status),
                "none.test is not registered; enter the domain without subdomains",
            ),
            (
                "a.other",
                CheckStatus::Down,
                Some(FailureKind::Protocol),
                "The .other registry does not offer RDAP, so the expiry date cannot be checked",
            ),
            ("1.2.3.4", CheckStatus::Down, Some(FailureKind::Protocol), "`1.2.3.4` is not a domain name"),
        ] {
            let o = run(&checker, json!({"type": "domain", "domain": domain})).await;
            assert_eq!((o.status, o.failure, o.message.as_str()), (status, kind, message));
        }
        let o = run(&checker, json!({"type": "domain", "domain": "expired.test"})).await;
        assert_eq!(o.failure, Some(FailureKind::Expiry));
        assert!(o.message.contains("expired on"), "{}", o.message);
    }

    #[tokio::test]
    async fn nameservers_and_details() {
        let (checker, hits) = registry().await;
        let spec = |ns: &[&str]| json!({"type": "domain", "domain": "good.test", "expected_nameservers": ns});
        let o = run(&checker, spec(&["ns2.example.net", "NS1.example.net."])).await;
        assert_eq!(o.status, CheckStatus::Up);
        assert_eq!(o.details["registrar"], "Example Registrar");
        assert_eq!(o.details["nameservers"], json!(["ns1.example.net", "ns2.example.net"]));
        assert!(o.details["domain_expires_at"].as_i64().unwrap() > now_ms());
        assert!(o.latency_ms.is_some());
        let o = run(&checker, spec(&["ns1.example.net"])).await;
        assert_eq!((o.status, o.failure), (CheckStatus::Down, Some(FailureKind::Assertion)));
        assert_eq!(hits.load(Ordering::SeqCst), 2, "server list and registration are cached");
    }

    #[test]
    fn lenient_dates() {
        assert_eq!(timestamp("2030-01-02T03:04:05Z"), timestamp("2030-01-02T03:04:05"));
        assert_eq!(timestamp("2030-01-02"), timestamp("2030-01-02T00:00:00.000Z"));
        assert_eq!(timestamp("soon"), None);
    }

    #[test]
    fn hostile_records_do_not_panic() {
        for v in [
            json!({}),
            json!({"events": 1, "entities": [{"roles": ["registrar"], "vcardArray": [[]]}], "nameservers": [1]}),
        ] {
            assert_eq!(Registration::parse(&v), Registration::default());
        }
    }
}
