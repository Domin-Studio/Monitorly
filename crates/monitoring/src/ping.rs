//! ICMP echo.
//!
//! Tries an unprivileged datagram socket, then a raw one, then the system's `ping`. The last resort always
//! receives the address that already passed the network policy, never the host name.

use std::{net::IpAddr, process::Stdio, time::Duration};

use monitorly_core::check::{CheckOutcome, CheckStatus, FailureKind, PingCheck};
use regex::Regex;

use crate::{
    Run,
    net::{self, Fail, Result, ms},
};

pub(crate) async fn check(run: &Run<'_>, c: &PingCheck) -> Result<CheckOutcome> {
    run.stage("resolving the host name");
    let addrs = run.policy.resolve(&c.host, 0).await?;
    let ip = addrs.iter().find(|a| a.is_ipv4()).or(addrs.first()).map(|a| a.ip());
    let ip = ip.ok_or_else(|| Fail::new(FailureKind::Dns, format!("{} has no addresses", c.host)))?;
    let count = u32::from(c.count.clamp(1, 10));
    run.stage("waiting for replies");
    // Share the time so that a lossy host is reported as lossy instead of running into the timeout.
    let wait = (run.remaining().mul_f64(0.9) / count).min(Duration::from_secs(2));
    let times = match echo(ip, count, wait).await {
        Some(times) => times,
        None => system_ping(ip, count, wait).await?,
    };

    let received = times.len().min(count as usize);
    let loss = 100.0 * (1.0 - received as f64 / f64::from(count));
    let avg = (received > 0).then(|| times.iter().sum::<Duration>() / times.len() as u32);
    let mut details = std::collections::BTreeMap::from([
        ("ip".to_owned(), ip.to_string().into()),
        ("packets_sent".to_owned(), count.into()),
        ("packets_received".to_owned(), received.into()),
        ("loss_pct".to_owned(), ((loss * 10.0).round() / 10.0).into()),
    ]);
    if let (Some(min), Some(max)) = (times.iter().min(), times.iter().max()) {
        details.insert("min_ms".into(), ms(*min).into());
        details.insert("max_ms".into(), ms(*max).into());
    }
    let (status, kind, message) = if received == 0 {
        let message = format!("No reply to {count} ping{}", if count == 1 { "" } else { "s" });
        (CheckStatus::Down, Some(FailureKind::Timeout), message)
    } else if loss > f64::from(c.max_loss_pct) {
        let message = format!("Packet loss is {loss:.0}%, the limit is {}%", c.max_loss_pct);
        (CheckStatus::Down, Some(FailureKind::Threshold), message)
    } else {
        (CheckStatus::Up, None, format!("{received} of {count} pings answered"))
    };
    Ok(net::outcome(status, kind, avg, message, details))
}

/// Pings through an ICMP socket. `None` when the system does not let this process open one.
#[cfg(unix)]
async fn echo(ip: IpAddr, count: u32, wait: Duration) -> Option<Vec<Duration>> {
    use socket2::{Domain, Protocol, Socket, Type};
    use std::net::SocketAddr;
    use tokio::time::{Instant, sleep, timeout_at};

    let (domain, protocol) =
        if ip.is_ipv4() { (Domain::IPV4, Protocol::ICMPV4) } else { (Domain::IPV6, Protocol::ICMPV6) };
    let socket = Socket::new(domain, Type::DGRAM, Some(protocol))
        .or_else(|_| Socket::new(domain, Type::RAW, Some(protocol)))
        .ok()?;
    socket.set_nonblocking(true).ok()?;
    socket.connect(&SocketAddr::new(ip, 0).into()).ok()?;
    let socket = tokio::net::UdpSocket::from_std(socket.into()).ok()?;

    // Raw sockets see everybody's replies, so each packet carries a random token.
    let token: [u8; 16] = monitorly_security::random_bytes();
    let mut times = Vec::new();
    let mut buf = [0; 1500];
    for seq in 0..count as u16 {
        let sent = Instant::now();
        if let Err(e) = socket.send(&packet::request(ip, seq, &token)).await {
            if e.kind() == std::io::ErrorKind::PermissionDenied {
                return None;
            }
            sleep(wait.min(Duration::from_millis(200))).await;
            continue;
        }
        while let Ok(received) = timeout_at(sent + wait, socket.recv(&mut buf)).await {
            // An ICMP error for an earlier packet surfaces here; keep listening until the time is up.
            let Ok(n) = received else {
                sleep(Duration::from_millis(5)).await;
                continue;
            };
            if packet::is_reply(ip, &buf[..n], seq, &token) {
                times.push(sent.elapsed());
                sleep(Duration::from_millis(100).min(wait.saturating_sub(sent.elapsed()))).await;
                break;
            }
        }
    }
    Some(times)
}

/// Windows only offers ICMP to administrators or through an API that needs unsafe code.
#[cfg(not(unix))]
async fn echo(_: IpAddr, _: u32, _: Duration) -> Option<Vec<Duration>> {
    None
}

#[cfg(any(unix, test))]
mod packet {
    use std::net::IpAddr;

    pub fn request(ip: IpAddr, seq: u16, token: &[u8; 16]) -> Vec<u8> {
        let kind = if ip.is_ipv4() { 8 } else { 128 };
        let mut p = vec![kind, 0, 0, 0, token[0], token[1]];
        p.extend(seq.to_be_bytes());
        p.extend(token);
        // The kernel fills in the ICMPv6 checksum because it covers the source address.
        if ip.is_ipv4() {
            let sum = checksum(&p).to_be_bytes();
            p[2..4].copy_from_slice(&sum);
        }
        p
    }

    pub fn is_reply(ip: IpAddr, mut p: &[u8], seq: u16, token: &[u8; 16]) -> bool {
        // Raw IPv4 sockets (and macOS) deliver the IP header too.
        if ip.is_ipv4() && p.first().is_some_and(|b| b >> 4 == 4) {
            p = p.get(usize::from(p[0] & 15) * 4..).unwrap_or_default();
        }
        let kind = if ip.is_ipv4() { 0 } else { 129 };
        p.len() >= 24 && p[0] == kind && p[6..8] == seq.to_be_bytes() && p[8..24] == *token
    }

    pub fn checksum(p: &[u8]) -> u16 {
        let mut sum: u32 =
            p.chunks(2).map(|c| u32::from(c[0]) << 8 | u32::from(c.get(1).copied().unwrap_or(0))).sum();
        while sum > 0xffff {
            sum = (sum & 0xffff) + (sum >> 16);
        }
        !(sum as u16)
    }
}

async fn system_ping(ip: IpAddr, count: u32, wait: Duration) -> Result<Vec<Duration>> {
    let mut cmd = tokio::process::Command::new(if cfg!(windows) { "ping.exe" } else { "ping" });
    if cfg!(windows) {
        cmd.args(["-n", &count.to_string(), "-w", &wait.as_millis().to_string()]);
    } else {
        cmd.args(["-n", "-c", &count.to_string(), "-W", &wait.as_secs().max(1).to_string()]);
    }
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    cmd.arg(ip.to_string()).env("LC_ALL", "C").stdin(Stdio::null()).kill_on_drop(true);
    let output = cmd.output().await.map_err(|_| {
        Fail::new(
            FailureKind::Internal,
            "This machine allows neither ICMP sockets nor the ping command; grant CAP_NET_RAW or install ping",
        )
    })?;
    let times = parse(&String::from_utf8_lossy(&output.stdout), ip);
    // Exit codes 0 and 1 mean "some replies" and "none"; others are usage or permission errors.
    if times.is_empty() && !matches!(output.status.code(), Some(0 | 1)) {
        let why = net::clip(&String::from_utf8_lossy(&output.stderr), 120);
        return Err(Fail::new(FailureKind::Internal, format!("The ping command failed: {why}")));
    }
    Ok(times)
}

/// Extracts round-trip times from `ping` output in any language: a reply is a line that names the address
/// and ends in `=12 ms`, `<1ms` or a localised unit. Statistics lines do not name the address.
fn parse(output: &str, ip: IpAddr) -> Vec<Duration> {
    let Ok(time) = Regex::new(r"([=<])\s*(\d+(?:[.,]\d+)?)\s*(?:ms|[^\x00-\x7f])") else { return Vec::new() };
    let ip = ip.to_string();
    output
        .lines()
        .filter(|l| l.contains(&ip))
        .filter_map(|l| {
            let m = time.captures_iter(l).last()?;
            let value: f64 = m[2].replace(',', ".").parse().ok()?;
            // `<1ms` is an upper bound; the middle of the range is the best estimate.
            let value = if &m[1] == "<" { value / 2.0 } else { value };
            Duration::try_from_secs_f64(value / 1000.0).ok()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn millis(output: &str, ip: &str) -> Vec<f64> {
        parse(output, ip.parse().unwrap()).into_iter().map(ms).collect()
    }

    #[test]
    fn parses_windows_output() {
        let en = "\r\nPinging 1.1.1.1 with 32 bytes of data:\r\nReply from 1.1.1.1: bytes=32 time=12ms TTL=57\r\n\
                  Reply from 1.1.1.1: bytes=32 time<1ms TTL=57\r\nRequest timed out.\r\n\r\nPing statistics for 1.1.1.1:\r\n    \
                  Packets: Sent = 3, Received = 2, Lost = 1 (33% loss),\r\nApproximate round trip times in milli-seconds:\r\n    \
                  Minimum = 0ms, Maximum = 12ms, Average = 6ms\r\n";
        assert_eq!(millis(en, "1.1.1.1"), [12.0, 0.5]);
        assert_eq!(millis("Antwort von 1.1.1.1: Bytes=32 Zeit=14ms TTL=57\r\n", "1.1.1.1"), [14.0]);
        assert_eq!(millis("Réponse de 1.1.1.1 : octets=32 temps=9 ms TTL=57\r\n", "1.1.1.1"), [9.0]);
        assert_eq!(millis("Ответ от 1.1.1.1: число байт=32 время=15мс TTL=57\r\n", "1.1.1.1"), [15.0]);
        assert_eq!(millis("Reply from ::1: time<1ms\r\n", "::1"), [0.5]);
        assert!(millis("Reply from 10.0.0.1: Destination host unreachable.\r\n", "10.0.0.9").is_empty());
    }

    #[test]
    fn parses_linux_output() {
        let out = "PING 1.1.1.1 (1.1.1.1) 56(84) bytes of data.\n64 bytes from 1.1.1.1: icmp_seq=1 ttl=57 time=11.2 ms\n\
                   64 bytes from 1.1.1.1: icmp_seq=2 ttl=57 time=12,8 ms\n\n--- 1.1.1.1 ping statistics ---\n\
                   3 packets transmitted, 2 received, 33% packet loss, time 2003ms\nrtt min/avg/max/mdev = 11.2/12.0/12.8/0.8 ms\n";
        assert_eq!(millis(out, "1.1.1.1"), [11.2, 12.8]);
        let busybox = "64 bytes from 1.1.1.1: seq=0 ttl=57 time=10.123 ms\n";
        assert_eq!(millis(busybox, "1.1.1.1"), [10.12]);
    }

    #[test]
    fn icmp_packets() {
        let token = [7; 16];
        let v4: IpAddr = "1.1.1.1".parse().unwrap();
        let mut p = packet::request(v4, 3, &token);
        assert_eq!(packet::checksum(&p), 0, "a packet including its checksum sums to zero");
        assert!(!packet::is_reply(v4, &p, 3, &token), "a request is not a reply");
        p[0] = 0;
        assert!(packet::is_reply(v4, &p, 3, &token));
        assert!(!packet::is_reply(v4, &p, 4, &token));
        assert!(!packet::is_reply(v4, &p[..20], 3, &token));
        let mut with_header = vec![0x45; 20];
        with_header.extend(&p);
        assert!(packet::is_reply(v4, &with_header, 3, &token));
        assert!(!packet::is_reply(v4, &[0x4f], 3, &token));
    }
}
