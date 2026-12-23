//! TCP, UDP and WebSocket checks.

use std::{
    borrow::Cow,
    time::{Duration, Instant},
};

use futures_util::{SinkExt, StreamExt};
use monitorly_core::check::{CheckOutcome, FailureKind, TcpCheck, UdpCheck, WebsocketCheck};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::UdpSocket,
};
use tokio_tungstenite::tungstenite::{
    self, Message, client::IntoClientRequest, error::ProtocolError, http, protocol::WebSocketConfig,
};
use url::Url;

use crate::{
    Run,
    net::{self, BoxIo, Fail, Result, Verify, clip, connect, io_fail, ms, secure},
};

const MAX_REPLY: usize = 64 * 1024;

/// Interprets `\r`, `\n`, `\t`, `\0`, `\\` and `\xNN`, because a form field cannot hold them literally.
/// Anything else is left as typed.
fn unescape(s: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len());
    let mut rest = s.as_bytes();
    while let [first, tail @ ..] = rest {
        let (byte, used) = match rest {
            [b'\\', b'r', ..] => (b'\r', 2),
            [b'\\', b'n', ..] => (b'\n', 2),
            [b'\\', b't', ..] => (b'\t', 2),
            [b'\\', b'0', ..] => (0, 2),
            [b'\\', b'\\', ..] => (b'\\', 2),
            [b'\\', b'x', hi, lo, ..] => match hex::decode([*hi, *lo]) {
                Ok(v) => (v[0], 4),
                Err(_) => (b'\\', 1),
            },
            _ => (*first, 1),
        };
        out.push(byte);
        rest = &tail[used - 1..];
    }
    out
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    needle.is_empty() || haystack.windows(needle.len()).any(|w| w == needle)
}

fn unexpected(expected: &str, reply: &[u8]) -> Fail {
    let got = match String::from_utf8_lossy(reply) {
        r if r.trim().is_empty() => Cow::Borrowed("nothing"),
        r => Cow::Owned(format!("`{}`", clip(&r, 80))),
    };
    Fail::new(
        FailureKind::Assertion,
        format!("Expected a reply containing `{}`, got {got}", clip(expected, 80)),
    )
}

pub(crate) async fn tcp(run: &Run<'_>, c: &TcpCheck) -> Result<CheckOutcome> {
    let mut conn = connect(run, &c.host, c.port).await?;
    let mut details = conn.timings();
    let mut latency = conn.dns + conn.connect;
    let started = Instant::now();
    if let Some(send) = c.send.as_deref().filter(|s| !s.is_empty()) {
        run.stage("sending data");
        conn.stream.write_all(&unescape(send)).await.map_err(|e| io_fail(&e, "Sending data failed"))?;
    }
    if let Some(expect) = c.expect.as_deref().filter(|s| !s.is_empty()) {
        run.stage("waiting for the expected reply");
        let needle = unescape(expect);
        let mut reply = Vec::new();
        while !contains(&reply, &needle) {
            let room = MAX_REPLY - reply.len();
            let n = if room == 0 {
                0
            } else {
                (&mut conn.stream)
                    .take(room as u64)
                    .read_buf(&mut reply)
                    .await
                    .map_err(|e| io_fail(&e, "Reading the reply failed"))?
            };
            if n == 0 {
                return Err(unexpected(expect, &reply).with_all(details));
            }
        }
        latency += started.elapsed();
        details.insert("reply_ms".into(), ms(started.elapsed()).into());
    }
    let mut up = CheckOutcome::up(ms(latency), format!("Port {} is open", c.port));
    up.details = details;
    Ok(up)
}

/// Opens a UDP socket that only exchanges datagrams with the first permitted address of `host`.
pub(crate) async fn udp_connect(run: &Run<'_>, host: &str, port: u16) -> Result<UdpSocket> {
    run.stage("resolving the host name");
    let addrs = run.policy.resolve(host, port).await?;
    // UDP cannot tell whether an address family works, and IPv4 is the safer bet for game servers.
    let addr = addrs.iter().find(|a| a.is_ipv4()).or(addrs.first());
    let addr = *addr.ok_or_else(|| Fail::new(FailureKind::Dns, format!("{host} has no addresses")))?;
    let local = if addr.is_ipv4() { "0.0.0.0:0" } else { "[::]:0" };
    let doing = format!("Could not reach {}", net::host_port(host, port));
    let socket = UdpSocket::bind(local).await.map_err(|e| io_fail(&e, &doing))?;
    socket.connect(addr).await.map_err(|e| io_fail(&e, &doing))?;
    Ok(socket)
}

/// Sends `payload` and waits for a datagram that `accept`s. Datagrams get lost, so the payload is repeated
/// twice before giving up. Returns the reply and the time since the most recent transmission.
pub(crate) async fn udp_exchange(
    run: &Run<'_>,
    socket: &UdpSocket,
    payload: &[u8],
    accept: impl Fn(&[u8]) -> bool,
) -> Result<(Vec<u8>, Duration)> {
    run.stage("waiting for a reply");
    let closed = |e: &std::io::Error| {
        use std::io::ErrorKind::{ConnectionRefused, ConnectionReset};
        if matches!(e.kind(), ConnectionRefused | ConnectionReset) {
            Fail::new(FailureKind::Connect, "The port is closed")
        } else {
            io_fail(e, "Waiting for a reply failed")
        }
    };
    let pause = (run.remaining() / 3).min(Duration::from_secs(3));
    let mut buf = vec![0; MAX_REPLY];
    for attempt in 0.. {
        let sent = Instant::now();
        if attempt < 3 {
            socket.send(payload).await.map_err(|e| closed(&e))?;
        }
        let deadline = tokio::time::Instant::now() + pause;
        while let Ok(received) = tokio::time::timeout_at(deadline, socket.recv(&mut buf)).await {
            let n = received.map_err(|e| closed(&e))?;
            if accept(&buf[..n]) {
                return Ok((buf[..n].to_vec(), sent.elapsed()));
            }
        }
        if run.remaining().is_zero() {
            break;
        }
    }
    Err(Fail::new(FailureKind::Timeout, "No reply from the server"))
}

pub(crate) async fn udp(run: &Run<'_>, c: &UdpCheck) -> Result<CheckOutcome> {
    let decode = |s: &str| {
        if c.hex {
            hex::decode(s.split_whitespace().collect::<String>())
                .map_err(|_| Fail::protocol("The payload or expected reply is not valid hexadecimal"))
        } else {
            Ok(unescape(s))
        }
    };
    let payload = decode(&c.payload)?;
    let expect = c.expect.as_deref().filter(|s| !s.is_empty());
    let needle = decode(expect.unwrap_or_default())?;
    let socket = udp_connect(run, &c.host, c.port).await?;
    let (reply, latency) = udp_exchange(run, &socket, &payload, |_| true).await?;
    if let Some(expect) = expect
        && !contains(&reply, &needle)
    {
        let hexed = hex::encode(&reply[..reply.len().min(40)]);
        return Err(unexpected(expect, if c.hex { hexed.as_bytes() } else { &reply }));
    }
    Ok(CheckOutcome::up(ms(latency), "The server replied").with("response_bytes", reply.len()))
}

pub(crate) async fn websocket(run: &Run<'_>, c: &WebsocketCheck) -> Result<CheckOutcome> {
    let started = Instant::now();
    let url = Url::parse(c.url.trim()).map_err(|e| Fail::protocol(format!("The URL is not valid: {e}")))?;
    let host = url.host_str().ok_or_else(|| Fail::protocol("The URL has no host"))?;
    let tls = match url.scheme() {
        "ws" => false,
        "wss" => true,
        _ => return Err(Fail::protocol("The URL must start with ws:// or wss://")),
    };
    let mut request = url
        .as_str()
        .into_client_request()
        .map_err(|_| Fail::protocol("The URL is not valid for WebSocket"))?;
    for h in &c.headers {
        let invalid = || Fail::protocol(format!("Header `{}` is not valid", clip(&h.name, 60)));
        let name = http::HeaderName::from_bytes(h.name.trim().as_bytes()).map_err(|_| invalid())?;
        let value = http::HeaderValue::from_str(&h.value).map_err(|_| invalid())?;
        request.headers_mut().insert(name, value);
    }

    let conn = connect(run, host, url.port_or_known_default().unwrap_or(80)).await?;
    let mut details = conn.timings();
    let stream: BoxIo = if tls {
        let verify = if c.verify_tls { Verify::Full } else { Verify::None };
        let secured = secure(run, conn.stream, host, verify, &[b"http/1.1"]).await?;
        details.insert("tls_ms".into(), ms(secured.handshake).into());
        if let Some(cert) = secured.certificate {
            details.extend(cert.details());
        }
        Box::new(secured.stream)
    } else {
        Box::new(conn.stream)
    };
    run.stage("opening the WebSocket");
    let limits = WebSocketConfig::default().max_message_size(Some(1 << 20)).max_frame_size(Some(1 << 20));
    let (mut ws, response) = tokio_tungstenite::client_async_with_config(request, stream, Some(limits))
        .await
        .map_err(|e| websocket_fail(&e).with_all(details.clone()))?;
    details.insert("status_code".into(), response.status().as_u16().into());
    if let Some(send) = c.send.as_deref().filter(|s| !s.is_empty()) {
        run.stage("sending the message");
        ws.send(Message::text(send)).await.map_err(|e| websocket_fail(&e))?;
    }
    if let Some(expect) = c.expect.as_deref().filter(|s| !s.is_empty()) {
        run.stage("waiting for the expected message");
        let mut last = Vec::new();
        loop {
            match ws.next().await {
                Some(Ok(m @ (Message::Text(_) | Message::Binary(_)))) => {
                    last = m.into_data().to_vec();
                    if contains(&last, expect.as_bytes()) {
                        break;
                    }
                }
                None | Some(Ok(Message::Close(_))) => return Err(unexpected(expect, &last).with_all(details)),
                Some(Ok(_)) => {}
                Some(Err(e)) => return Err(websocket_fail(&e).with_all(details)),
            }
        }
    }
    let latency = started.elapsed();
    // Say goodbye politely, but do not let a silent peer turn a healthy result into a timeout.
    let _ = net::within(Duration::from_millis(200).min(run.remaining() / 2), ws.close(None)).await;
    let mut up = CheckOutcome::up(ms(latency), "The WebSocket connection works");
    up.details = details;
    Ok(up)
}

fn websocket_fail(e: &tungstenite::Error) -> Fail {
    use tungstenite::Error as E;
    match e {
        E::Http(r) => {
            let code = r.status().as_u16();
            Fail::new(
                FailureKind::Status,
                format!("The server answered with status {code} instead of a WebSocket"),
            )
            .with("status_code", code)
        }
        E::Io(e) => io_fail(e, "The WebSocket connection failed"),
        E::Capacity(_) => Fail::protocol("The server sent a message larger than 1 MiB"),
        E::ConnectionClosed
        | E::AlreadyClosed
        | E::Protocol(ProtocolError::ResetWithoutClosingHandshake | ProtocolError::HandshakeIncomplete) => {
            Fail::protocol("The server closed the connection")
        }
        e => Fail::protocol(format!("The server does not speak WebSocket: {}", clip(&e.to_string(), 120))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes() {
        assert_eq!(unescape(r"PING\r\n"), b"PING\r\n");
        assert_eq!(unescape(r"\x00\xfF\\n\q\x4"), b"\x00\xff\\n\\q\\x4");
        assert_eq!(unescape("tail\\"), b"tail\\");
        assert_eq!(unescape("é"), "é".as_bytes());
        // Two bytes after \x that are not hex digits, one of them multi-byte.
        assert_eq!(unescape("\\xé"), "\\xé".as_bytes());
    }

    #[test]
    fn byte_search() {
        assert!(contains(b"abc", b"bc") && contains(b"", b""));
        assert!(!contains(b"ab", b"abc"));
    }
}
