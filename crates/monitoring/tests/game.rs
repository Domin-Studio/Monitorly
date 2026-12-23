mod common;

use common::*;
use monitorly_core::check::FailureKind;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

fn game(protocol: &str, port: u16) -> Value {
    json!({"type": "game", "protocol": protocol, "host": "127.0.0.1", "port": port})
}

#[tokio::test]
async fn source_servers_with_a_challenge() {
    let addr = udp(|q| {
        let query = b"\xff\xff\xff\xffTSource Engine Query\0";
        assert!(q.starts_with(query));
        match &q[query.len()..] {
            b"\x01\x02\x03\x04" => {
                let mut r =
                    b"\xff\xff\xff\xffI\x11My server\0de_dust2\0csgo\0Counter-Strike\0\xda\x02".to_vec();
                r.extend([12, 32, 2, b'd', b'l', 0, 1]);
                r.extend(b"1.40\0\x80\x87\x69");
                vec![b"noise".to_vec(), r]
            }
            _ => vec![b"\xff\xff\xff\xffA\x01\x02\x03\x04".to_vec()],
        }
    })
    .await;
    let o = run(game("source", addr.port())).await;
    assert_up(&o);
    assert_eq!(o.message, "10 of 32 players online", "bots do not count");
    assert_eq!((&o.details["map"], &o.details["version"]), (&json!("de_dust2"), &json!("1.40")));
    let mut busy = game("source", addr.port());
    busy["min_players"] = json!(11);
    let o = run(busy).await;
    assert_down(&o, FailureKind::Threshold, "10 of 32 players online, expected at least 11");
    assert_eq!(o.details["players"], 10);

    let nagging = udp(|_| vec![b"\xff\xff\xff\xffA\x01\x02\x03\x04".to_vec()]).await;
    assert_down(&run(game("source", nagging.port())).await, FailureKind::Protocol, "challenge");
    let cut = udp(|_| vec![b"\xff\xff\xff\xffI\x11name".to_vec()]).await;
    assert_down(&run(game("source", cut.port())).await, FailureKind::Protocol, "truncated");
    let silent = udp(|_| vec![]).await;
    assert_down(&run_briefly(game("source", silent.port())).await, FailureKind::Timeout, "");
}

/// Prefixes data with its length as a two-byte varint.
fn framed(data: &[u8]) -> Vec<u8> {
    let n = data.len();
    [&[(n & 0x7f) as u8 | 0x80, (n >> 7) as u8], data].concat()
}

#[tokio::test]
async fn minecraft_java() {
    let serve = async |packet: Vec<u8>| {
        tcp(move |mut s| {
            let packet = packet.clone();
            async move {
                let mut buf = [0; 256];
                let mut n = 0;
                while !buf[..n].ends_with(&[1, 1, 0]) {
                    match s.read(&mut buf[n..]).await {
                        Ok(got @ 1..) => n += got,
                        _ => return,
                    }
                }
                assert!(buf[..n].windows(9).any(|w| w == b"127.0.0.1"));
                let _ = s.write_all(&packet).await;
            }
        })
        .await
        .port()
    };
    let status = json!({
        "version": {"name": "Paper 1.21.4", "protocol": 769}, "players": {"max": 100, "online": 7},
        "description": {"text": "§6Welcome", "extra": [" home"]},
    });
    let packet = framed(&[&[0], &framed(status.to_string().as_bytes())[..]].concat());
    let o = run(game("minecraft_java", serve(packet).await)).await;
    assert_up(&o);
    assert_eq!(o.message, "7 of 100 players online");
    assert_eq!(
        (&o.details["server_name"], &o.details["version"]),
        (&json!("Welcome home"), &json!("Paper 1.21.4"))
    );
    for bad in [
        framed(b"\0\x05{}"),
        framed(b"\0\x02[["),
        framed(b"\x07"),
        b"HTTP/1.1 400\r\n\r\n".to_vec(),
        vec![0xff; 9],
    ] {
        let o = run(game("minecraft_java", serve(bad).await)).await;
        assert!(o.failure.is_some(), "{o:?}");
        assert_ne!(o.failure, Some(FailureKind::Internal));
    }
    let huge = serve(vec![0xff, 0xff, 0xff, 0xff, 0x07]).await;
    assert_down(&run(game("minecraft_java", huge)).await, FailureKind::Protocol, "the limit is");
}

#[tokio::test]
async fn minecraft_bedrock() {
    let addr = udp(|q| {
        assert_eq!((q[0], q.len()), (1, 33));
        let status = b"MCPE;\xc2\xa7aLobby;766;1.21.50;5;20;123;World;Survival;1;19132;19133;";
        let mut r = vec![0x1c];
        r.extend(&q[1..9]);
        r.extend([0; 8]);
        r.extend(&q[9..25]);
        r.extend((status.len() as u16).to_be_bytes());
        r.extend(status);
        let mut foreign = r.clone();
        foreign[1] ^= 1;
        vec![foreign, r]
    })
    .await;
    let o = run(game("minecraft_bedrock", addr.port())).await;
    assert_up(&o);
    assert_eq!(o.message, "5 of 20 players online");
    assert_eq!((&o.details["server_name"], &o.details["map"]), (&json!("Lobby"), &json!("World")));
}

#[tokio::test]
async fn fivem() {
    let serve = async |dynamic: bool| {
        http(move |r| match r.split(' ').nth(1).unwrap() {
            "/info.json" => response("200 OK", "", r#"{"server":"FXServer","vars":{"sv_maxClients":"48"}}"#),
            "/dynamic.json" if dynamic => response(
                "200 OK",
                "",
                r#"{"clients":3,"hostname":"City","mapname":"LS","sv_maxclients":"64"}"#,
            ),
            "/players.json" => response("200 OK", "", r#"[{"id":1},{"id":2}]"#),
            _ => response("404 Not Found", "", ""),
        })
        .await
        .port()
    };
    let o = run(game("fivem", serve(true).await)).await;
    assert_up(&o);
    assert_eq!((o.message.as_str(), &o.details["map"]), ("3 of 64 players online", &json!("LS")));
    assert_eq!(run(game("fivem", serve(false).await)).await.message, "2 of 48 players online");
    let other = http(|_| response("404 Not Found", "", "")).await;
    let o = run(game("fivem", other.port())).await;
    assert_down(&o, FailureKind::Status, "info.json answered with status 404");
}
