//! MongoDB `hello` over OP_MSG. It needs no authentication and reports the replica set role.

use monitorly_core::check::FailureKind;
use serde_json::Value;
use tokio::io::{AsyncWriteExt, BufReader};

use super::{Details, MAX_MESSAGE, Report, connected, decode};
use crate::{
    Run, dns,
    net::{BoxIo, Fail, Reader, Result, Verify, clip, connect, io_fail, read_exact, secure},
};

const OP_MSG: u32 = 2013;

struct Seeds {
    hosts: Vec<(String, u16)>,
    srv: bool,
    tls: bool,
    verify: Verify,
}

/// MongoDB URLs may list several hosts, which generic URL parsers reject.
fn parse(url: &str) -> Result<Seeds> {
    let url = url.trim();
    let (srv, rest) = if let Some(r) = url.strip_prefix("mongodb+srv://") {
        (true, r)
    } else if let Some(r) = url.strip_prefix("mongodb://") {
        (false, r)
    } else {
        return Err(Fail::protocol("The connection URL must start with mongodb:// or mongodb+srv://"));
    };
    let (authority, tail) = rest.split_at(rest.find(['/', '?']).unwrap_or(rest.len()));
    let hosts = authority.rsplit('@').next().unwrap_or_default();
    let hosts = hosts
        .split(',')
        .filter(|h| !h.is_empty())
        .take(10)
        .map(|h| match h.rsplit_once(':') {
            Some((host, port)) if !port.ends_with(']') => port
                .parse()
                .map(|p| (decode(host), p))
                .map_err(|_| Fail::protocol("The connection URL has an invalid port")),
            _ => Ok((decode(h), 27017)),
        })
        .collect::<Result<Vec<_>>>()?;
    if hosts.is_empty() {
        return Err(Fail::protocol("The connection URL has no host"));
    }
    let query = tail.split_once('?').map_or("", |(_, q)| q);
    let mut seeds = Seeds { hosts, srv, tls: srv, verify: Verify::Full };
    for (k, v) in url::form_urlencoded::parse(query.as_bytes()) {
        let on = v.eq_ignore_ascii_case("true");
        match k.to_lowercase().as_str() {
            "tls" | "ssl" => seeds.tls = on,
            "tlsinsecure" | "tlsallowinvalidcertificates" if on => seeds.verify = Verify::None,
            _ => {}
        }
    }
    Ok(seeds)
}

pub(super) async fn check(run: &Run<'_>, url: &str) -> Result<Report> {
    let mut seeds = parse(url)?;
    if seeds.srv {
        run.stage("resolving the host name");
        let name = seeds.hosts[0].0.clone();
        let target = dns::srv(run, &format!("_mongodb._tcp.{name}")).await;
        seeds.hosts = vec![target.ok_or_else(|| {
            Fail::new(FailureKind::Dns, format!("{} has no MongoDB SRV record", clip(&name, 100)))
        })?];
    }
    // Any reachable member answers for the deployment.
    let mut last = None;
    let share = run.remaining() / seeds.hosts.len() as u32;
    for (host, port) in &seeds.hosts {
        match crate::net::within(share, hello(run, host, *port, &seeds)).await {
            Some(Ok(report)) => return Ok(report),
            Some(Err(e)) => last = Some(e),
            None => {}
        }
    }
    Err(last.unwrap_or_else(|| Fail::new(FailureKind::Timeout, "No MongoDB server answered in time")))
}

async fn hello(run: &Run<'_>, host: &str, port: u16, seeds: &Seeds) -> Result<Report> {
    let tcp = connect(run, host, port).await?.stream;
    let stream: BoxIo = if seeds.tls {
        Box::new(secure(run, tcp, host, seeds.verify, &[]).await?.stream)
    } else {
        Box::new(tcp)
    };
    let mut wire = BufReader::new(stream);
    run.stage("waiting for MongoDB");
    wire.write_all(&request()).await.map_err(|e| io_fail(&e, "Sending to MongoDB failed"))?;
    wire.flush().await.map_err(|e| io_fail(&e, "Sending to MongoDB failed"))?;

    let bad = || Fail::protocol("The server does not speak the MongoDB protocol");
    let head = read_exact(&mut wire, 16, 16).await?;
    let word = |i: usize| u32::from_le_bytes([head[i], head[i + 1], head[i + 2], head[i + 3]]);
    // Message flags (4 bytes) and one section of kind 0 (1 byte) precede the document.
    if word(12) != OP_MSG || word(0) < 16 + 5 {
        return Err(bad());
    }
    let body = read_exact(&mut wire, word(0) as usize - 16, MAX_MESSAGE).await?;
    if body[4] != 0 {
        return Err(bad());
    }
    let doc = document(&body[5..])?;
    if doc.get("ok").and_then(Value::as_f64) != Some(1.0) {
        let why = doc.get("errmsg").and_then(Value::as_str).unwrap_or("unknown error");
        return Err(Fail::protocol(format!("MongoDB answered with an error: {}", clip(why, 160))));
    }
    let flag = |k: &str| doc.get(k).and_then(Value::as_bool).unwrap_or(false);
    let role = if flag("isWritablePrimary") {
        "primary"
    } else if flag("secondary") {
        "secondary"
    } else if doc.get("msg").and_then(Value::as_str) == Some("isdbgrid") {
        "router"
    } else {
        "not ready"
    };
    let mut details = Details::from([("tls".into(), seeds.tls.into()), ("role".into(), role.into())]);
    for (from, to) in [("setName", "replica_set"), ("maxWireVersion", "wire_version")] {
        if let Some(v) = doc.get(from) {
            details.insert(to.into(), v.clone());
        }
    }
    Ok(Report { message: format!("{} ({role})", connected(None, "MongoDB")), details })
}

/// `{ hello: 1, $db: "admin" }` as an OP_MSG.
fn request() -> Vec<u8> {
    let mut doc = b"\x10hello\0\x01\0\0\0\x02$db\0\x06\0\0\0admin\0\0".to_vec();
    let len = (doc.len() as u32 + 4).to_le_bytes();
    doc.splice(..0, len);
    let mut m = (16 + 5 + doc.len() as u32).to_le_bytes().to_vec();
    m.extend(1u32.to_le_bytes());
    m.extend(0u32.to_le_bytes());
    m.extend(OP_MSG.to_le_bytes());
    m.extend([0; 5]);
    m.extend(doc);
    m
}

/// Reads the scalar top-level fields of a BSON document and skips everything else.
fn document(bytes: &[u8]) -> Result<Details> {
    let mut r = Reader(bytes);
    r.take(4)?;
    let mut out = Details::new();
    loop {
        let kind = r.u8()?;
        if kind == 0 {
            return Ok(out);
        }
        let key = r.cstr()?;
        let value = match kind {
            0x01 => f64::from_le_bytes(r.array()?).into(),
            0x02 => {
                let n = u32::from_le_bytes(r.array()?) as usize;
                let s = r.take(n)?;
                clip(&String::from_utf8_lossy(s.strip_suffix(&[0]).unwrap_or(s)), 200).into()
            }
            0x03 | 0x04 => {
                let n = u32::from_le_bytes(r.array()?) as usize;
                r.take(n.saturating_sub(4))?;
                continue;
            }
            0x05 => {
                let n = u32::from_le_bytes(r.array()?) as usize;
                r.take(n.saturating_add(1))?;
                continue;
            }
            0x07 => {
                r.take(12)?;
                continue;
            }
            0x08 => (r.u8()? != 0).into(),
            0x0a => Value::Null,
            0x10 => i32::from_le_bytes(r.array()?).into(),
            0x09 | 0x11 | 0x12 => i64::from_le_bytes(r.array()?).into(),
            _ => return Err(Fail::protocol("MongoDB sent a reply that could not be read")),
        };
        out.insert(key, value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls() {
        let s = parse("mongodb://user:p%40ss@a.test,b.test:27018/admin?tls=true&tlsInsecure=true").unwrap();
        assert_eq!(s.hosts, [("a.test".to_owned(), 27017), ("b.test".to_owned(), 27018)]);
        assert!(s.tls && s.verify == Verify::None);
        assert_eq!(parse("mongodb://[::1]:1").unwrap().hosts, [("[::1]".to_owned(), 1)]);
        assert_eq!(parse("mongodb://[::1]").unwrap().hosts, [("[::1]".to_owned(), 27017)]);
        assert!(parse("mongodb+srv://c.test/x").unwrap().tls);
        for bad in ["mongodb://u:hunter2@", "http://hunter2", "mongodb://u:hunter2@a:x"] {
            assert!(!parse(bad).err().unwrap().message.contains("hunter2"));
        }
    }

    #[test]
    fn request_is_consistent_and_parses_back() {
        let r = request();
        assert_eq!(u32::from_le_bytes([r[0], r[1], r[2], r[3]]) as usize, r.len());
        assert_eq!(u32::from_le_bytes([r[21], r[22], r[23], r[24]]) as usize, r.len() - 21);
        let d = document(&r[21..]).unwrap();
        assert_eq!((d["hello"].as_i64(), d["$db"].as_str()), (Some(1), Some("admin")));
    }

    #[test]
    fn hostile_documents() {
        for d in [
            &b""[..],
            b"\0\0\0\0",
            b"\0\0\0\0\x02a\0\xff\xff\xff\xffx",
            b"\0\0\0\0\x05a\0\xff\xff\xff\xff\0",
            b"\0\0\0\0\x7fa\0",
        ] {
            assert!(document(d).is_err());
        }
    }
}
