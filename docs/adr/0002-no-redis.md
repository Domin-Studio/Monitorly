# 0002: No Redis

**Context.** Redis was considered for live updates, rate limits, sessions and the alert queue.

**Decision.** Monitorly does not use it.

**Reasons.**
- With [one process](0001-one-process.md), live updates and rate limits only need memory.
- Alerts must survive a restart, so they belong in the database, in the same transaction logic as everything else.
- Sessions have to be revocable immediately. A table does that, and it is one lookup per request.
- Redis would be a second thing to install, secure, back up and monitor.

**Consequences.** Rate limits start again when the server restarts. That is acceptable: a restart cannot be caused from outside.
