# Architecture

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../assets/branding/docs/architecture-dark.svg">
  <img alt="Browsers, status page visitors, scheduled jobs and agents connect to one server process, which checks services, sends alerts, polls provider feeds and stores everything in one SQL database." src="../assets/branding/docs/architecture-light.svg">
</picture>

Monitorly is one Rust process and one SQL database. The dashboard is compiled into the program, so there is no web server, cache or
message broker to run beside it. Agents are optional and connect to the server, never the other way round.

The reasons behind the larger choices are in the [decision records](adr/README.md).

## Repository

| Directory | Contents |
|---|---|
| `apps/server` | The server: HTTP API, background services, embedded dashboard |
| `apps/agent` | The agent for other hosts and networks |
| `apps/cli` | `monitorly`, the command line client |
| `apps/dashboard` | The dashboard and status page editor (Svelte, TypeScript) |
| `crates/core` | Types that make up the API, the agent protocol and the stored documents; the network policy |
| `crates/engine` | Decisions without I/O: status, quorum, schedules, heartbeats, notification rules |
| `crates/monitoring` | One executor per kind of check, shared by the server and the agent |
| `crates/notifications` | Channels: settings, message formats, delivery |
| `crates/providers` | Provider feeds, brought into one format |
| `crates/status-pages` | Layout schema, validation, sanitising and rendering of status pages |
| `crates/plugins`, `crates/plugin-sdk` | The WebAssembly host, and the library for writing plugins |
| `crates/security` | Vault encryption, password hashing, tokens, TOTP, signatures, redaction |
| `crates/db` | One query layer for SQLite, PostgreSQL, MySQL and MariaDB; migrations; backups |
| `plugins`, `marketplace` | Plugins maintained with Monitorly, and the public index |

Dependencies point downwards only: apps use crates, and no crate knows about HTTP handlers or the dashboard.

## What happens during a check

1. **Schedule.** The engine keeps a queue ordered by due time. Monitors are spread over their interval, so 500 monitors with a
   one-minute interval do not all start in the same second.
2. **Resolve.** References such as `{{secret:API_KEY}}` are replaced just before the check. Every value used is also given to a
   redactor, which removes it from messages and details afterwards.
3. **Run.** The server runs the check itself, or sends it to the agents that the monitor names. The network policy is applied to the
   resolved address at the moment of connecting, so a DNS answer that changes in between does not get around it.
4. **Decide.** Each location counts its own failures and successes. The quorum setting then decides about the monitor. A location that
   gives no answer, such as an agent that is offline, says nothing about the target.
5. **Record.** Results go to a queue and are written in batches twice a second, together with hourly and daily summaries. A change of
   status is recorded as a period with a start and an end. Uptime is calculated from these periods, not from counting checks.
6. **Tell.** A change of status becomes an event. Events open and resolve incidents, run automations, reach plugins and are matched
   against the notification rules. Each alert is stored as a delivery before it is sent, so a restart does not lose it.
7. **Show.** Dashboards receive the change over a WebSocket. Published status pages are rendered on the server and cached briefly.

## When something breaks

| Failure | Behaviour |
|---|---|
| The database is unreachable | Checks continue. Results wait in memory and are written later; `/readyz` reports the problem |
| The database refuses a single result | That result is discarded with a log entry; the others are stored |
| A channel fails | The delivery is retried with growing pauses and shown in the delivery log |
| An agent disappears | Its checks pause. The monitor does not go down for that reason. After a minute you are told that the agent is offline |
| The server restarts | State is loaded from the database. Alerts that were sent are not repeated |
| The server was off | Time in which nothing was checked counts as unknown, neither as uptime nor as downtime |
| A plugin crashes or hangs | The call ends at its limit. After repeated faults the plugin is switched off |

## Data

Tables are created by the migrations in [`crates/db/migrations`](../crates/db/migrations). Queries are written once in a common subset
of SQL. Times are Unix milliseconds. IDs have a prefix for their type and are sortable by creation time (`mon_…`, `inc_…`). Settings
with a varying shape, such as the options of a check, are stored as JSON text and validated by the types in `crates/core`.

Raw results are kept for a limited time, summaries for longer. See [databases and backups](databases-and-backups.md).

## Security boundaries

| Boundary | Rule |
|---|---|
| Organisation | Every query names the organisation. Tests go through all routes as a stranger |
| Role and token scope | Checked in every handler, and again while a live connection is open |
| Server to network | Private, loopback and metadata addresses are refused unless an administrator allows them |
| Server to agent | The agent decides what it runs. Scripts must be listed in its own configuration; the server can only name them |
| Agent to server | An agent can only answer the checks it was given. Its text and numbers are limited before use |
| Plugin | No file system, no sockets, no clock beyond what the host offers, and limits on memory, time and computation |
| Status page | Everything written by users is escaped or sanitised. The only script is Monitorly's own, enforced by a content security policy |

[SECURITY.md](../SECURITY.md) explains how to report a problem.

## Limits of the design

- **One server process per database.** Two would both run every check and send every alert twice. A second host can stand by with the
  same database, but it must not run at the same time.
- **One region for the dashboard.** Agents give you more places to check from, not a server that survives the loss of its host. Have
  something else watch the server itself; `/healthz` and `/readyz` are made for that.
