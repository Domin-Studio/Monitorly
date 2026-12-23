//! PostgreSQL frontend protocol 3.0: optional TLS, authentication and one simple query.

use base64::{Engine, prelude::BASE64_STANDARD};
use hmac::{Hmac, KeyInit, Mac};
use md5::Md5;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt, BufReader};

use super::{
    MAX_MESSAGE, MAX_ROWS, Report, Target, TlsMode, Wire, connected, farewell, login_failed, query_failed,
    rows,
};
use crate::{
    Run,
    net::{BoxIo, Fail, Reader, Result, Verify, clip, connect, io_fail, read_exact, secure},
};

const SSL_REQUEST: [u8; 8] = [0, 0, 0, 8, 4, 210, 22, 47];

struct Message {
    kind: u8,
    body: Vec<u8>,
}

async fn read(wire: &mut Wire) -> Result<Message> {
    let head = read_exact(wire, 5, 5).await?;
    let len = u32::from_be_bytes([head[1], head[2], head[3], head[4]]) as usize;
    if len < 4 {
        return Err(Fail::protocol("The server does not speak the PostgreSQL protocol"));
    }
    Ok(Message { kind: head[0], body: read_exact(wire, len - 4, MAX_MESSAGE).await? })
}

async fn send(wire: &mut Wire, kind: Option<u8>, body: &[u8]) -> Result<()> {
    let mut m: Vec<u8> = kind.into_iter().collect();
    m.extend((body.len() as u32 + 4).to_be_bytes());
    m.extend(body);
    wire.write_all(&m).await.map_err(|e| io_fail(&e, "Sending to PostgreSQL failed"))?;
    wire.flush().await.map_err(|e| io_fail(&e, "Sending to PostgreSQL failed"))
}

/// The human-readable part of an ErrorResponse.
fn error_text(body: &[u8]) -> String {
    let mut r = Reader(body);
    while let Ok(kind) = r.u8() {
        match (kind, r.cstr()) {
            (b'M', Ok(text)) => return text,
            (0, _) | (_, Err(_)) => break,
            _ => {}
        }
    }
    "unknown error".into()
}

async fn open(run: &Run<'_>, t: &Target) -> Result<(Wire, bool)> {
    let mode = t.tls_mode()?;
    let mut tcp = connect(run, &t.host, t.port).await?.stream;
    if mode == TlsMode::Off {
        return Ok((BufReader::new(Box::new(tcp) as BoxIo), false));
    }
    run.stage("negotiating TLS");
    tcp.write_all(&SSL_REQUEST).await.map_err(|e| io_fail(&e, "Sending to PostgreSQL failed"))?;
    // Exactly one byte: anything the server sends early must not be mistaken for encrypted data.
    let answer = tcp.read_u8().await.map_err(|e| io_fail(&e, "Reading from PostgreSQL failed"))?;
    match (answer, mode) {
        (b'S', _) => {
            let verify = if let TlsMode::Require(v) = mode { v } else { Verify::None };
            let tls = secure(run, tcp, &t.host, verify, &[b"postgresql"]).await?;
            Ok((BufReader::new(Box::new(tls.stream) as BoxIo), true))
        }
        (b'N' | b'E', TlsMode::Require(_)) => {
            Err(Fail::new(monitorly_core::check::FailureKind::Tls, "The server does not offer TLS"))
        }
        (b'N', _) => Ok((BufReader::new(Box::new(tcp) as BoxIo), false)),
        _ => Err(Fail::protocol("The server does not speak the PostgreSQL protocol")),
    }
}

pub(super) async fn check(run: &Run<'_>, url: &str, query: Option<&str>) -> Result<Report> {
    let t = Target::parse(url, &["postgres", "postgresql"], 5432)?;
    let (mut wire, encrypted) = open(run, &t).await?;
    run.stage("logging in");
    let user = if t.user.is_empty() { "postgres" } else { &t.user };
    let mut startup = vec![0, 3, 0, 0];
    for (k, v) in [
        ("user", user),
        ("database", if t.database.is_empty() { user } else { &t.database }),
        ("application_name", "monitorly"),
        ("client_encoding", "UTF8"),
    ] {
        startup.extend(k.as_bytes());
        startup.push(0);
        // A zero byte would end the value early and let the rest be read as further parameters.
        startup.extend(v.bytes().filter(|b| *b != 0));
        startup.push(0);
    }
    startup.push(0);
    send(&mut wire, None, &startup).await?;

    let mut scram: Option<Scram> = None;
    let mut version = None;
    loop {
        let m = read(&mut wire).await?;
        let mut body = Reader(&m.body);
        match m.kind {
            b'E' => return Err(login_failed(&error_text(&m.body))),
            b'R' => match u32::from_be_bytes(body.array()?) {
                0 => {}
                3 => send(&mut wire, Some(b'p'), &[t.password.as_bytes(), &[0]].concat()).await?,
                5 => {
                    let salt: [u8; 4] = body.array()?;
                    let inner = hex::encode(Md5::digest([t.password.as_bytes(), user.as_bytes()].concat()));
                    let outer = hex::encode(Md5::digest([inner.as_bytes(), &salt].concat()));
                    send(&mut wire, Some(b'p'), format!("md5{outer}\0").as_bytes()).await?;
                }
                10 => {
                    if !body.0.split(|b| *b == 0).any(|m| m == b"SCRAM-SHA-256") {
                        return Err(login_failed("the server asks for an unsupported login method"));
                    }
                    let s = Scram::new(hex::encode(monitorly_security::random_bytes::<18>()));
                    let first = s.client_first();
                    let mut reply = b"SCRAM-SHA-256\0".to_vec();
                    reply.extend((first.len() as u32).to_be_bytes());
                    reply.extend(first.as_bytes());
                    send(&mut wire, Some(b'p'), &reply).await?;
                    scram = Some(s);
                }
                11 => {
                    let s = scram.as_mut().ok_or_else(|| Fail::protocol("Unexpected login message"))?;
                    let answer = s.client_final(&String::from_utf8_lossy(body.0), &t.password)?;
                    send(&mut wire, Some(b'p'), answer.as_bytes()).await?;
                }
                12 => {
                    let expected = scram.as_ref().map(|s| s.server_final.as_str());
                    if expected.is_none_or(|e| e.is_empty() || e.as_bytes() != body.0) {
                        return Err(login_failed("the server could not prove that it knows the password"));
                    }
                }
                _ => return Err(login_failed("the server asks for an unsupported login method")),
            },
            b'S' => {
                if body.cstr()? == "server_version" {
                    version = Some(body.cstr()?);
                }
            }
            b'Z' => break,
            b'K' | b'N' | b'v' => {}
            _ => return Err(Fail::protocol("The server does not speak the PostgreSQL protocol")),
        }
    }

    let mut details = super::Details::from([("tls".into(), encrypted.into())]);
    if let Some(v) = &version {
        details.insert("server_version".into(), clip(v, 60).into());
    }
    let mut message = connected(version.as_deref(), "PostgreSQL");
    if let Some(q) = query {
        run.stage("running the query");
        // Guards against accidental writes by a statement that runs every minute.
        simple_query(&mut wire, "BEGIN READ ONLY").await?;
        let n = simple_query(&mut wire, q).await?;
        details.insert("rows".into(), n.into());
        message = rows(n);
    }
    farewell(&mut wire, &[b'X', 0, 0, 0, 4]).await;
    Ok(Report { message, details })
}

async fn simple_query(wire: &mut Wire, sql: &str) -> Result<usize> {
    if sql.contains('\0') {
        return Err(query_failed("it contains a zero byte"));
    }
    send(wire, Some(b'Q'), format!("{sql}\0").as_bytes()).await?;
    let mut n = 0;
    let mut error = None;
    loop {
        let m = read(wire).await?;
        match m.kind {
            b'E' => error = Some(query_failed(&error_text(&m.body))),
            b'D' => n += 1,
            b'G' | b'W' => return Err(query_failed("COPY FROM is not supported")),
            b'Z' => return error.map_or(Ok(n), Err),
            _ => {}
        }
        if n >= MAX_ROWS {
            return Ok(n);
        }
    }
}

/// SCRAM-SHA-256 (RFC 5802, RFC 7677) without channel binding.
struct Scram {
    nonce: String,
    /// The final message a server that knows the password must send.
    server_final: String,
}

fn hmac(key: &[u8], data: &[&[u8]]) -> [u8; 32] {
    let mut mac =
        <Hmac<Sha256> as KeyInit>::new_from_slice(key).unwrap_or_else(|_| unreachable!("any length works"));
    data.iter().for_each(|d| mac.update(d));
    mac.finalize().into_bytes().into()
}

fn xor<const N: usize>(mut a: [u8; N], b: &[u8]) -> [u8; N] {
    a.iter_mut().zip(b).for_each(|(a, b)| *a ^= b);
    a
}

impl Scram {
    fn new(nonce: String) -> Self {
        Self { nonce, server_final: String::new() }
    }

    fn client_first(&self) -> String {
        format!("n,,n=,r={}", self.nonce)
    }

    fn client_final(&mut self, server_first: &str, password: &str) -> Result<String> {
        let bad = || Fail::protocol("The server sent an invalid login challenge");
        let field = |k: &str| server_first.split(',').find_map(|f| f.strip_prefix(k)).ok_or_else(bad);
        let nonce = field("r=")?;
        let salt = BASE64_STANDARD.decode(field("s=")?).map_err(|_| bad())?;
        let rounds: u32 = field("i=")?.parse().map_err(|_| bad())?;
        if !nonce.starts_with(&self.nonce) || nonce.len() == self.nonce.len() {
            return Err(bad());
        }
        // PostgreSQL uses 4096. A hostile server could otherwise keep this machine busy for hours.
        if !(1..=200_000).contains(&rounds) {
            return Err(Fail::protocol(format!("The server asks for {rounds} password hashing rounds")));
        }
        let mut block = hmac(password.as_bytes(), &[&salt, &[0, 0, 0, 1]]);
        let mut salted = block;
        for _ in 1..rounds {
            block = hmac(password.as_bytes(), &[&block]);
            salted = xor(salted, &block);
        }
        let client_key = hmac(&salted, &[b"Client Key"]);
        let stored_key: [u8; 32] = Sha256::digest(client_key).into();
        let without_proof = format!("c=biws,r={nonce}");
        let auth = format!("n=,r={},{server_first},{without_proof}", self.nonce);
        let proof = xor(client_key, &hmac(&stored_key, &[auth.as_bytes()]));
        let server_key = hmac(&salted, &[b"Server Key"]);
        let signature = hmac(&server_key, &[auth.as_bytes()]);
        self.server_final = format!("v={}", BASE64_STANDARD.encode(signature));
        Ok(format!("{without_proof},p={}", BASE64_STANDARD.encode(proof)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A second implementation of the exchange, from the server's side of RFC 5802.
    #[test]
    fn scram_proof_verifies() {
        let mut s = Scram::new("rOprNGfwEbeRWgbNEkqO".into());
        let first = "r=rOprNGfwEbeRWgbNEkqO%hvYDpWUa2RaTCAfuxFIlj)hNlF$k0,s=W22ZaJ0SNY7soEsUEjb6gQ==,i=4096";
        let answer = s.client_final(first, "pencil").unwrap();
        let (head, proof) = answer.rsplit_once(",p=").unwrap();
        let proof = BASE64_STANDARD.decode(proof).unwrap();
        // Published values for this salt and password (RFC 7677 test vector).
        let server_key = "wfPLwcE6nTWhTAmQ7tl2KeoiWGPlZqQxSrmfPwDl2dU=";
        let stored_key = BASE64_STANDARD.decode("WG5d8oPm3OtcPnkdi4Uo7BkeZkBFzpcXkuLmtbsT4qY=").unwrap();
        let auth = format!("n=,r=rOprNGfwEbeRWgbNEkqO,{first},{head}");
        let client_key = xor(hmac(&stored_key, &[auth.as_bytes()]), &proof);
        assert_eq!(Sha256::digest(client_key).as_slice(), stored_key);
        let signature = hmac(&BASE64_STANDARD.decode(server_key).unwrap(), &[auth.as_bytes()]);
        assert_eq!(s.server_final, format!("v={}", BASE64_STANDARD.encode(signature)));
    }

    #[test]
    fn scram_rejects_hostile_challenges() {
        for first in
            ["", "r=abcX,s=AA==", "r=other,s=AA==,i=1", "r=abc,s=AA==,i=1", "r=abcX,s=AA==,i=4000000000"]
        {
            assert!(Scram::new("abc".into()).client_final(first, "x").is_err(), "{first}");
        }
    }

    #[test]
    fn error_responses() {
        assert_eq!(error_text(b"SFATAL\0C28P01\0Mno such user\0\0"), "no such user");
        assert_eq!(error_text(b"SFATAL"), "unknown error");
        assert_eq!(error_text(b""), "unknown error");
    }
}
