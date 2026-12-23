# 0001: One process instead of several services

**Context.** A monitoring platform has clearly separate jobs: an API, a scheduler, workers, a notification queue and status pages.
They are often built as separate services with a broker between them. The people who host Monitorly themselves mostly have one small
server and want to spend no time on it.

**Decision.** Everything runs in one process as Tokio tasks. The code is separated into crates instead, with decisions kept apart from
input and output.

**Consequences.**
- Installation is one program or one container, and one thing to update.
- Parts talk through channels in memory. There is no broker that can fail between them.
- An installation is limited by one machine. The work is mostly waiting for the network, so one machine goes a long way.
- There is no high availability. Two servers on one database would do everything twice. A later version could elect a leader through
  the database; the scheduler is the only part that would have to change.
