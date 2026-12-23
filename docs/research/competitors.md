# What other tools do, and what Monitorly takes from it

Looked at in December 2026. This is a reading of public documentation, issue trackers and forums, not a hands-on comparison, and products
change. Much of the criticism of commercial services comes from companies that sell an alternative; where that is so, it says so. Nothing was
copied: no code, designs or branding.

## Tools

| Tool | Licence and form | Strengths | Gaps that matter here |
|---|---|---|---|
| [Uptime Kuma](https://github.com/louislam/uptime-kuma) | MIT, self-hosted | Very easy to start, many notification channels, large community | Monitors are managed over [an internal Socket.io API](https://github.com/louislam/uptime-kuma/wiki/Internal-API), not a REST API; [its HTTP routes](https://github.com/louislam/uptime-kuma/blob/master/server/routers/api-router.js) are for push monitors and badges. Checks from other places go through Globalping, a third-party service, with [one monitor per location](https://blog.globalping.io/global-monitoring-uptime-kuma-and-globalping/). [Several users with roles](https://github.com/louislam/uptime-kuma/issues/6200) are requested, not available |
| [Gatus](https://github.com/TwiN/gatus) | Apache-2.0, self-hosted | Small, fast, conditions as code, good for teams that keep everything in Git | Configured in a YAML file. The interface shows results but does not manage monitors, and [the API](https://github.com/TwiN/gatus#api) reads results and accepts pushed ones |
| [Checkmate](https://github.com/bluewave-labs/checkmate) | AGPL-3.0, self-hosted | Uptime and server metrics together, heartbeats, roles, [API keys](https://github.com/bluewave-labs/checkmate/blob/develop/docs/api-keys.md), modern interface | [Needs MongoDB](https://raw.githubusercontent.com/bluewave-labs/Checkmate/develop/README.md) beside it |
| [Statping-ng](https://github.com/statping-ng/statping-ng) | GPL-3.0, self-hosted | Status page and monitoring in one program | A continuation of a project whose original development stopped; activity is hard to judge |
| [OneUptime](https://raw.githubusercontent.com/OneUptime/oneuptime/master/README.md) | Apache-2.0 except the enterprise parts, self-hosted or hosted | Incidents, on-call, logs and traces in one place; probes in your own networks; watches the status pages of providers | PostgreSQL, ClickHouse and Valkey run beside it, and the [README](https://github.com/OneUptime/oneuptime#self-host-with-docker-compose) asks for at least 8 GB of memory. Audit logs belong to the paid edition |
| UptimeRobot | Commercial, hosted | Nothing to run, several locations, an API on every plan. Watches the status of third-party services | Heartbeats, checks from several locations and maintenance windows [need a paid plan](https://uptimerobot.com/pricing.md). Users report [a steep price change for old plans](https://lowendtalk.com/discussion/221814/uptimerobot-raised-pricing-by-62-any-one-got-email). A competitor's review also describes [false alarms and limits on commercial use of the free plan](https://hyperping.com/blog/uptimerobot-reviews); we did not check the terms themselves |

## Complaints that shaped the design

| What people complain about | What Monitorly does |
|---|---|
| **The monitor itself becomes slow.** Uptime Kuma users describe [slow loading and a 2.3 GB database with about 96 monitors](https://github.com/louislam/uptime-kuma/issues/4709) and [false alarms from a locked SQLite database](https://github.com/louislam/uptime-kuma/issues/7338) | Results are written in batches by one writer. Charts read hourly and daily summaries. A database problem delays the recording of results and never changes a status |
| **Moving to another database is not possible.** The [migration guide](https://github.com/louislam/uptime-kuma/wiki/Migration-From-v1-To-v2) of Uptime Kuma 2 does not support going from SQLite to MariaDB | Backups do not depend on the database and restore into any supported one |
| **False alarms from one location** | Retries, a failure threshold, and a quorum over several locations. An agent without a connection does not vote |
| **No proper API** | A versioned REST API with an OpenAPI description that is tested against the server; the dashboard uses nothing else |
| **Many services to run** | One program and SQLite by default |
| **Limits and price changes of hosted services** | Self-hosted, Apache-2.0, no paid edition |
| **Plugins with full access to the server** | Sandboxed WebAssembly with permissions that the administrator grants |
| **"Is it us or our provider?"** | Provider announcements are shown next to the monitors they concern. They never change a monitor's status |

## Where others are ahead

- **Uptime Kuma** has more notification channels built in and years of use in very different environments.
- **Hosted services** check from many places around the world without any work. With Monitorly you install agents.
- **OneUptime** includes on-call schedules, logs and traces. Monitorly has none of these.
- **Prometheus with Grafana** is the better choice for metrics with many dimensions. Monitorly can be scraped by it, and does not replace it.
