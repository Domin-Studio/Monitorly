//! DNS record checks.

use std::{net::SocketAddr, time::Instant};

use hickory_resolver::{
    Resolver, TokioResolver,
    config::{NameServerConfig, ResolveHosts, ResolverConfig},
    net::{DnsError, NetError, runtime::TokioRuntimeProvider},
    proto::{
        op::ResponseCode,
        rr::{Name, RData, RecordType},
    },
};
use monitorly_core::check::{CheckOutcome, CheckStatus, DnsCheck, FailureKind};
use std::net::IpAddr;

use crate::{
    Run,
    net::{self, Fail, Result, clip},
};

fn parse_resolver(s: &str) -> Option<SocketAddr> {
    let s = s.trim();
    s.parse().ok().or_else(|| {
        let ip: IpAddr = s.trim_start_matches('[').trim_end_matches(']').parse().ok()?;
        Some(SocketAddr::new(ip, 53))
    })
}

/// A resolver without cache or hosts file, so every check sees what the DNS server says now.
/// The system's own resolver is exempt from the policy: the operator configured it, not the user.
fn resolver(run: &Run<'_>, custom: Option<&str>) -> Result<TokioResolver> {
    let internal = |e: NetError| {
        Fail::new(
            FailureKind::Internal,
            format!("Could not set up name resolution: {}", clip(&e.to_string(), 120)),
        )
    };
    let mut builder = match custom.map(str::trim).filter(|s| !s.is_empty()) {
        Some(s) => {
            let addr = parse_resolver(s).ok_or_else(|| {
                Fail::new(FailureKind::Dns, format!("`{}` is not a resolver address", clip(s, 60)))
            })?;
            run.policy.check_ip(addr.ip())?;
            let mut server = NameServerConfig::udp_and_tcp(addr.ip());
            server.connections.iter_mut().for_each(|c| c.port = addr.port());
            let config = ResolverConfig::from_parts(None, vec![], vec![server]);
            Resolver::builder_with_config(config, TokioRuntimeProvider::default())
        }
        None => Resolver::builder_tokio().map_err(internal)?,
    };
    let options = builder.options_mut();
    options.cache_size = 0;
    options.use_hosts_file = ResolveHosts::Never;
    options.attempts = 2;
    options.timeout = (run.remaining() / 3).max(std::time::Duration::from_millis(100));
    builder.build().map_err(internal)
}

/// Looks up `_service._tcp.host` and returns the best target. Used by checks whose clients honour SRV.
pub(crate) async fn srv(run: &Run<'_>, name: &str) -> Option<(String, u16)> {
    let answer = resolver(run, None).ok()?.lookup(fqdn(name)?, RecordType::SRV).await.ok()?;
    let mut targets: Vec<_> = answer
        .answers()
        .iter()
        .filter_map(|r| match &r.data {
            RData::SRV(s) => Some((s.priority, u16::MAX - s.weight, s.target.to_ascii(), s.port)),
            _ => None,
        })
        .collect();
    targets.sort();
    let (_, _, target, port) = targets.into_iter().next()?;
    let target = target.trim_end_matches('.');
    (!target.is_empty()).then(|| (target.to_owned(), port))
}

/// Absolute name, so that the machine's search domains are never appended.
fn fqdn(name: &str) -> Option<Name> {
    let mut n = Name::from_utf8(name.trim()).ok()?;
    n.set_fqdn(true);
    Some(n)
}

fn show(data: &RData) -> String {
    let host = |n: &Name| {
        let s = n.to_ascii().to_lowercase();
        if s == "." { s } else { s.trim_end_matches('.').to_owned() }
    };
    match data {
        RData::CNAME(n) => host(n),
        RData::NS(n) => host(n),
        RData::PTR(n) => host(n),
        RData::MX(m) => format!("{} {}", m.preference, host(&m.exchange)),
        RData::SRV(s) => format!("{} {} {} {}", s.priority, s.weight, s.port, host(&s.target)),
        RData::SOA(s) => format!(
            "{} {} {} {} {} {} {}",
            host(&s.mname),
            host(&s.rname),
            s.serial,
            s.refresh,
            s.retry,
            s.expire,
            s.minimum
        ),
        other => other.to_string(),
    }
}

/// Whether an answer satisfies an expected value. For MX, SRV and SOA the host name alone is enough.
fn matches(record: RecordType, answer: &str, expected: &str) -> bool {
    let expected = expected.trim();
    if record == RecordType::TXT {
        return answer == expected.trim_matches('"');
    }
    if let (Ok(a), Ok(b)) = (answer.parse::<IpAddr>(), expected.parse::<IpAddr>()) {
        return a == b;
    }
    let words = |s: &str| {
        s.split_whitespace().map(|w| w.trim_end_matches('.').replace('"', "")).collect::<Vec<_>>().join(" ")
    };
    let (answer, expected) = (words(answer), words(expected));
    if record == RecordType::CAA {
        return answer == expected;
    }
    let short = match record {
        RecordType::MX | RecordType::SRV => answer.rsplit(' ').next(),
        RecordType::SOA => answer.split(' ').next(),
        _ => None,
    };
    answer.eq_ignore_ascii_case(&expected) || short.is_some_and(|s| s.eq_ignore_ascii_case(&expected))
}

pub(crate) async fn check(run: &Run<'_>, c: &DnsCheck) -> Result<CheckOutcome> {
    let record: RecordType = c.record.trim().to_uppercase().parse().map_err(|_| {
        Fail::new(FailureKind::Dns, format!("`{}` is not a record type", clip(&c.record, 20)))
    })?;
    let name = match (record, c.name.trim().parse::<IpAddr>()) {
        (RecordType::PTR, Ok(ip)) => Name::from(ip),
        _ => fqdn(&c.name).ok_or_else(|| {
            Fail::new(FailureKind::Dns, format!("`{}` is not a DNS name", clip(&c.name, 100)))
        })?,
    };
    let resolver = resolver(run, c.resolver.as_deref())?;
    run.stage("waiting for the DNS answer");
    let started = Instant::now();
    let answer = resolver.lookup(name, record).await.map_err(|e| lookup_fail(&e, c, record))?;
    let latency = started.elapsed();
    let mut records: Vec<String> =
        answer.answers().iter().filter(|r| r.record_type() == record).map(|r| show(&r.data)).collect();
    records.sort();
    if records.is_empty() {
        return Err(Fail::new(FailureKind::Dns, format!("{} has no {record} records", c.name)));
    }

    let expected: Vec<&String> = c.expected.iter().filter(|e| !e.trim().is_empty()).collect();
    let missing: Vec<_> =
        expected.iter().filter(|e| !records.iter().any(|r| matches(record, r, e))).collect();
    let extra: Vec<_> = records.iter().filter(|r| !expected.iter().any(|e| matches(record, r, e))).collect();
    let problem = if let Some(first) = missing.first() {
        let found = clip(&records.join(", "), 120);
        Some(format!("Expected {record} record {} is missing; found {found}", clip(first, 80)))
    } else if c.exact && !expected.is_empty() && !extra.is_empty() {
        let list = extra.iter().map(|r| clip(r, 60)).collect::<Vec<_>>().join(", ");
        Some(format!("Unexpected {record} record: {}", clip(&list, 160)))
    } else {
        None
    };
    let n = records.len();
    let details = std::collections::BTreeMap::from([(
        "records".to_owned(),
        records.iter().take(50).map(|r| clip(r, 500)).collect::<Vec<_>>().into(),
    )]);
    let up = || format!("{n} {record} record{} found", if n == 1 { "" } else { "s" });
    let status = if problem.is_some() { CheckStatus::Down } else { CheckStatus::Up };
    let kind = problem.is_some().then_some(FailureKind::Assertion);
    Ok(net::outcome(status, kind, Some(latency), problem.unwrap_or_else(up), details))
}

fn lookup_fail(e: &NetError, c: &DnsCheck, record: RecordType) -> Fail {
    let code = match e {
        NetError::Dns(DnsError::NoRecordsFound(n)) => Some(n.response_code),
        NetError::Dns(DnsError::ResponseCode(code)) => Some(*code),
        NetError::Timeout => {
            return Fail::new(FailureKind::Timeout, "The DNS server did not answer");
        }
        _ => None,
    };
    let name = clip(&c.name, 100);
    let message = match code {
        Some(ResponseCode::NXDomain) => format!("{name} does not exist"),
        Some(ResponseCode::NoError) => format!("{name} has no {record} records"),
        Some(ResponseCode::ServFail) => format!("The DNS server failed to answer for {name}"),
        Some(ResponseCode::Refused) => format!("The DNS server refused to answer for {name}"),
        Some(code) => format!("The DNS server answered with an error: {code}"),
        None => format!("The DNS lookup failed: {}", clip(&e.to_string(), 120)),
    };
    Fail::new(FailureKind::Dns, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolver_addresses() {
        assert_eq!(parse_resolver("1.1.1.1"), Some("1.1.1.1:53".parse().unwrap()));
        assert_eq!(parse_resolver("1.1.1.1:5353"), Some("1.1.1.1:5353".parse().unwrap()));
        assert_eq!(parse_resolver("::1"), Some("[::1]:53".parse().unwrap()));
        assert_eq!(parse_resolver("[::1]:54"), Some("[::1]:54".parse().unwrap()));
        assert_eq!(parse_resolver("dns.example.com"), None);
    }

    #[test]
    fn expected_values_are_normalised() {
        use RecordType::*;
        assert!(matches(MX, "10 mail.example.com", "Mail.Example.com."));
        assert!(matches(MX, "10 mail.example.com", "10 mail.example.com."));
        assert!(!matches(MX, "10 mail.example.com", "20 mail.example.com"));
        assert!(matches(AAAA, "2001:db8::1", "2001:DB8:0:0::1"));
        assert!(matches(NS, "ns1.example.com", "NS1.example.com."));
        assert!(matches(TXT, "v=spf1 -all", "\"v=spf1 -all\"") && !matches(TXT, "Token", "token"));
        assert!(matches(CAA, "0 issue \"letsencrypt.org\"", "0 issue letsencrypt.org"));
        assert!(matches(SRV, "0 5 443 a.example.com", "a.example.com"));
    }
}
