# Project status

Updated 2026-12-23. For plans, see the [roadmap](ROADMAP.md); for changes, the [changelog](CHANGELOG.md).

**Phase:** [0.1.0](https://github.com/Domin-Studio/Monitorly/releases/tag/v0.1.0) is released.

## Completed

| Area | State |
|---|---|
| Research, architecture, decision records | [Competitors](docs/research/competitors.md), [architecture](docs/architecture.md), [decisions](docs/adr/README.md) |
| Monitoring engine, agents, heartbeats | Done |
| Provider announcements, plugins, marketplace index | Done |
| Notifications, automations | Done |
| Dashboard, status pages, visual editor, custom themes | Done |
| Incidents, maintenance, analytics, exports | Done |
| Accounts, roles, two-factor sign-in, vault, audit log | Done |
| SQLite, PostgreSQL, MySQL, MariaDB; backup and restore | Done |
| REST API, OpenAPI, command line client, examples | Done |
| Docker, Compose, Linux and Windows installation | Done, see the tests below |
| Documentation | Done, see [docs](docs/README.md) |

## In progress

- Making the container images public in the package settings on GitHub. Until then, only the
  `docker-compose.yml` in the main folder works without signing in, because it builds from source

## Remaining for later versions

See the [roadmap](ROADMAP.md).

## Tests

| What | Where it runs |
|---|---|
| Unit and integration tests of all crates | CI on Linux and Windows, and locally |
| Server API, monitoring, failure and security tests | SQLite, PostgreSQL, MySQL and MariaDB |
| Every documented API operation against its OpenAPI description | CI |
| Dashboard: unit tests, all pages in a browser, accessibility rules, visual editor | CI, Chromium only |
| Setup, monitor, outage and status page in a browser against the real server | CI, Chromium only |
| Container images, Compose files, systemd and Windows services | CI |

## Load

Measured once on a Windows 11 desktop with SQLite and a release build, against HTTP targets on the same machine:

| Load | Result |
|---|---|
| 2,000 monitors, every 20 seconds | 96 of 100 planned checks per second, a third of a CPU core, 98 MB of memory |
| 5,000 monitors, every 10 seconds | Not reached on Windows, which ran out of outgoing ports. Skipped checks are counted and do not report outages |

There is no measurement on Linux yet.

## Not verified

- Discord, Slack, Teams, Telegram, Pushover, PagerDuty and a public mail server: tested against local stand-ins that follow
  their documentation, never against the real service
- Redis, MongoDB, Source, FiveM and Docker checks: tested against stand-ins only
- Firefox, Safari and screen readers
- Status page labels in languages other than English have not been checked by native speakers
- Heartbeat examples for PHP and a real crontab

## Known issues

- The Windows installers check SHA-256 sums but not the Ed25519 signature
- Domain expiry needs RDAP. Top-level domains without it give a clear error
- PostgreSQL and MySQL monitors do not verify the server certificate unless told to
- Custom domains of status pages are verified once, not again later
- MySQL monitors run their query even if the server does not support read-only transactions. Use a read-only account

## Latest architectural decisions

- `0001_initial.sql` is part of a release and must not change any more. New changes go into new migrations
- One process with embedded dashboard and no external queue or cache ([decisions](docs/adr/README.md))
- `jiff` replaces `chrono`, which had open advisories
- Failed sign-ins are counted per account and address, so that nobody can lock others out easily
- Private targets are allowed per monitor, channel and action, by administrators only
- Repeated maintenance follows a chosen time zone and its original plan
