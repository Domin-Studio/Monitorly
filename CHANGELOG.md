# Changelog

All notable changes. The format follows [Keep a Changelog](https://keepachangelog.com), versions follow
[Semantic Versioning](https://semver.org). Before 1.0, minor versions may contain incompatible changes; they are marked.

## [Unreleased]

## [0.1.0] - 2026-12-23

First release.

- **Server** as one program with the dashboard inside, for SQLite, PostgreSQL, MySQL and MariaDB, with a setup wizard, backups that move between
  databases, and images for Docker
- **Checks:** HTTP, multi-step HTTP, TCP, UDP, ping, DNS, TLS certificates, domain expiry, WebSocket, databases, game servers, Docker, hosts,
  processes, scripts on agents, and heartbeats for scheduled jobs
- **Agents** for other networks and hosts, with their own limits on what they run and signed updates
- **Notifications** through twelve kinds of channels, with rules, escalation, grouping, quiet hours and retries
- **Incidents, maintenance and status pages** with a visual editor, versions, own domains and subscriptions
- **Themes** with your own colours, corners and fonts for the dashboard and status pages, with export and import
- **Provider announcements** from public status feeds
- **Automations**, a sandboxed **plugin** system with a marketplace and seven plugins
- **REST API** with OpenAPI description, and `monitorly`, the command line client
- **Accounts** with roles, two-factor sign-in, API tokens, an encrypted vault and an audit log

[Unreleased]: https://github.com/Domin-Studio/Monitorly/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/Domin-Studio/Monitorly/releases/tag/v0.1.0
