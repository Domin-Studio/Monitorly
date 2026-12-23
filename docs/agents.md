# Monitoring agent

The Monitorly server checks your services from where it runs. An agent is a small program that runs the same checks from
another machine. You need one when you want to:

- check something the server cannot reach, such as a database on a private network;
- see a service from another location;
- watch the machine itself: CPU, memory, disks, processes, Docker containers;
- run your own check script.

The agent connects to the server, never the other way round. You do not need to open a port or change a firewall, as long as
the machine can reach your Monitorly address over HTTPS.

## Install on Linux

1. In the dashboard, open **Agents** and add an agent. Copy its token, which starts with `mag_`. It is shown once.
2. On the machine to monitor, download the installer and look through it:

   ```sh
   curl -fsSLO https://raw.githubusercontent.com/Domin-Studio/Monitorly/main/deployment/agent/install-agent.sh
   less install-agent.sh
   ```

3. Run it with the address of your server. It asks for the token:

   ```sh
   sudo sh install-agent.sh --server https://monitorly.example.com
   ```

The last line should read `The agent is running and connected`. The dashboard shows the agent as online.

The installer needs systemd and an x86-64 or ARM64 processor. It creates:

| What | Where |
|---|---|
| Program | `/usr/local/bin/monitorly-agent` |
| Configuration, readable by root and the agent | `/etc/monitorly/agent.toml` |
| State | `/var/lib/monitorly-agent` |
| User without a login | `monitorly-agent` |
| Service | `monitorly-agent.service` |

Options:

| Option | Meaning |
|---|---|
| `--token-file FILE` | Read the token from a file. The variable `MONITORLY_AGENT_TOKEN` works too |
| `--version X.Y.Z` | Install a specific version |
| `--allow-process` | Allow process checks |
| `--docker` | Allow Docker checks. Read [Docker](#docker) first |
| `--auto-update` | Install new releases automatically, see [Updates](#updates) |
| `--insecure-transport` | Accept an `http://` server on a trusted network |
| `--uninstall` | Remove the agent. Add `--purge` to remove its configuration as well |

Run the installer again to upgrade. It keeps your configuration.

## Install on Windows

Open PowerShell **as administrator**, then:

```powershell
Invoke-WebRequest https://raw.githubusercontent.com/Domin-Studio/Monitorly/main/deployment/agent/install-agent.ps1 -OutFile install-agent.ps1
powershell -ExecutionPolicy Bypass -File .\install-agent.ps1 -Server https://monitorly.example.com
```

The agent runs as a scheduled task named `Monitorly Agent`, which starts with the computer and uses the restricted
`LOCAL SERVICE` account. Options are `-TokenFile`, `-Version`, `-AllowProcess`, `-AutoUpdate`, `-InsecureTransport`,
`-Uninstall` and `-Purge`.

| What | Where |
|---|---|
| Program | `C:\Program Files\Monitorly\monitorly-agent.exe` |
| Configuration | `C:\ProgramData\Monitorly\agent.toml` |
| State and log | `C:\ProgramData\Monitorly\state` |

Restart it after a change to the configuration:

```powershell
Stop-ScheduledTask 'Monitorly Agent'; Start-ScheduledTask 'Monitorly Agent'
```

## Run it by hand

On any other system, put the program where you like and let it write its configuration:

```sh
monitorly-agent --config ./agent.toml init --server https://monitorly.example.com
monitorly-agent --config ./agent.toml run
```

To build it from source, install Rust and run `cargo build --release -p monitorly-agent`.

In a container no file is needed. Set `MONITORLY_AGENT_SERVER` and `MONITORLY_AGENT_TOKEN`.

## Use the agent in a monitor

Open a monitor and choose the agent under **Locations**. You can choose several locations, and decide whether one, most or all
of them must see a problem before the monitor counts as down.

Docker, system, process and script checks exist only on agents.

## Configuration

The file is `/etc/monitorly/agent.toml`, or `C:\ProgramData\Monitorly\agent.toml` on Windows. After a change, check it and
restart the agent:

```sh
sudo monitorly-agent check-config
sudo systemctl restart monitorly-agent
```

A misspelt setting is an error, so that a typing mistake never weakens the policy unnoticed.

```toml
server = "https://monitorly.example.com"
token = "mag_..."

[policy]
allowed_kinds = ["http", "tcp", "ping", "system", "script"]
denied_networks = ["10.0.99.0/24"]

[scripts.backup-age]
command = ["/usr/local/bin/check-backup-age", "--max-hours", "26"]
timeout_secs = 30
```

### General settings

| Setting | Default | Meaning |
|---|---|---|
| `server` | required | Address of the server. Must be `https://`, except for a server on the same machine |
| `token` | required | Agent token |
| `token_file` | | Read the token from this file. Use instead of `token` |
| `insecure_transport` | `false` | Permit `http://` to another machine. The token and check credentials are then readable on the network |
| `ca_file` | | PEM file with an additional certificate authority for the connection to the server |
| `state_dir` | see above | Where the status file is kept |
| `log_file` | | Write the log to this file. It starts over at 5 MiB and one older file is kept |
| `auto_update` | `false` | Let the update timer install releases |
| `update_url` | GitHub | Release information in the format of the GitHub API, for an internal mirror. Signatures are still required |

### `[policy]`

| Setting | Default | Meaning |
|---|---|---|
| `allowed_kinds` | all available | The kinds of check the server may ask for |
| `allow_private` | `true` | Checks may reach private and loopback addresses |
| `allowed_networks` | `[]` | Networks that stay reachable when `allow_private` is `false` |
| `denied_networks` | `[]` | Networks that are never contacted. Wins over everything else |
| `max_concurrent` | `32` | Checks running at the same time. Further checks are refused with an error |
| `max_timeout_secs` | `120` | Upper limit for the timeout of a check |
| `system` | `true` | Send host metrics every 30 seconds and allow system checks |
| `process` | `false` | Allow process checks |
| `docker` | | Docker socket, for example `/var/run/docker.sock` |

The kinds are `http`, `tcp`, `udp`, `ping`, `dns`, `tls`, `domain`, `websocket`, `database`, `game`, `steps`, `docker`, `system`,
`process` and `script`. The last four also need the matching setting. `steps` is a sequence of HTTP requests.

### Scripts

A script check runs a program that **you** declare in this file. The server can only say its name. It never sees the command and
cannot add arguments.

```toml
[scripts.queue-length]
command = ["/usr/bin/python3", "/opt/checks/queue_length.py"]
timeout_secs = 20
env = { QUEUE = "orders" }
```

- The first element must be the full path of a program. There is no shell, so `|`, `>` and `$VAR` have no special meaning.
- Exit code 0 means up, 1 means degraded, and any other code means down. Nagios plugins fit this scheme.
- The beginning of the output is sent to the server as the result. Do not print secrets.
- The script runs as the agent's user. It must not be writable by other users; the agent warns when it is.
- `timeout_secs` can shorten the timeout of the monitor but not extend it.

### Docker

`--docker` during installation, or `docker = "/var/run/docker.sock"` plus membership of the `docker` group, allows container checks:

```sh
sudo usermod -aG docker monitorly-agent
sudo systemctl restart monitorly-agent
```

Access to the Docker socket is equivalent to root on the machine. The agent only reads the state of containers, but an attacker
who took over the agent process could do more. If that is a concern, put a read-only proxy in front of the socket and use its
address, such as `docker = "http://127.0.0.1:2375"`.

### Environment variables

These take precedence over the file.

| Variable | Meaning |
|---|---|
| `MONITORLY_AGENT_SERVER` | `server` |
| `MONITORLY_AGENT_TOKEN` | `token` |
| `MONITORLY_AGENT_TOKEN_FILE` | `token_file` |
| `MONITORLY_AGENT_STATE_DIR` | `state_dir` |
| `MONITORLY_AGENT_CONFIG` | Path of the configuration file |
| `MONITORLY_AGENT_LOG` | Log level: `error`, `warn`, `info` (default) or `debug` |

## Commands

| Command | Purpose |
|---|---|
| `run` | Connect and run checks until stopped |
| `check-config` | Validate the configuration and list what the server may do |
| `status` | Show the connection, the number of checks and unsent results. `--json` for scripts |
| `healthcheck` | Exit with 0 when connected, otherwise 1. Suitable for container health checks |
| `init` | Write a configuration file that only its owner can read |
| `update` | Install the newest signed release. `--check` only looks |

## Security

The design assumes that a Monitorly server could one day be compromised, and limits what that would mean for your machines.

**The agent decides what it runs.** Every task is compared with `agent.toml`, which only an administrator of that machine can
change. The protocol has no message for running a command, changing the configuration or installing an update.

**What the server can do** within the default policy: make the agent connect to addresses it can reach, including private ones,
with the protocols listed above, and read the metrics of the host. If that is too much, list the kinds you need in
`allowed_kinds` and exclude networks with `denied_networks`, or set `allow_private = false`.

**Cloud metadata addresses**, such as `169.254.169.254`, are always blocked, because they hand out credentials.

**The connection is encrypted** and the server's certificate is verified. The agent refuses `http://` to another machine unless you
set `insecure_transport`.

**The token** identifies one agent and gives no access to the API. If it leaks, open the agent in the dashboard and
create a new token. The old one stops working and the agent waits, with a clear message in its log, until you enter the new token
and restart it.

**Credentials for checks**, such as a database password, are sent to the agent with each task over the encrypted connection. The
agent keeps them in memory while the check runs. They are never written to disk or to the log, and they are removed from results.

**The service has few rights.** On Linux it runs as its own user, cannot write outside its state directory and has one
capability, `CAP_NET_RAW`, for ping. Scripts inherit these limits.

## Updates

```sh
sudo monitorly-agent update
sudo systemctl restart monitorly-agent
```

`update` downloads the newest release and installs it only if all of this holds:

1. The list of checksums is signed with the Monitorly release key, which is built into the program you already have.
2. The downloaded file matches its checksum.
3. The new program starts, and reports the version the release claims to be. It must be newer than the installed one.

Otherwise nothing changes. The previous program is kept next to the new one as `monitorly-agent.old`. To go back, rename it.

The agent never updates itself while running, and has no permission to replace its own program. For automatic updates, set
`auto_update = true` and enable the timer, which runs `update` once a day with a random delay:

```sh
sudo systemctl enable --now monitorly-agent-update.timer
```

On Windows, install with `-AutoUpdate`, or set `auto_update = true` and run the installer again.

A build without a release key, for example one you compiled yourself, says that updates are disabled.

The first installation is protected by HTTPS and the checksum. The Linux installer also verifies the signature when OpenSSL 3
is available. Windows PowerShell cannot verify this kind of signature, so there it is checked from the first update on.

## When the connection is lost

The agent reconnects by itself, first after about a second and then with growing pauses of up to a minute. Checks that are running
continue. Results and metrics wait in memory, up to 2,000 results and 120 metric samples, and are delivered after the
reconnection. Anything older than an hour is dropped.

No new checks start while disconnected, because the server decides when a check is due.

A result that may have been lost with the connection is sent again, with the same task id.

## Troubleshooting

Start with these two:

```sh
sudo monitorly-agent status
sudo journalctl -u monitorly-agent -n 50
```

On Windows, the log is `C:\ProgramData\Monitorly\state\agent.log`.

| Message | What to do |
|---|---|
| `the token is not valid or was revoked` | Create a new token for the agent in the dashboard, put it in `agent.toml` and restart |
| `no Monitorly server at this address (HTTP 404)` | Check `server`. If a reverse proxy is in front, it must pass on `/api/v1/agent/connect` |
| `the server redirects elsewhere` | Use the final address, usually with `https://` |
| `the server answered with HTTP 400` or `502` | The reverse proxy must allow WebSocket connections |
| `invalid peer certificate: UnknownIssuer` | The server uses a private certificate authority. Set `ca_file` |
| `the agent's local policy does not allow ... checks` | Add the kind to `allowed_kinds`, or set `process`, `system` or `docker` |
| `is a restricted address` | `allow_private` is `false`. Add the network to `allowed_networks` |
| `The agent is already running 32 checks` | Raise `max_concurrent`, or use longer intervals |
| Ping reports that it is not allowed | The service grants the permission. When you run the agent by hand: `sudo setcap cap_net_raw+ep monitorly-agent` |
| `can be read by every user on this machine` | `sudo chmod 640 /etc/monitorly/agent.toml` |
