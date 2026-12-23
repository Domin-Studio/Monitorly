# Configuration

There are two kinds of settings:

- **Settings of the program**, such as the port and the database. They are environment variables or lines in a file, and are
  read when the server starts. After a change, restart it.
- **Settings in the dashboard**, such as the mail server and who can create an account. They are stored in the database and
  work at once.

Nothing has to be set. Without any settings, the server listens on port 8080 and keeps its data in `./data`.

## Where settings come from

Monitorly looks for each setting in this order and takes the first one it finds:

1. an environment variable;
2. the file given with `--env-file`;
3. for the database address only, `monitorly.toml` in the data directory. The setup writes this file when you choose a
   database there;
4. the default.

An empty value counts as not set.

A file for `--env-file` has one `NAME=value` in each line. Lines that begin with `#` are comments, and quotation marks around
a value are optional. [.env.example](../.env.example) is a template.

```sh
monitorly-server --env-file /etc/monitorly/server.env
```

**Passwords from files.** `DATABASE_URL`, `MONITORLY_MASTER_KEY`, `MONITORLY_SETUP_TOKEN` and `MONITORLY_METRICS_TOKEN` can
also be read from a file, which suits Docker and Kubernetes secrets. Add `_FILE` to the name and give the path:
`MONITORLY_MASTER_KEY_FILE=/run/secrets/master_key`.

## All program settings

### General

| Setting | Default | Meaning |
|---|---|---|
| `MONITORLY_DATA_DIR` | `./data` | Directory for the SQLite database, `master.key` and `monitorly.toml`. In the container `/data` |
| `MONITORLY_BIND` | `0.0.0.0:8080` | Address and port to listen on. `127.0.0.1:8080` accepts connections from the same machine only |
| `MONITORLY_PUBLIC_URL` | `http://localhost:8080` | Suggested in the setup and used in the first log line. **After the setup it has no effect**; change the public address in the dashboard |
| `MONITORLY_SETUP_TOKEN` | random | Token for the setup, at least 16 characters. Normally a random one is written to the log. Ignored after the setup |

### Database

| Setting | Default | Meaning |
|---|---|---|
| `DATABASE_URL` | chosen in the setup | Address of the database, see [databases and backups](databases-and-backups.md#addresses) |
| `DATABASE_TYPE` | | `sqlite`, `postgres`, `mysql` or `mariadb`. Only a safeguard: the server does not start if it does not fit `DATABASE_URL` |
| `MONITORLY_DATABASE_CONNECTIONS` | `16` | Most connections to the database, from 2 to 200 |

### Encryption

| Setting | Default | Meaning |
|---|---|---|
| `MONITORLY_MASTER_KEY` | `master.key` in the data directory, created at the first start | Key that encrypts stored passwords and tokens: 32 bytes, as base64 or hexadecimal digits. Several keys are separated by commas, the newest first. See [the master key](databases-and-backups.md#the-master-key) |
| `MONITORLY_SECRET_...` | | Values for the vault that you do not want to store in the database. See [secrets](accounts-and-permissions.md#secrets-from-the-environment) |

### Network and HTTPS

| Setting | Default | Meaning |
|---|---|---|
| `MONITORLY_TRUSTED_PROXIES` | none | Addresses or networks of your reverse proxies, separated by commas. Only their `X-Forwarded-For` is believed. See [trusted proxies](installation.md#trusted-proxies) |
| `MONITORLY_TLS_CERT`, `MONITORLY_TLS_KEY` | none | Certificate and key as PEM files, to serve HTTPS [without a proxy](installation.md#without-a-proxy). Always set both |

### Operation

| Setting | Default | Meaning |
|---|---|---|
| `MONITORLY_MAX_CONCURRENT_CHECKS` | `200` | Checks the server runs at the same time, from 1 to 10,000. Agents have their own limit |
| `MONITORLY_METRICS_TOKEN` | none | Token for [/metrics](#metrics-for-prometheus). Without it, only the same machine can read them |
| `MONITORLY_LOG` | `info` | How much is logged: `error`, `warn`, `info`, `debug` or `trace`. Filters for single parts are possible, such as `info,sqlx=debug` |
| `MONITORLY_LOG_FORMAT` | text | `json` writes one JSON object per line |
| `MONITORLY_LOG_FILE` | standard output | Write to this file instead. It starts over at 5 MiB and one older file is kept with the ending `.1`. The format is always text |

By default, some libraries are quieter than `info`. Setting `MONITORLY_LOG` replaces these exceptions too.

### Only for the Compose files

| Setting | Default | Meaning |
|---|---|---|
| `MONITORLY_PORT` | `8080` | Port on the host. Not used with Caddy |
| `DATABASE_PASSWORD` | required | Password of the PostgreSQL or MySQL container. Only letters and digits |
| `MONITORLY_DOMAIN` | required | Domain for `compose.caddy.yml` |

Compose hands over only what its file names. These are:

| File | Settings read from `.env` |
|---|---|
| `docker-compose.yml` | `MONITORLY_PORT`, `MONITORLY_PUBLIC_URL`, `MONITORLY_MASTER_KEY`, `MONITORLY_METRICS_TOKEN`, `DATABASE_URL`, `MONITORLY_TRUSTED_PROXIES`, `MONITORLY_SETUP_TOKEN` |
| `compose.postgres.yml`, `compose.mysql.yml` | `MONITORLY_PORT`, `MONITORLY_PUBLIC_URL`, `MONITORLY_MASTER_KEY`, `MONITORLY_METRICS_TOKEN`, `MONITORLY_TRUSTED_PROXIES`, `MONITORLY_SETUP_TOKEN`, `DATABASE_PASSWORD` |
| `compose.caddy.yml` | `MONITORLY_DOMAIN`, `MONITORLY_MASTER_KEY`, `MONITORLY_METRICS_TOKEN`, `DATABASE_URL`, `MONITORLY_SETUP_TOKEN` |

For everything else, add a line under `environment:`, for example `MONITORLY_LOG: ${MONITORLY_LOG}`.

## Settings in the dashboard

### For the whole server

Only instance administrators see these, under **Settings, Instance**.

| Setting | Default | Meaning |
|---|---|---|
| Public address | from the setup | Start of all links in messages, invitations, heartbeats and webhooks. With `https://`, cookies are sent over encrypted connections only |
| Who can create an account | People with an invitation | Nobody, people with an invitation, or anyone. "Nobody" still lets invited people join |
| New accounts must confirm their email address | off | Needs a mail server |
| Allow checks of private addresses | off | Lets administrators of an organisation permit private addresses for single monitors, channels and automations. See [private addresses](monitors.md#private-addresses) |
| Except these networks | none | Private networks that every monitor may reach, for example `10.0.8.0/24`. Shown while the setting above is off, but it applies in both cases |
| Read provider feeds every | 3 minutes | At least 1 minute. See [providers](providers.md) |
| Plugin marketplace | the public catalogue | Address of the catalogue. Empty turns the marketplace off |
| Trusted plugin keys | the key of Monitorly | Plugins signed with one of these keys count as verified. See [plugins](plugins.md#trust) |

**Email** is a page of its own. It holds the host, port, encryption, user name, password and sender of your mail server, and
sends a test message.

| Encryption | Usual port | |
|---|---|---|
| STARTTLS | 587 | The default. If the server does not offer encryption, nothing is sent |
| TLS | 465 | |
| None | 25 | Only within your own network |

When you change the host, enter the password again. This way nobody can redirect a stored password to another server.

**Users** lists all accounts. You can disable one or make it an administrator of the instance. You cannot do either to
yourself.

**System** shows the version, the database with its size, the number of monitors, how late checks start, waiting results and
messages, connected agents and memory.

### For one organisation

| Page under Settings | Contents |
|---|---|
| General | Name, and when [incidents are opened automatically](incidents-and-maintenance.md#automatic-incidents) |
| Members, API tokens, Secrets, Audit log | See [accounts and permissions](accounts-and-permissions.md) |
| Automations | See [automations](automations.md) |
| Data retention | How long results are kept. See [retention](databases-and-backups.md#how-long-data-is-kept) |

## Commands of the server

`monitorly-server` without a command starts the server. The others do one thing and end.

| Command | Purpose |
|---|---|
| `serve` | Start the server. This is the default |
| `healthcheck` | End with 0 if the server on this machine answers. For container health checks |
| `backup FILE` | Write all data to a new file, also while the server runs. `--without-history` leaves out single results, host metrics, events and plugin logs |
| `restore FILE` | Load a backup into an empty database. Stop the server first |
| `generate-key` | Print a new master key |
| `rotate-keys` | Encrypt all stored secrets again with the first key in `MONITORLY_MASTER_KEY` |
| `reset-password EMAIL` | Ask for a new password and end all sessions of the user. `--disable-totp` also turns off two-factor sign-in |

`--env-file FILE` works with every command, `--version` prints the version and `--help` explains the options.

The commands need the same settings as the server, above all the same data directory and database:

```sh
# Docker Compose
docker compose exec monitorly /usr/local/bin/monitorly-server reset-password anna@example.com

# systemd
sudo -u monitorly monitorly-server --env-file /etc/monitorly/server.env reset-password anna@example.com
```

```powershell
# Windows, as administrator
& "C:\Program Files\Monitorly Server\monitorly-server.exe" --env-file "C:\ProgramData\Monitorly Server\server.env" reset-password anna@example.com
```

With systemd, `MONITORLY_DATA_DIR` must be in `server.env`, as in the [installation](installation.md#linux-with-systemd).
Otherwise the command looks in the wrong directory. On Windows, the settings write the log to a file, so look there if a
command fails without an explanation.

The new password is visible while you type it.

## Health and metrics

| Address | Answer |
|---|---|
| `/healthz` | 200 while the program runs. Use it to decide whether to restart |
| `/readyz` | 200 when the database answers and checks are less than two minutes late, otherwise 503 with the reason. Also 503 before the setup is finished |
| `/metrics` | Figures for Prometheus |

### Metrics for Prometheus

With `MONITORLY_METRICS_TOKEN`, send it as a bearer token:

```yaml
scrape_configs:
  - job_name: monitorly
    authorization: { credentials: your-token }
    static_configs: [{ targets: ["monitor.example.com:8080"] }]
```

Without a token, only requests from the same machine are answered, and only if they did not come through a proxy. In a
container, this means that you need a token.

| Metric | Meaning |
|---|---|
| `monitorly_uptime_seconds` | Time since the start |
| `monitorly_monitors`, `monitorly_monitors_by_status` | Number of monitors |
| `monitorly_checks_running`, `monitorly_checks_waiting` | Checks at this moment, and those waiting for a free place |
| `monitorly_checks_skipped_total` | Checks skipped because the machine ran out of [network ports or files](troubleshooting.md#checks) |
| `monitorly_scheduler_lag_ms` | How late the latest check started |
| `monitorly_writer_queue` | Results waiting to be stored |
| `monitorly_results_written_total`, `monitorly_results_dropped_total` | Results stored, and results lost because the database could not keep up |
| `monitorly_agents_online` | Connected agents |
| `monitorly_deliveries_pending` | Notifications waiting to be sent |

If checks are waiting all the time, raise `MONITORLY_MAX_CONCURRENT_CHECKS` or use longer intervals. If results are dropped,
the database is too slow: see [which database](databases-and-backups.md#which-database).

Monitorly cannot report its own failure. Let another system open `/healthz` from outside, for example a second Monitorly.
