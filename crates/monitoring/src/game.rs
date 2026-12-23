//! Game server queries: player counts, map and version.

use std::{
    net::IpAddr,
    time::{Duration, Instant},
};

use monitorly_core::check::{CheckOutcome, CheckStatus, FailureKind, GameCheck, GameProtocol};
use serde_json::Value;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};

use crate::{
    Run, dns, http,
    net::{self, Fail, Reader, Result, clip, connect, host_port, io_fail, read_exact, within},
    socket::{udp_connect, udp_exchange},
};

#[derive(Debug, Default, PartialEq)]
struct Info {
    name: Option<String>,
    map: Option<String>,
    version: Option<String>,
    players: u64,
    max_players: Option<u64>,
}

pub(crate) async fn check(run: &Run<'_>, c: &GameCheck) -> Result<CheckOutcome> {
    let (info, latency) = match c.protocol {
        GameProtocol::Source => source(run, c).await?,
        GameProtocol::MinecraftJava => minecraft_java(run, c).await?,
        GameProtocol::MinecraftBedrock => minecraft_bedrock(run, c).await?,
        GameProtocol::Fivem => fivem(run, c).await?,
    };
    let mut details = std::collections::BTreeMap::from([("players".to_owned(), Value::from(info.players))]);
    if let Some(max) = info.max_players {
        details.insert("max_players".into(), max.into());
    }
    for (key, value) in [("server_name", &info.name), ("map", &info.map), ("version", &info.version)] {
        if let Some(v) = value.as_deref().map(|v| clip(v, 200)).filter(|v| !v.is_empty()) {
            details.insert(key.into(), v.into());
        }
    }
    let count = match info.max_players {
        Some(max) => format!("{} of {max} players online", info.players),
        None => format!("{} player{} online", info.players, if info.players == 1 { "" } else { "s" }),
    };
    Ok(match c.min_players.filter(|min| info.players < u64::from(*min)) {
        Some(min) => {
            let message = format!("{count}, expected at least {min}");
            net::outcome(CheckStatus::Down, Some(FailureKind::Threshold), Some(latency), message, details)
        }
        None => net::outcome(CheckStatus::Up, None, Some(latency), count, details),
    })
}

/// Valve A2S_INFO. Servers may first demand that the client repeats a challenge.
async fn source(run: &Run<'_>, c: &GameCheck) -> Result<(Info, Duration)> {
    const REQUEST: &[u8] = b"\xff\xff\xff\xffTSource Engine Query\0";
    let socket = udp_connect(run, &c.host, c.port).await?;
    let known = |p: &[u8]| {
        p.starts_with(b"\xff\xff\xff\xffI") || (p.len() >= 9 && p.starts_with(b"\xff\xff\xff\xffA"))
    };
    let mut request = REQUEST.to_vec();
    for _ in 0..3 {
        let (reply, latency) = udp_exchange(run, &socket, &request, known).await?;
        if reply[4] == b'I' {
            return Ok((parse_source(&reply[5..])?, latency));
        }
        request = [REQUEST, &reply[5..9]].concat();
    }
    Err(Fail::protocol("The server keeps asking for a challenge"))
}

fn parse_source(packet: &[u8]) -> Result<Info> {
    let mut r = Reader(packet);
    r.u8()?; // protocol
    let name = r.cstr()?;
    let map = r.cstr()?;
    r.cstr()?; // folder
    r.cstr()?; // game
    r.take(2)?; // application ID
    let players = r.u8()?;
    let max = r.u8()?;
    let bots = r.u8()?;
    r.take(4)?; // server type, platform, password, VAC
    let version = r.cstr().ok();
    Ok(Info {
        name: Some(name),
        map: Some(map),
        version,
        // Bots are included in the player count but nobody is playing.
        players: players.saturating_sub(bots).into(),
        max_players: Some(max.into()),
    })
}

fn varint(mut n: u32, out: &mut Vec<u8>) {
    loop {
        let byte = (n & 0x7f) as u8;
        n >>= 7;
        if n == 0 {
            return out.push(byte);
        }
        out.push(byte | 0x80);
    }
}

async fn read_varint<S: AsyncRead + Unpin>(s: &mut S) -> Result<u32> {
    let mut n = 0u32;
    for shift in (0..35).step_by(7) {
        let b = s.read_u8().await.map_err(|e| io_fail(&e, "Reading the reply failed"))?;
        n |= u32::from(b & 0x7f).checked_shl(shift).unwrap_or(0);
        if b & 0x80 == 0 {
            return Ok(n);
        }
    }
    Err(Fail::protocol("The server does not speak the Minecraft protocol"))
}

/// Server List Ping, as sent by the multiplayer screen.
async fn minecraft_java(run: &Run<'_>, c: &GameCheck) -> Result<(Info, Duration)> {
    let (mut host, mut port) = (c.host.clone(), c.port);
    // Players who type only a host name are sent wherever its SRV record points.
    if port == 25565 && host.parse::<IpAddr>().is_err() {
        run.stage("resolving the host name");
        let limit = Duration::from_secs(2).min(run.remaining() / 3);
        if let Some(Some(target)) = within(limit, dns::srv(run, &format!("_minecraft._tcp.{host}"))).await {
            (host, port) = target;
        }
    }
    let mut stream = connect(run, &host, port).await?.stream;
    run.stage("waiting for the server status");
    let mut hello = vec![0];
    varint(u32::MAX, &mut hello); // protocol version -1: only asking
    // Proxies route by the name the player entered.
    let name = &c.host.as_bytes()[..c.host.len().min(255)];
    varint(name.len() as u32, &mut hello);
    hello.extend(name);
    hello.extend(port.to_be_bytes());
    hello.push(1); // next state: status
    let mut request = Vec::new();
    varint(hello.len() as u32, &mut request);
    request.extend(hello);
    request.extend([1, 0]); // empty status request
    let sent = Instant::now();
    stream.write_all(&request).await.map_err(|e| io_fail(&e, "Sending the request failed"))?;
    let len = read_varint(&mut stream).await? as usize;
    let packet = read_exact(&mut stream, len, 1 << 20).await?;
    let latency = sent.elapsed();
    let bad = || Fail::protocol("The server does not speak the Minecraft protocol");
    let mut body = &packet[..];
    if read_varint(&mut body).await? != 0 {
        return Err(bad());
    }
    let n = read_varint(&mut body).await? as usize;
    let json = body.get(..n).ok_or_else(bad)?;
    Ok((parse_java(&serde_json::from_slice(json).map_err(|_| bad())?), latency))
}

fn parse_java(v: &Value) -> Info {
    Info {
        name: Some(plain(&v["description"])),
        map: None,
        version: v["version"]["name"].as_str().map(strip_codes),
        players: v["players"]["online"].as_u64().unwrap_or(0),
        max_players: v["players"]["max"].as_u64(),
    }
}

/// Flattens a chat component. Its JSON was parsed with serde's depth limit, so recursion is bounded.
fn plain(v: &Value) -> String {
    match v {
        Value::String(s) => strip_codes(s),
        Value::Array(parts) => parts.iter().map(plain).collect(),
        Value::Object(o) => {
            let own = o.get("text").map(plain).unwrap_or_default();
            own + &o.get("extra").map(plain).unwrap_or_default()
        }
        _ => String::new(),
    }
}

/// Removes `§x` formatting codes.
fn strip_codes(s: &str) -> String {
    let mut chars = s.chars();
    let mut out = String::new();
    while let Some(c) = chars.next() {
        if c == '§' {
            chars.next();
        } else {
            out.push(c);
        }
    }
    out
}

/// RakNet unconnected ping.
async fn minecraft_bedrock(run: &Run<'_>, c: &GameCheck) -> Result<(Info, Duration)> {
    const MAGIC: [u8; 16] = [0, 255, 255, 0, 254, 254, 254, 254, 253, 253, 253, 253, 18, 52, 86, 120];
    let socket = udp_connect(run, &c.host, c.port).await?;
    let token: [u8; 16] = monitorly_security::random_bytes();
    let request = [&[1], &token[..8], &MAGIC, &token[8..]].concat();
    let ours = |p: &[u8]| p.len() >= 35 && p[0] == 0x1c && p[1..9] == token[..8];
    let (reply, latency) = udp_exchange(run, &socket, &request, ours).await?;
    let mut r = Reader(&reply[33..]);
    let n = usize::from(u16::from_be_bytes(r.array()?));
    let status = String::from_utf8_lossy(r.take(n)?).into_owned();
    Ok((parse_bedrock(&status)?, latency))
}

fn parse_bedrock(status: &str) -> Result<Info> {
    // Edition;MOTD;protocol;version;players;max;server ID;world name;...
    let f: Vec<&str> = status.split(';').collect();
    let players = f.get(4).and_then(|p| p.parse().ok());
    Ok(Info {
        name: f.get(1).map(|s| strip_codes(s)),
        map: f.get(7).map(|s| strip_codes(s)),
        version: f.get(3).map(|s| (*s).to_owned()),
        players: players.ok_or_else(|| Fail::protocol("The server sent an incomplete status"))?,
        max_players: f.get(5).and_then(|p| p.parse().ok()),
    })
}

async fn fivem(run: &Run<'_>, c: &GameCheck) -> Result<(Info, Duration)> {
    let base = format!("http://{}", host_port(&c.host, c.port));
    let load = async |file: &str| {
        let r = http::get(run, &format!("{base}/{file}"), "application/json").await?;
        if !r.status.is_success() {
            let message = format!("{file} answered with status {}", r.status.as_u16());
            return Err(Fail::new(FailureKind::Status, message));
        }
        let json = r.json().map_err(|_| Fail::protocol(format!("{file} is not a FiveM answer")))?.clone();
        Ok((json, r.total))
    };
    let (info, latency) = load("info.json").await?;
    // `dynamic.json` has the map and is small; `players.json` lists every player with identifiers.
    let (dynamic, players) = match load("dynamic.json").await {
        Ok((d, _)) if d["clients"].is_u64() => {
            let n = d["clients"].as_u64();
            (d, n)
        }
        _ => {
            let (list, _) = load("players.json").await?;
            (Value::Null, list.as_array().map(|p| p.len() as u64))
        }
    };
    let players = players.ok_or_else(|| Fail::protocol("players.json is not a FiveM answer"))?;
    Ok((parse_fivem(&info, &dynamic, players), latency))
}

fn parse_fivem(info: &Value, dynamic: &Value, players: u64) -> Info {
    // Server variables are strings in some builds and numbers in others.
    let number = |v: &Value| v.as_u64().or_else(|| v.as_str()?.trim().parse().ok());
    let text = |v: &Value| v.as_str().map(str::to_owned);
    let vars = &info["vars"];
    Info {
        name: text(&dynamic["hostname"]).or_else(|| text(&vars["sv_projectName"])),
        map: text(&dynamic["mapname"]),
        version: text(&info["server"]),
        players,
        max_players: number(&dynamic["sv_maxclients"]).or_else(|| number(&vars["sv_maxClients"])),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn varints() {
        for (n, bytes) in
            [(0, &[0][..]), (127, &[127]), (128, &[128, 1]), (u32::MAX, &[255, 255, 255, 255, 15])]
        {
            let mut out = Vec::new();
            varint(n, &mut out);
            assert_eq!(out, bytes);
        }
    }

    #[tokio::test]
    async fn endless_varints_are_refused() {
        assert!(read_varint(&mut &[0xff; 10][..]).await.is_err());
        assert_eq!(read_varint(&mut &[0xff, 0xff, 0xff, 0xff, 0x0f][..]).await.unwrap(), u32::MAX);
    }

    #[test]
    fn java_descriptions() {
        let v = json!({"description": {"text": "§aHello ", "extra": [{"text": "world"}, "!"]}, "players": {"online": 3, "max": 20}, "version": {"name": "1.21"}});
        let i = parse_java(&v);
        assert_eq!((i.name.as_deref(), i.players, i.max_players), (Some("Hello world!"), 3, Some(20)));
        assert_eq!(parse_java(&json!([])).players, 0);
    }

    #[test]
    fn fivem_fallbacks() {
        let info =
            json!({"server": "FXServer 7290", "vars": {"sv_maxClients": "64", "sv_projectName": "City"}});
        let i = parse_fivem(&info, &Value::Null, 5);
        assert_eq!(
            (i.max_players, i.name.as_deref(), i.version.as_deref()),
            (Some(64), Some("City"), Some("FXServer 7290"))
        );
    }

    #[test]
    fn truncated_replies() {
        assert!(parse_source(b"\x11name\0map").is_err());
        assert!(parse_bedrock("MCPE;x").is_err());
    }
}
