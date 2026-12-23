# Incidents and maintenance

An **incident** is an unplanned problem that you document and tell others about. **Maintenance** is planned work.

## Incidents

### Automatic incidents

By default, Monitorly opens an incident when a monitor goes down or a heartbeat is missed or reports a failure, and resolves
it when it recovers. A degraded monitor does not open one. Change this under **Settings**, **General** of your organisation:

| Option | Default | Meaning |
|---|---|---|
| Open an incident when a monitor goes down | on | |
| Wait before opening | 0 seconds | Ignores outages that are shorter |
| Severity | Major | |
| Resolve the incident when the monitor recovers | on | Off means that a person decides when it is over |

Each monitor can deviate from this in its own settings.

**Automatic incidents are public** when the monitor is on a published [status page](status-pages.md): they appear there, and
subscribers get an email. The public text is neutral: "Website is not responding as expected. We are investigating." The
technical reason is in the field **Cause**, which only members see. If you do not want this, turn automatic incidents off, or
wait a few minutes before opening.

### Report one yourself

Open **Incidents**, **Report incident**.

| Field | Notes |
|---|---|
| Title, message | What users notice, in their words |
| State | Investigating, identified, monitoring or resolved |
| Severity | Minor, major or critical |
| Started | Can be in the past |
| Monitors, status pages | What is affected, and where it is shown |
| Email the subscribers | Sends the message to the subscribers of these pages |

### Keep it up to date

Add an **update** with the new state and a message. Each one is either public or, without "Show on status pages", a note for
your team. An update with an open state on a resolved incident opens it again.

**Acknowledge** tells your team that somebody is working on it. It stops
[reminders and further steps](notifications.md#whom-to-tell-and-when) for the incident and its monitors. It does not resolve
anything.

**Cause** is for your own analysis and is never public.

Times and downtime in [analytics](analytics.md) come from the monitors, not from incidents. You can edit or delete an
incident without changing the uptime.

## Maintenance

While maintenance is in progress, the chosen monitors show **maintenance**. They are still checked, but no alerts are sent
and the time does not count for the uptime.

Open **Incidents**, **Maintenance** and plan one:

| Field | Notes |
|---|---|
| Title, description | Shown on the status pages |
| Start, end | At most one year apart |
| Repeat | Not at all, daily, weekly or monthly |
| Monitors, status pages | What is affected, and where it is announced |
| Email the subscribers of these pages | When it is planned, when it starts and when it ends |

It starts and ends by itself, within seconds. You can also start it early, finish it early or cancel it.

If a monitor is still down when the maintenance ends, you are alerted then.

### Repeated maintenance

The next date is created when the current one ends. Cancelling one ends the series.

Repetitions keep the local time in the **time zone** you choose, also when the clocks change. Monthly maintenance on the 29th,
30th or 31st falls on the last day of a shorter month. Starting or ending one occurrence early does not move the next ones.

### Without a date

For unplanned work, pause the monitor, or let an [automation](automations.md) start maintenance, for example when a
deployment begins.
