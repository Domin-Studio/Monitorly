# Examples

Small programs that talk to a Monitorly server. The guides are [docs/api.md](../docs/api.md) and
[docs/heartbeats.md](../docs/heartbeats.md).

## api

Each program creates a monitor for `https://example.com`, waits for the first result, prints its uptime, opens and resolves an
incident, and deletes both again. Rules and automations that react to incidents will react to this one as well.

Create an API token with the scopes `monitors:read`, `monitors:write` and `incidents:write`, and set:

```sh
export MONITORLY_URL=https://monitor.example.com
export MONITORLY_TOKEN=mly_...
```

| Language | Start |
|---|---|
| JavaScript, Node.js 18 or newer | `node api/javascript/example.mjs` |
| PHP 8.0 or newer with curl | `php api/php/example.php` |
| PowerShell 5.1 or newer | `powershell -File api/powershell/example.ps1` |
| Python 3.9 or newer | `python api/python/example.py` |
| Rust | `cargo run --manifest-path api/rust/Cargo.toml` |

## heartbeat

Create a heartbeat monitor and set:

```sh
export MONITORLY_URL=https://monitor.example.com
export MONITORLY_MONITOR=mon_...
export MONITORLY_HEARTBEAT_TOKEN=mhb_...
export MONITORLY_HEARTBEAT_SECRET=mhs_...   # only for signed reports
```

| Environment | Start |
|---|---|
| Bash or another POSIX shell | `sh heartbeat/bash/heartbeat.sh COMMAND` |
| Docker | `docker compose -f heartbeat/docker/compose.yaml up --build` |
| Node.js | `node heartbeat/node/heartbeat.mjs` |
| PHP | `php heartbeat/php/heartbeat.php` |
| PowerShell | `powershell -File heartbeat/powershell/heartbeat.ps1 -Program COMMAND` |
| Python | `python heartbeat/python/heartbeat.py` |
| Rust | `cargo run --manifest-path heartbeat/rust/Cargo.toml` |
| Windows Task Scheduler | see `heartbeat/powershell/register-task.ps1` |
