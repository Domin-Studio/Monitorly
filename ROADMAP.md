# Roadmap

What is planned, in rough order. Dates are not promised. What is finished is in the [changelog](CHANGELOG.md); the exact state of the work is in
[PROJECT_STATUS.md](PROJECT_STATUS.md). Votes and comments on issues influence the order.

## Next: 0.2

- Import from Uptime Kuma backups
- Signature check in the Windows installers
- Renewed verification of custom domains
- Dashboard in more languages (status pages already have several)
- Redis Sentinel and database checks with client certificates

## Later

- On-call schedules with rotations, holidays and overrides
- Browser checks that execute JavaScript, as a separate worker
- A second server that takes over when the first fails, chosen through the database
- Single sign-on with OpenID Connect in the core; today a plugin can provide sign-in
- SMS and voice calls
- Maintenance calendars as iCal

## Before 1.0

- A stable API and plugin interface, with a documented period for removing something
- An independent security audit
- Experience from installations with several thousand monitors

## Not planned

- **Metrics, logs and traces.** Prometheus, Loki and OpenTelemetry do this better. Monitorly offers its own figures at `/metrics`.
- **MongoDB as the storage.** See [ADR 0003](docs/adr/0003-portable-sql.md).
- **A paid edition with features held back.**
