# Error budget

An uptime objective of 99.9% over 30 days allows 43 minutes of downtime. This plugin records downtime as it happens and shows how much of that allowance is left.

- **Dashboard widget**: the ten monitors that used the most of their budget.
- **Status page component**: uptime, objective and remaining budget for one monitor.
- **Automation step** "Reset error budget": forgets the recorded downtime of a monitor.

## How downtime is counted

Recording starts when the plugin is enabled; earlier outages are not included. An outage begins with a "down" event, or with a missed or failed heartbeat, and ends when the monitor is up or degraded. Time spent in degraded state does not use the budget. If you pause or delete a monitor while it is down, reset its budget to stop the clock.

## Permissions

- **Receive events**: this is how the plugin learns about outages.
- **Store data**: keeps up to 90 days of outages for each monitor.

The plugin makes no network connections.
