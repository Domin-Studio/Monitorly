//! Redis and compatible servers: AUTH, SELECT, PING and an optional command.

use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

use super::{MAX_MESSAGE, Report, Target, Wire, farewell, login_failed, query_failed};
use crate::{
    Run,
    net::{BoxIo, Fail, Result, Verify, clip, connect, io_fail, read_exact, secure},
};

fn not_redis() -> Fail {
    Fail::protocol("The server does not speak the Redis protocol")
}

async fn line(wire: &mut Wire) -> Result<String> {
    let mut buf = Vec::new();
    let limit = 64 * 1024;
    let n = (&mut *wire)
        .take(limit)
        .read_until(b'\n', &mut buf)
        .await
        .map_err(|e| io_fail(&e, "Reading from Redis failed"))?;
    if n == 0 {
        return Err(Fail::protocol("The server closed the connection"));
    }
    let text = buf.strip_suffix(b"\r\n").ok_or_else(not_redis)?;
    Ok(String::from_utf8_lossy(text).into_owned())
}

/// Sends a command and consumes the whole reply. The inner result is Redis's own verdict: the status line
/// or the error text.
async fn call(wire: &mut Wire, args: &[&[u8]]) -> Result<Result<String, String>> {
    let mut m = format!("*{}\r\n", args.len()).into_bytes();
    for a in args {
        m.extend(format!("${}\r\n", a.len()).bytes());
        m.extend(*a);
        m.extend(b"\r\n");
    }
    wire.write_all(&m).await.map_err(|e| io_fail(&e, "Sending to Redis failed"))?;
    wire.flush().await.map_err(|e| io_fail(&e, "Sending to Redis failed"))?;

    let mut first = None;
    // Values still to read. Nested arrays only add to the count, so their depth does not matter.
    let mut pending = 1usize;
    let mut budget = 4 * MAX_MESSAGE;
    while pending > 0 {
        pending -= 1;
        let head = line(wire).await?;
        budget = budget.checked_sub(head.len() + 2).ok_or_else(|| query_failed("the reply is too large"))?;
        let (kind, rest) = head.split_at_checked(1).ok_or_else(not_redis)?;
        let size = || rest.parse::<i64>().map_err(|_| not_redis());
        match kind {
            "+" | ":" | "-" => {}
            // -1 stands for a missing value.
            "$" => {
                if let Ok(n) = usize::try_from(size()?) {
                    budget = budget.checked_sub(n).ok_or_else(|| query_failed("the reply is too large"))?;
                    read_exact(wire, n + 2, MAX_MESSAGE).await?;
                }
            }
            "*" => pending = pending.saturating_add(usize::try_from(size()?).unwrap_or(0)),
            _ => return Err(not_redis()),
        }
        first.get_or_insert(if kind == "-" { Err(rest.to_owned()) } else { Ok(rest.to_owned()) });
    }
    first.ok_or_else(not_redis)
}

/// Splits a command like a shell would, honouring quotes but nothing else.
fn split(command: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current: Option<String> = None;
    let mut quote = None;
    for c in command.chars() {
        match quote {
            Some(q) if c == q => quote = None,
            None if c == '"' || c == '\'' => {
                quote = Some(c);
                current.get_or_insert_default();
            }
            None if c.is_whitespace() => args.extend(current.take()),
            _ => current.get_or_insert_default().push(c),
        }
    }
    args.extend(current);
    args
}

pub(super) async fn check(run: &Run<'_>, url: &str, command: Option<&str>) -> Result<Report> {
    let t = Target::parse(url, &["redis", "rediss", "valkey", "valkeys"], 6379)?;
    let encrypted =
        url.trim_start().to_lowercase().split(':').next().is_some_and(|s| s.ends_with("s") && s != "redis");
    let tcp = connect(run, &t.host, t.port).await?.stream;
    let stream: BoxIo = if encrypted {
        let verify = if t.insecure { Verify::None } else { Verify::Full };
        Box::new(secure(run, tcp, &t.host, verify, &[]).await?.stream)
    } else {
        Box::new(tcp)
    };
    let mut wire = BufReader::new(stream);
    run.stage("waiting for Redis");
    if !t.password.is_empty() {
        let (user, password) = (t.user.as_bytes(), t.password.as_bytes());
        let args: &[&[u8]] = if user.is_empty() { &[b"AUTH", password] } else { &[b"AUTH", user, password] };
        call(&mut wire, args).await?.map_err(|e| login_failed(&e))?;
    }
    if !matches!(t.database.as_str(), "" | "0") {
        call(&mut wire, &[b"SELECT", t.database.as_bytes()]).await?.map_err(|e| login_failed(&e))?;
    }
    call(&mut wire, &[b"PING"]).await?.map_err(|e| {
        if e.starts_with("NOAUTH") {
            login_failed("the server requires a password")
        } else {
            Fail::protocol(format!("Redis answered with an error: {}", clip(&e, 160)))
        }
    })?;
    let mut message = "Redis answered PING".to_owned();
    if let Some(command) = command {
        run.stage("running the command");
        let args = split(command);
        let args: Vec<&[u8]> = args.iter().map(|a| a.as_bytes()).collect();
        call(&mut wire, &args).await?.map_err(|e| query_failed(&e))?;
        message = "The command succeeded".into();
    }
    farewell(&mut wire, b"").await;
    Ok(Report { message, details: super::Details::from([("tls".into(), encrypted.into())]) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_are_split_with_quotes() {
        assert_eq!(split("GET key"), ["GET", "key"]);
        assert_eq!(split(r#" SET a "b c" '' "#), ["SET", "a", "b c", ""]);
        assert!(split("  ").is_empty());
    }
}
