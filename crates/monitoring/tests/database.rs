mod common;

use std::sync::{Arc, Mutex};

use base64::{Engine, prelude::BASE64_STANDARD};
use common::*;
use hmac::{Hmac, KeyInit, Mac};
use monitorly_core::check::{CheckOutcome, FailureKind};
use monitorly_monitoring::Checker;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_rustls::TlsAcceptor;

fn db(engine: &str, url: String, query: Option<&str>) -> Value {
    json!({"type": "database", "engine": engine, "url": url, "query": query})
}

/// Messages may end up in notifications, so no outcome may contain the password.
async fn check(engine: &str, url: String, query: Option<&str>) -> CheckOutcome {
    let o = run(db(engine, url, query)).await;
    assert!(!serde_json::to_string(&o).unwrap().contains("s3cret"), "{o:?}");
    o
}

// PostgreSQL

fn pg(kind: u8, body: &[u8]) -> Vec<u8> {
    let mut m = vec![kind];
    m.extend((body.len() as u32 + 4).to_be_bytes());
    m.extend(body);
    m
}

async fn pg_read(s: &mut Box<dyn Stream>) -> Option<(u8, Vec<u8>)> {
    let kind = s.read_u8().await.ok()?;
    let mut body = vec![0; s.read_u32().await.ok()? as usize - 4];
    s.read_exact(&mut body).await.ok()?;
    Some((kind, body))
}

fn hmac(key: &[u8], data: &[u8]) -> Vec<u8> {
    let mut m = <Hmac<Sha256> as KeyInit>::new_from_slice(key).unwrap();
    m.update(data);
    m.finalize().into_bytes().to_vec()
}

/// The server side of SCRAM-SHA-256 for the password `s3cret`. `honest` servers prove they know it too.
async fn scram(s: &mut Box<dyn Stream>, honest: bool) -> Option<bool> {
    s.write_all(&pg(b'R', b"\0\0\0\x0aSCRAM-SHA-256-PLUS\0SCRAM-SHA-256\0\0")).await.ok()?;
    let (_, m) = pg_read(s).await?;
    let first = String::from_utf8_lossy(&m[18..]).into_owned();
    let bare = first.strip_prefix("n,,")?;
    let nonce = format!("{}server", bare.split("r=").nth(1)?);
    let challenge = format!("r={nonce},s=c2FsdA==,i=4096");
    s.write_all(&pg(b'R', &[b"\0\0\0\x0b", challenge.as_bytes()].concat())).await.ok()?;
    let (_, m) = pg_read(s).await?;
    let last = String::from_utf8(m).ok()?;
    let (without_proof, proof) = last.split_once(",p=")?;
    let mut block = hmac(b"s3cret", b"salt\0\0\0\x01");
    let mut salted = block.clone();
    for _ in 1..4096 {
        block = hmac(b"s3cret", &block);
        salted.iter_mut().zip(&block).for_each(|(a, b)| *a ^= b);
    }
    let auth = format!("{bare},{challenge},{without_proof}");
    let stored = Sha256::digest(hmac(&salted, b"Client Key"));
    let signature = hmac(&stored, auth.as_bytes());
    let proof = BASE64_STANDARD.decode(proof).ok()?;
    let key: Vec<u8> = proof.iter().zip(signature).map(|(a, b)| a ^ b).collect();
    if Sha256::digest(key) != stored {
        return Some(false);
    }
    let server = hmac(&hmac(&salted, b"Server Key"), auth.as_bytes());
    let server = if honest { server } else { vec![0; 32] };
    let last = format!("v={}", BASE64_STANDARD.encode(server));
    s.write_all(&pg(b'R', &[b"\0\0\0\x0c", last.as_bytes()].concat())).await.ok()?;
    Some(true)
}

#[derive(Clone, Copy, PartialEq)]
enum Login {
    Trust,
    Md5,
    Scram,
    Impostor,
}

/// A server for user `ada` with password `s3cret`. Returns the queries it received.
async fn postgres(login: Login, tls: Option<TlsAcceptor>) -> (u16, Arc<Mutex<Vec<String>>>) {
    let queries = Arc::new(Mutex::new(Vec::new()));
    let log = queries.clone();
    let addr = tcp(move |mut tcp| {
        let (tls, log) = (tls.clone(), log.clone());
        async move {
            let mut start = [0; 8];
            if tcp.read_exact(&mut start).await.is_err() {
                return;
            }
            let mut s: Box<dyn Stream> = if start == [0, 0, 0, 8, 4, 210, 22, 47] {
                let _ = tcp.write_all(if tls.is_some() { b"S" } else { b"N" }).await;
                let mut s: Box<dyn Stream> = match tls {
                    Some(a) => match a.accept(tcp).await {
                        Ok(s) => Box::new(s),
                        Err(_) => return,
                    },
                    None => Box::new(tcp),
                };
                if s.read_exact(&mut start).await.is_err() {
                    return;
                }
                s
            } else {
                Box::new(tcp)
            };
            let mut rest = vec![0; u32::from_be_bytes(start[..4].try_into().unwrap()) as usize - 8];
            s.read_exact(&mut rest).await.unwrap();
            assert!(String::from_utf8_lossy(&rest).contains("user\0ada\0database\0shop\0"));
            let accepted = match login {
                Login::Trust => true,
                Login::Md5 => {
                    s.write_all(&pg(b'R', b"\0\0\0\x05SALT")).await.unwrap();
                    let Some((_, m)) = pg_read(&mut s).await else { return };
                    let inner = hex::encode(md5::Md5::digest(b"s3cretada"));
                    let outer = hex::encode(md5::Md5::digest(format!("{inner}SALT")));
                    m == format!("md5{outer}\0").as_bytes()
                }
                Login::Scram | Login::Impostor => match scram(&mut s, login == Login::Scram).await {
                    Some(ok) => ok,
                    None => return,
                },
            };
            if !accepted {
                let _ = s
                    .write_all(&pg(
                        b'E',
                        b"SFATAL\0C28P01\0Mpassword authentication failed for user \"ada\"\0\0",
                    ))
                    .await;
                return;
            }
            let ready = pg(b'Z', b"I");
            let hello =
                [pg(b'R', &[0; 4]), pg(b'S', b"server_version\x0017.2\0"), pg(b'K', &[0; 8]), ready.clone()]
                    .concat();
            let _ = s.write_all(&hello).await;
            while let Some((b'Q', q)) = pg_read(&mut s).await {
                let q = String::from_utf8_lossy(&q).trim_end_matches('\0').to_owned();
                let reply = match q.as_str() {
                    "SELECT 2" => {
                        [pg(b'T', b"\0\0"), pg(b'D', b"\0\0"), pg(b'D', b"\0\0"), pg(b'C', b"SELECT 2\0")]
                            .concat()
                    }
                    "SELECT bad" => pg(b'E', b"SERROR\0Mcolumn \"bad\" does not exist\0\0"),
                    "HUGE" => vec![b'D', 0x7f, 0xff, 0xff, 0xff],
                    "MANY" => pg(b'D', b"\0\0").repeat(20_000),
                    _ => pg(b'C', b"OK\0"),
                };
                log.lock().unwrap().push(q);
                let _ = s.write_all(&[reply, ready.clone()].concat()).await;
            }
        }
    })
    .await;
    (addr.port(), queries)
}

#[tokio::test]
async fn postgres_logins() {
    for login in [Login::Trust, Login::Md5, Login::Scram] {
        let (port, _) = postgres(login, None).await;
        let o = check("postgres", format!("postgres://ada:s3cret@127.0.0.1:{port}/shop"), None).await;
        assert_up(&o);
        assert_eq!(o.message, "Connected to PostgreSQL 17.2");
        assert_eq!((&o.details["server_version"], &o.details["tls"]), (&json!("17.2"), &json!(false)));
        if login != Login::Trust {
            let o = check("postgres", format!("postgres://ada:wrong@127.0.0.1:{port}/shop"), None).await;
            assert_down(&o, FailureKind::Protocol, "Login failed: password authentication failed");
        }
    }
    let (port, _) = postgres(Login::Impostor, None).await;
    let o = check("postgres", format!("postgres://ada:s3cret@127.0.0.1:{port}/shop"), None).await;
    assert_down(&o, FailureKind::Protocol, "could not prove that it knows the password");
}

#[tokio::test]
async fn postgres_queries() {
    let (port, queries) = postgres(Login::Trust, None).await;
    let ask = |q: &'static str| {
        check("postgres", format!("postgres://ada@127.0.0.1:{port}/shop?sslmode=disable"), Some(q))
    };
    let o = ask("SELECT 2").await;
    assert_up(&o);
    assert_eq!((o.message.as_str(), &o.details["rows"]), ("The query returned 2 rows", &json!(2)));
    assert_eq!(*queries.lock().unwrap(), ["BEGIN READ ONLY", "SELECT 2"]);
    let o = ask("SELECT bad").await;
    assert_down(&o, FailureKind::Assertion, "The query failed: column \"bad\" does not exist");
    assert_down(&ask("HUGE").await, FailureKind::Protocol, "byte message");
    assert_eq!(ask("MANY").await.message, "The query returned at least 10000 rows");
}

#[tokio::test]
async fn postgres_tls_modes() {
    let ca = Authority::new();
    let (port, _) = postgres(Login::Scram, Some(ca.acceptor("localhost", 60, &[]))).await;
    let url = |host: &str, mode: &str| {
        db("postgres", format!("postgres://ada:s3cret@{host}:{port}/shop{mode}"), None)
    };
    let ctx = context();
    let o = run(url("127.0.0.1", "")).await;
    assert_up(&o);
    assert_eq!(o.details["tls"], true);
    assert_up(&run(url("127.0.0.1", "?sslmode=require")).await);
    assert_down(&run(url("localhost", "?sslmode=verify-full")).await, FailureKind::Tls, "not trusted");
    assert_up(&ca.checker().run(&spec(url("localhost", "?sslmode=verify-full")), &ctx).await);
    let o = ca.checker().run(&spec(url("127.0.0.1", "?sslmode=verify-full")), &ctx).await;
    assert_down(&o, FailureKind::Tls, "not valid for 127.0.0.1");
    assert_up(&ca.checker().run(&spec(url("127.0.0.1", "?sslmode=verify-ca")), &ctx).await);
    let (plain, _) = postgres(Login::Trust, None).await;
    let o = check("postgres", format!("postgres://ada@127.0.0.1:{plain}/shop?sslmode=require"), None).await;
    assert_down(&o, FailureKind::Tls, "The server does not offer TLS");
}

// MySQL

fn my(seq: u8, body: &[u8]) -> Vec<u8> {
    let mut m = (body.len() as u32).to_le_bytes()[..3].to_vec();
    m.push(seq);
    m.extend(body);
    m
}

async fn my_read(s: &mut (impl tokio::io::AsyncRead + Unpin)) -> Option<(u8, Vec<u8>)> {
    let head = s.read_u32_le().await.ok()?;
    let mut body = vec![0; (head & 0xff_ffff) as usize];
    s.read_exact(&mut body).await.ok()?;
    Some(((head >> 24) as u8, body))
}

const SALT: &[u8; 20] = b"abcdefghijklmnopqrst";

/// `plugin` is what the account uses; the greeting always announces `caching_sha2_password`.
async fn mysql(plugin: &'static str, tls: Option<TlsAcceptor>) -> u16 {
    tcp(move |mut tcp| {
        let tls = tls.clone();
        async move {
            let capabilities: u32 = 0x000f_f7ff | if tls.is_some() { 1 << 11 } else { 0 };
            let c = capabilities.to_le_bytes();
            let greeting = [
                &b"\x0a8.4.0\0\x01\0\0\0"[..],
                &SALT[..8],
                &[0],
                &c[..2],
                &[45, 2, 0],
                &c[2..],
                &[21],
                &[0; 10],
                &SALT[8..],
                &[0],
                b"caching_sha2_password\0",
            ]
            .concat();
            tcp.write_all(&my(0, &greeting)).await.unwrap();
            let Some((mut seq, mut hello)) = my_read(&mut tcp).await else { return };
            let mut s: Box<dyn Stream> = if hello.len() == 32 {
                let Ok(s) = tls.unwrap().accept(tcp).await else { return };
                let mut s: Box<dyn Stream> = Box::new(s);
                (seq, hello) = my_read(&mut s).await.unwrap();
                s
            } else {
                Box::new(tcp)
            };
            assert_eq!(&hello[32..36], b"ada\0");
            let n = usize::from(hello[36]);
            assert_eq!(&hello[37 + n..42 + n], b"shop\0");
            let ok = if plugin == "caching_sha2_password" {
                s.write_all(&my(seq + 1, &[1, 4])).await.unwrap();
                let Some((q, password)) = my_read(&mut s).await else { return };
                seq = q;
                password == b"s3cret\0"
            } else {
                let switch = [&[0xfe], plugin.as_bytes(), &[0], SALT, &[0]].concat();
                s.write_all(&my(seq + 1, &switch)).await.unwrap();
                let Some((q, proof)) = my_read(&mut s).await else { return };
                seq = q;
                use sha1::Sha1;
                let once = Sha1::digest("s3cret");
                let mask = Sha1::new().chain_update(SALT).chain_update(Sha1::digest(once)).finalize();
                proof == once.iter().zip(mask).map(|(a, b)| a ^ b).collect::<Vec<_>>()
            };
            if !ok {
                let _ = s.write_all(&my(seq + 1, b"\xff\x15\x04#28000Access denied for user 'ada'")).await;
                return;
            }
            s.write_all(&my(seq + 1, &[0, 0, 0, 2, 0, 0, 0])).await.unwrap();
            while let Some((_, q)) = my_read(&mut s).await {
                let eof = b"\xfe\0\0\x02\0";
                let reply = match &q[1..] {
                    b"SELECT 1" => {
                        [my(1, &[1]), my(2, b"\x03def"), my(3, eof), my(4, b"\x011"), my(5, eof)].concat()
                    }
                    b"SELECT bad" => my(1, b"\xff\x1e\x04#42S22Unknown column 'bad'"),
                    b"STEAL" => my(1, b"\xfb/etc/passwd"),
                    _ => my(1, &[0, 0, 0, 2, 0, 0, 0]),
                };
                let _ = s.write_all(&reply).await;
            }
        }
    })
    .await
    .port()
}

#[tokio::test]
async fn mysql_logins_and_queries() {
    let port = mysql("mysql_native_password", None).await;
    let url = format!("mysql://ada:s3cret@127.0.0.1:{port}/shop");
    let o = check("mysql", url.clone(), None).await;
    assert_up(&o);
    assert_eq!(o.message, "Connected to MySQL 8.4.0");
    let o = check("mysql", url.clone(), Some("SELECT 1")).await;
    assert_up(&o);
    assert_eq!(o.message, "The query returned 1 row");
    let o = check("mysql", url.clone(), Some("SELECT bad")).await;
    assert_down(&o, FailureKind::Assertion, "The query failed: Unknown column 'bad'");
    let o = check("mysql", url, Some("STEAL")).await;
    assert_down(&o, FailureKind::Assertion, "LOAD DATA LOCAL is not supported");
    let o = check("mysql", format!("mysql://ada:wrong@127.0.0.1:{port}/shop"), None).await;
    assert_down(&o, FailureKind::Protocol, "Login failed: Access denied for user 'ada'");
    let odd = mysql("client_ed25519", None).await;
    let o = check("mysql", format!("mysql://ada:s3cret@127.0.0.1:{odd}/shop"), None).await;
    assert_down(&o, FailureKind::Protocol, "unsupported login method client_ed25519");
}

#[tokio::test]
async fn mysql_sends_the_password_only_over_tls() {
    let ca = Authority::new();
    let port = mysql("caching_sha2_password", Some(ca.acceptor("localhost", 60, &[]))).await;
    let url = |mode: &str| format!("mysql://ada:s3cret@localhost:{port}/shop{mode}");
    let o = check("mysql", url(""), Some("SELECT 1")).await;
    assert_up(&o);
    assert_eq!(o.details["tls"], true);
    let o = check("mysql", url("?ssl-mode=DISABLED"), None).await;
    assert_down(&o, FailureKind::Protocol, "needs an encrypted connection");
    assert_down(
        &check("mysql", url("?ssl-mode=VERIFY_IDENTITY"), None).await,
        FailureKind::Tls,
        "not trusted",
    );
    let verified = spec(db("mysql", url("?ssl-mode=VERIFY_IDENTITY"), None));
    assert_up(&ca.checker().run(&verified, &context()).await);
}

// Redis

async fn redis_session(mut s: impl Stream) {
    let mut data = Vec::new();
    let mut authorised = false;
    while s.read_buf(&mut data).await.unwrap_or(0) > 0 {
        // Requests are small, so each arrives whole.
        let text = String::from_utf8_lossy(&data).into_owned();
        data.clear();
        let args: Vec<&str> = text.split("\r\n").skip(2).step_by(2).collect();
        let reply = match args[..] {
            ["AUTH", "s3cret"] | ["AUTH", "ada", "s3cret"] => {
                authorised = true;
                "+OK\r\n"
            }
            ["AUTH", ..] => "-WRONGPASS invalid username-password pair\r\n",
            _ if !authorised => "-NOAUTH Authentication required.\r\n",
            ["PING"] => "+PONG\r\n",
            ["SELECT", "3"] => "+OK\r\n",
            ["LRANGE", "a b", ..] => "*2\r\n*1\r\n$1\r\nx\r\n$-1\r\n",
            ["NEST"] => "*1000000000\r\n",
            ["HUGE"] => "$2000000000\r\n",
            ["JUNK"] => "hello\r\n",
            _ => "-ERR unknown command\r\n",
        };
        if s.write_all(reply.as_bytes()).await.is_err() {
            break;
        }
        if args == ["NEST"] {
            while s.write_all(b"*1000000000\r\n").await.is_ok() {}
        }
    }
}

#[tokio::test]
async fn redis() {
    let port = tcp(redis_session).await.port();
    let url = |rest: &str| format!("redis://{rest}");
    let own = url(&format!(":s3cret@127.0.0.1:{port}/3"));
    assert_up(&check("redis", own.clone(), None).await);
    assert_up(&check("redis", url(&format!("ada:s3cret@127.0.0.1:{port}")), None).await);
    let o = check("redis", url(&format!(":nope@127.0.0.1:{port}")), None).await;
    assert_down(&o, FailureKind::Protocol, "Login failed: WRONGPASS");
    let o = check("redis", url(&format!("127.0.0.1:{port}")), None).await;
    assert_down(&o, FailureKind::Protocol, "the server requires a password");
    assert_up(&check("redis", own.clone(), Some("LRANGE \"a b\" 0 -1")).await);
    let o = check("redis", own.clone(), Some("FLUSHALLL")).await;
    assert_down(&o, FailureKind::Assertion, "The query failed: ERR unknown command");
    assert_down(&check("redis", own.clone(), Some("NEST")).await, FailureKind::Assertion, "too large");
    assert_down(&check("redis", own.clone(), Some("HUGE")).await, FailureKind::Assertion, "too large");
    assert_down(
        &check("redis", own, Some("JUNK")).await,
        FailureKind::Protocol,
        "does not speak the Redis protocol",
    );
}

#[tokio::test]
async fn redis_over_tls() {
    let ca = Authority::new();
    let acceptor = ca.acceptor("localhost", 60, &[]);
    let port = tcp(move |s| {
        let acceptor = acceptor.clone();
        async move {
            if let Ok(s) = acceptor.accept(s).await {
                redis_session(s).await;
            }
        }
    })
    .await
    .port();
    let url = format!("rediss://:s3cret@localhost:{port}");
    assert_down(&check("redis", url.clone(), None).await, FailureKind::Tls, "not trusted");
    let o = check("redis", format!("{url}#insecure"), None).await;
    assert_up(&o);
    assert_eq!(o.details["tls"], true);
    assert_up(&ca.checker().run(&spec(db("redis", url, None)), &context()).await);
}

// MongoDB

async fn mongodb(document: &'static [u8]) -> u16 {
    tcp(move |mut s| async move {
        let mut buf = [0; 512];
        let n = s.read(&mut buf).await.unwrap_or(0);
        if n == 0 {
            return;
        }
        assert_eq!(buf[12..16], 2013u32.to_le_bytes());
        let mut m = (16 + 5 + document.len() as u32).to_le_bytes().to_vec();
        m.extend([9, 0, 0, 0, 1, 0, 0, 0]);
        m.extend(2013u32.to_le_bytes());
        m.extend([0; 5]);
        m.extend(document);
        let _ = s.write_all(&m).await;
    })
    .await
    .port()
}

#[tokio::test]
async fn mongodb_hello() {
    let primary = mongodb(b"\0\0\0\0\x08isWritablePrimary\0\x01\x02setName\0\x04\0\0\0rs0\0\x04hosts\0\x05\0\0\0\0\x10maxWireVersion\0\x15\0\0\0\x01ok\0\0\0\0\0\0\0\xf0\x3f\0").await;
    let o = check("mongodb", format!("mongodb://ada:s3cret@127.0.0.1:{primary}/admin"), None).await;
    assert_up(&o);
    assert_eq!(o.message, "Connected to MongoDB (primary)");
    assert_eq!((&o.details["replica_set"], &o.details["wire_version"]), (&json!("rs0"), &json!(21)));
    let closed = closed_port().await;
    let o = check("mongodb", format!("mongodb://127.0.0.1:{closed},127.0.0.1:{primary}/"), None).await;
    assert_up(&o);
    let broken = mongodb(b"\0\0\0\0\x02errmsg\0\x05\0\0\0nope\0\x01ok\0\0\0\0\0\0\0\0\0\0").await;
    let o = check("mongodb", format!("mongodb://127.0.0.1:{broken}"), None).await;
    assert_down(&o, FailureKind::Protocol, "MongoDB answered with an error: nope");
}

#[tokio::test]
async fn servers_that_speak_something_else() {
    let banner = tcp(|mut s| async move {
        let _ = s.write_all(b"HTTP/1.1 400 Bad Request\r\nServer: something-long-enough\r\n\r\n").await;
        let _ = s.read(&mut [0; 512]).await;
    })
    .await
    .port();
    let closed = closed_port().await;
    for engine in ["postgres", "mysql", "redis", "mongodb"] {
        let o = check(engine, format!("{engine}://ada:s3cret@127.0.0.1:{banner}/shop"), None).await;
        assert_down(&o, FailureKind::Protocol, "");
        let o = check(engine, format!("{engine}://ada:s3cret@127.0.0.1:{closed}/shop"), None).await;
        assert_down(&o, FailureKind::Connect, "connection refused");
        let o = check(engine, "http://ada:s3cret@x/".into(), None).await;
        assert_down(&o, FailureKind::Protocol, "The connection URL must start with");
    }
    let silent = tcp(|s| async move {
        tokio::time::sleep(std::time::Duration::from_secs(30)).await;
        drop(s);
    })
    .await
    .port();
    for engine in ["postgres", "mysql", "redis", "mongodb"] {
        let o = run_briefly(db(engine, format!("{engine}://127.0.0.1:{silent}/"), None)).await;
        assert_eq!(o.failure, Some(FailureKind::Timeout), "{engine} {o:?}");
    }
    let _ = Checker::default();
}
