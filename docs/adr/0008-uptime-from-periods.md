# 0008: Uptime is calculated from periods

**Context.** The simple way is to divide successful checks by all checks. The result then depends on how often is checked: a retry during an
outage counts as extra downtime, and a changed interval changes past figures.

**Decision.** Every change of status is stored as a period with a start and an end. Uptime is the time spent up or degraded divided by the
time spent up, degraded or down. Paused, pending, maintenance and time without monitoring count as neither.

**Consequences.**
- The figure means what people read into it: the share of time in which the service worked.
- It needs few rows, even for a year of data. Raw results can be deleted early without changing it.
- When the server was off, the gap is recorded as unknown. The figure does not claim to know what happened.
- An outage starts with the check that confirmed it. With several retries or a high failure threshold, the first minutes of an outage
  count as up. Checking more often or lowering the threshold makes the figure more exact.
