//! MySQL and MariaDB client protocol: handshake, authentication and one text query.

use monitorly_core::check::FailureKind;
use sha1::Sha1;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};

use super::{
    MAX_MESSAGE, MAX_ROWS, Report, Target, TlsMode, connected, farewell, login_failed, query_failed, rows,
};
use crate::{
    Run,
    net::{BoxIo, Fail, Reader, Result, Verify, clip, connect, io_fail, read_exact, secure},
};

// Capability flags.
const LONG_PASSWORD: u32 = 1;
const CONNECT_WITH_DB: u32 = 1 << 3;
const PROTOCOL_41: u32 = 1 << 9;
const SSL: u32 = 1 << 11;
const TRANSACTIONS: u32 = 1 << 13;
const SECURE_CONNECTION: u32 = 1 << 15;
const PLUGIN_AUTH: u32 = 1 << 19;

const UTF8MB4: u8 = 45;

async fn read<S: AsyncRead + Unpin>(wire: &mut S) -> Result<(u8, Vec<u8>)> {
    let head = read_exact(wire, 4, 4).await?;
    let len = u32::from_le_bytes([head[0], head[1], head[2], 0]) as usize;
    let body = read_exact(wire, len, MAX_MESSAGE).await?;
    if body.is_empty() {
        return Err(not_mysql());
    }
    Ok((head[3], body))
}

async fn send<S: AsyncWrite + Unpin>(wire: &mut S, seq: u8, body: &[u8]) -> Result<()> {
    let mut m = (body.len() as u32).to_le_bytes()[..3].to_vec();
    m.push(seq);
    m.extend(body);
    wire.write_all(&m).await.map_err(|e| io_fail(&e, "Sending to MySQL failed"))?;
    wire.flush().await.map_err(|e| io_fail(&e, "Sending to MySQL failed"))
}

fn not_mysql() -> Fail {
    Fail::protocol("The server does not speak the MySQL protocol")
}

/// Text of an error packet, with or without an SQL state.
fn error_text(packet: &[u8]) -> String {
    let text = packet.get(3..).unwrap_or_default();
    let text = if text.first() == Some(&b'#') { text.get(6..).unwrap_or_default() } else { text };
    String::from_utf8_lossy(text).into_owned()
}

struct Greeting {
    version: String,
    capabilities: u32,
    salt: Vec<u8>,
    plugin: String,
}

impl Greeting {
    fn parse(packet: &[u8]) -> Result<Self> {
        let mut r = Reader(packet);
        match r.u8()? {
            10 => {}
            // Sent instead of a greeting, e.g. "Too many connections" or "Host is not allowed to connect".
            0xff => {
                return Err(Fail::protocol(format!(
                    "The server refused: {}",
                    clip(&error_text(packet), 160)
                )));
            }
            _ => return Err(not_mysql()),
        }
        let version = r.cstr()?;
        r.take(4)?;
        let mut salt = r.take(8)?.to_vec();
        r.take(1)?;
        let low = u16::from_le_bytes(r.array()?);
        r.take(3)?;
        let high = u16::from_le_bytes(r.array()?);
        let salt_len = usize::from(r.u8()?);
        r.take(10)?;
        let rest = r.take(salt_len.saturating_sub(8).max(13))?;
        salt.extend(rest.strip_suffix(&[0]).unwrap_or(rest));
        let plugin = String::from_utf8_lossy(r.0.split(|b| *b == 0).next().unwrap_or_default()).into_owned();
        Ok(Self { version, capabilities: u32::from(high) << 16 | u32::from(low), salt, plugin })
    }
}

/// The hashed password for challenge-response plugins; `None` for unsupported ones.
fn scramble(plugin: &str, password: &str, salt: &[u8]) -> Option<Vec<u8>> {
    fn mix(hash: &[u8], mask: &[u8]) -> Vec<u8> {
        hash.iter().zip(mask).map(|(a, b)| a ^ b).collect()
    }
    let known = ["mysql_native_password", "caching_sha2_password"].contains(&plugin);
    if known && password.is_empty() {
        return Some(vec![]);
    }
    match plugin {
        "mysql_native_password" => {
            let once = Sha1::digest(password);
            let mask = Sha1::new().chain_update(salt).chain_update(Sha1::digest(once)).finalize();
            Some(mix(&once, &mask))
        }
        "caching_sha2_password" => {
            let once = Sha256::digest(password);
            let mask = Sha256::new().chain_update(Sha256::digest(once)).chain_update(salt).finalize();
            Some(mix(&once, &mask))
        }
        _ => None,
    }
}

fn unsupported(plugin: &str) -> Fail {
    login_failed(&format!("the account uses the unsupported login method {}", clip(plugin, 40)))
}

pub(super) async fn check(run: &Run<'_>, url: &str, query: Option<&str>) -> Result<Report> {
    let t = Target::parse(url, &["mysql", "mariadb"], 3306)?;
    let mode = t.tls_mode()?;
    let mut tcp = connect(run, &t.host, t.port).await?.stream;
    run.stage("waiting for the MySQL greeting");
    let (mut seq, packet) = read(&mut tcp).await?;
    let greeting = Greeting::parse(&packet)?;
    if greeting.capabilities & PROTOCOL_41 == 0 {
        return Err(not_mysql());
    }

    let mut flags = LONG_PASSWORD | PROTOCOL_41 | TRANSACTIONS | SECURE_CONNECTION | PLUGIN_AUTH;
    if !t.database.is_empty() {
        flags |= CONNECT_WITH_DB;
    }
    let encrypted = mode != TlsMode::Off && greeting.capabilities & SSL != 0;
    if encrypted {
        flags |= SSL;
    }
    let mut hello = flags.to_le_bytes().to_vec();
    hello.extend((MAX_MESSAGE as u32).to_le_bytes());
    hello.push(UTF8MB4);
    hello.extend([0; 23]);
    let stream: BoxIo = if encrypted {
        seq = seq.wrapping_add(1);
        send(&mut tcp, seq, &hello).await?;
        let verify = if let TlsMode::Require(v) = mode { v } else { Verify::None };
        Box::new(secure(run, tcp, &t.host, verify, &[]).await?.stream)
    } else if matches!(mode, TlsMode::Require(_)) {
        return Err(Fail::new(FailureKind::Tls, "The server does not offer TLS"));
    } else {
        Box::new(tcp)
    };
    let mut wire = BufReader::new(stream);

    run.stage("logging in");
    // An unknown default plugin is not final: the server switches to the account's own method.
    let mut plugin = greeting.plugin.clone();
    let proof = scramble(&plugin, &t.password, &greeting.salt).unwrap_or_else(|| {
        plugin = "mysql_native_password".into();
        scramble(&plugin, &t.password, &greeting.salt).unwrap_or_default()
    });
    hello.extend(t.user.bytes().filter(|b| *b != 0));
    hello.push(0);
    hello.push(proof.len() as u8);
    hello.extend(proof);
    if !t.database.is_empty() {
        hello.extend(t.database.bytes().filter(|b| *b != 0));
        hello.push(0);
    }
    hello.extend(plugin.as_bytes());
    hello.push(0);
    send(&mut wire, seq.wrapping_add(1), &hello).await?;

    loop {
        let (seq, packet) = read(&mut wire).await?;
        let reply = seq.wrapping_add(1);
        match packet[0] {
            0x00 => break,
            0xff => return Err(login_failed(&error_text(&packet))),
            0xfe => {
                let mut r = Reader(&packet[1..]);
                plugin = r.cstr().map_err(|_| unsupported("mysql_old_password"))?;
                let salt = r.0.strip_suffix(&[0]).unwrap_or(r.0);
                let answer = match scramble(&plugin, &t.password, salt) {
                    Some(answer) => answer,
                    None if plugin == "mysql_clear_password" && encrypted => {
                        [t.password.as_bytes(), &[0]].concat()
                    }
                    None => return Err(unsupported(&plugin)),
                };
                send(&mut wire, reply, &answer).await?;
            }
            // caching_sha2_password: 3 = the server already knows the hash, 4 = send the password itself.
            0x01 if packet.get(1) == Some(&3) => {}
            0x01 if packet.get(1) == Some(&4) && encrypted => {
                send(&mut wire, reply, &[t.password.as_bytes(), &[0]].concat()).await?;
            }
            0x01 if packet.get(1) == Some(&4) => {
                return Err(login_failed("this account needs an encrypted connection, but TLS is off"));
            }
            _ => return Err(not_mysql()),
        }
    }

    let mut details = super::Details::from([
        ("tls".into(), encrypted.into()),
        ("server_version".into(), clip(&greeting.version, 60).into()),
    ]);
    let mut message = connected(Some(&greeting.version), "MySQL");
    if let Some(q) = query {
        run.stage("running the query");
        // Guards against accidental writes. Compatible servers without this statement still get the query.
        let _ = text_query(&mut wire, "START TRANSACTION READ ONLY").await;
        let n = text_query(&mut wire, q).await?;
        details.insert("rows".into(), n.into());
        message = rows(n);
    }
    farewell(&mut wire, &[1, 0, 0, 0, 1]).await;
    Ok(Report { message, details })
}

async fn text_query<S: AsyncRead + AsyncWrite + Unpin>(wire: &mut S, sql: &str) -> Result<usize> {
    send(wire, 0, &[&[3], sql.as_bytes()].concat()).await?;
    let (_, first) = read(wire).await?;
    match first[0] {
        0x00 => return Ok(0),
        0xff => return Err(query_failed(&error_text(&first))),
        // The server asks for a file from this machine.
        0xfb => return Err(query_failed("LOAD DATA LOCAL is not supported")),
        _ => {}
    }
    let end = |p: &[u8]| p[0] == 0xfe && p.len() < 9;
    // Column definitions, then rows, each closed by an end marker.
    while !end(&read(wire).await?.1) {}
    let mut n = 0;
    while n < MAX_ROWS {
        let (_, packet) = read(wire).await?;
        if end(&packet) {
            break;
        }
        if packet[0] == 0xff {
            return Err(query_failed(&error_text(&packet)));
        }
        n += 1;
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrambles_verify_like_a_server_would() {
        let salt = b"01234567890123456789";
        // The server stores SHA1(SHA1(password)) and recovers SHA1(password) from the reply.
        let reply = scramble("mysql_native_password", "secret", salt).unwrap();
        let stored = Sha1::digest(Sha1::digest("secret"));
        let mask = Sha1::new().chain_update(salt).chain_update(stored).finalize();
        let once: Vec<u8> = reply.iter().zip(mask).map(|(a, b)| a ^ b).collect();
        assert_eq!(Sha1::digest(once), stored);

        let reply = scramble("caching_sha2_password", "secret", salt).unwrap();
        let stored = Sha256::digest(Sha256::digest("secret"));
        let mask = Sha256::new().chain_update(stored).chain_update(salt).finalize();
        let once: Vec<u8> = reply.iter().zip(mask).map(|(a, b)| a ^ b).collect();
        assert_eq!(Sha256::digest(once), stored);

        assert_eq!(scramble("mysql_native_password", "", salt), Some(vec![]));
        assert_eq!(scramble("client_ed25519", "", salt), None);
    }

    #[test]
    fn hostile_greetings() {
        for g in [&b""[..], &[10], b"SSH-2.0-OpenSSH", &[10, b'8', 0, 1, 2]] {
            assert!(Greeting::parse(g).is_err());
        }
        let refused = [&[0xff, 0x10, 0x04][..], b"Too many connections"].concat();
        assert_eq!(
            Greeting::parse(&refused).err().unwrap().message,
            "The server refused: Too many connections"
        );
        assert_eq!(error_text(b"\xff\x01\x02#28000Access denied"), "Access denied");
        assert_eq!(error_text(b"\xff"), "");
    }
}
