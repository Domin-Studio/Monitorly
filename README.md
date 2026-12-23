<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/branding/readme/banner-dark.svg">
    <img alt="Monitorly" src="assets/branding/readme/banner-light.svg" width="100%">
  </picture>
</p>

<p align="center">
  <a href="https://github.com/Domin-Studio/Monitorly/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/Domin-Studio/Monitorly/actions/workflows/ci.yml/badge.svg"></a>
  <a href="https://github.com/Domin-Studio/Monitorly/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/Domin-Studio/Monitorly"></a>
  <a href="LICENSE"><img alt="Apache-2.0" src="https://img.shields.io/badge/licence-Apache--2.0-blue"></a>
</p>

Monitorly checks whether your websites, servers and scheduled jobs work, tells you when they do not, and shows your users a status page. It
runs on your own server, as one program with nothing else to install.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/branding/screenshots/overview-dark.png">
  <img alt="Overview with the state of all monitors, open incidents, provider announcements and recent events" src="assets/branding/screenshots/overview-light.png">
</picture>
<p align="center"><sub>Screenshots show example data.</sub></p>

## Start

```sh
git clone https://github.com/Domin-Studio/Monitorly && cd Monitorly
docker compose up -d
docker compose logs monitorly      # shows the setup token
```

Open <http://localhost:8080> and follow the setup. It takes about a minute and asks for a database, the address of your installation and an
administrator account.

Without Docker, there are single programs for [Linux and Windows](docs/installation.md). Before you make it reachable from the internet, read
the section about [HTTPS](docs/installation.md).

## What it does

- **Checks** HTTP with conditions on content, JSON and headers, and multi-step API flows. TCP, UDP, ping, DNS, certificates, domain expiry,
  WebSocket, PostgreSQL, MySQL, Redis and MongoDB, game servers, Docker containers, hosts and processes. [All checks](docs/monitors.md)
- **Watches scheduled jobs.** A backup or cron job reports in with one request. When it stays silent, you hear about it.
  [Heartbeats](docs/heartbeats.md)
- **Checks from several places.** Small agents run in other networks, connect outwards and only do what their own configuration allows. A
  monitor can require that several places agree before it counts as down. [Agents](docs/agents.md)
- **Tells the right people.** Email, Discord, Slack, Teams, Telegram, Mattermost, ntfy, Gotify, Pushover, PagerDuty and webhooks, with rules,
  escalation, quiet hours and a log of every delivery. [Notifications](docs/notifications.md)
- **Shows a status page** that you design in a visual editor: blocks, themes, own domain, password, subscriptions, versions.
  [Status pages](docs/status-pages.md)
- **Knows about your providers.** Announcements of cloud and hosting providers appear next to the monitors they concern. They never change the
  result of your own checks. [Providers](docs/providers.md)
- **Keeps track.** Incidents, planned maintenance, uptime and response times with CSV and JSON export. [Incidents](docs/incidents-and-maintenance.md),
  [analytics](docs/analytics.md)
- **Fits in.** A [REST API](docs/api.md) with an OpenAPI description, a [command line client](docs/cli.md) that keeps monitors in a file,
  [automations](docs/automations.md), and sandboxed [plugins](docs/plugins.md).
- **Protects credentials.** An encrypted vault, two-factor sign-in, roles, scoped tokens and an audit log.
  [Accounts and permissions](docs/accounts-and-permissions.md)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/branding/screenshots/status-page-dark.png">
  <img alt="Public status page with an open incident and ninety days of history for each service" src="assets/branding/screenshots/status-page-light.png">
</picture>

## How it compares

| | **Monitorly** | Uptime Kuma | Gatus | Checkmate | OneUptime | UptimeRobot |
|---|:---:|:---:|:---:|:---:|:---:|:---:|
| Open source, on your own server | ✅ | ✅ | ✅ | ✅ | ✅ | ❌ |
| No separate database or other service needed | ✅ | ✅ | ✅ | ❌ | ❌ | Hosted |
| Add and change monitors in the browser | ✅ | ✅ | ❌ | ✅ | ✅ | ✅ |
| REST API to add and change monitors | ✅ | ❌ | ❌ | ✅ | ✅ | ✅ |
| Heartbeats for scheduled jobs | ✅ | ✅ | ✅ | ✅ | ✅ | Paid |
| Agents that run checks inside your other networks | ✅ | ❌ | ❌ | 🟡 ¹ | ✅ | ❌ |
| Several accounts with roles | ✅ | ❌ | ❌ | ✅ | ✅ | Paid |
| Status page built from blocks in a visual editor | ✅ | 🟡 ² | ❌ | 🟡 ² | 🟡 ² | 🟡 ² |
| Announcements of your cloud and hosting providers | ✅ | ❌ | ❌ | ❌ | ✅ | Paid |
| Sandboxed plugins | ✅ | ❌ | ❌ | ❌ | 🟡 ³ | ❌ |
| PostgreSQL, MySQL, MariaDB or SQLite, your choice | ✅ | 🟡 ⁴ | 🟡 ⁴ | ❌ | ❌ | Hosted |
| On-call schedules, logs and traces | ❌ | ❌ | ❌ | ❌ | ✅ | ❌ |
| More than 30 notification services | ❌ | ✅ | ✅ | ❌ | ❌ | ❌ |
| Proven in many installations | ❌ | ✅ | ✅ | ✅ | ✅ | ✅ |

<sub>From the public documentation and source code of each project, December 2026. ❌ means that we found no sign of it there. ¹ Its agent reports
server metrics. ² Themes, colours or CSS on a given layout. ³ Your own code in monitors and workflows. ⁴ Two of them. Something wrong or out of
date? Please [tell us](https://github.com/Domin-Studio/Monitorly/issues). [Sources and details](docs/research/competitors.md)</sub>

## Is it for you?

It fits if you want one tool for uptime checks, alerts and status pages, and want to run it yourself.

It does not fit if you need metrics with many dimensions, logs or traces; use Prometheus and its relatives for those. There are no on-call
schedules yet, and one installation is one server without automatic failover. Monitorly is young: version 0.1 is tested thoroughly, but has not
yet been used in many different environments.

## Documentation

| | |
|---|---|
| **Run it** | [Installation](docs/installation.md) · [Configuration](docs/configuration.md) · [Databases and backups](docs/databases-and-backups.md) · [Upgrading](docs/upgrading.md) · [Troubleshooting](docs/troubleshooting.md) |
| **Use it** | [Monitors](docs/monitors.md) · [Heartbeats](docs/heartbeats.md) · [Notifications](docs/notifications.md) · [Status pages](docs/status-pages.md) · [Themes](docs/themes.md) · [Agents](docs/agents.md) |
| **Extend it** | [API](docs/api.md) · [Command line](docs/cli.md) · [Examples](examples) · [Write a plugin](docs/plugin-development.md) · [Architecture](docs/architecture.md) |

The [full index](docs/README.md) lists everything. Data can be kept in SQLite, PostgreSQL, MySQL or MariaDB.

## Take part

[CONTRIBUTING.md](CONTRIBUTING.md) explains how to build and test. The [roadmap](ROADMAP.md) shows what is planned. Questions are welcome in the
[discussions](https://github.com/Domin-Studio/Monitorly/discussions). Please report security problems [privately](SECURITY.md).

Monitorly is published under the [Apache License 2.0](LICENSE). It has no paid edition. Name and logo: see the [brand guidelines](docs/brand.md).
