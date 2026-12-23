# Analytics

**Analytics** answers how reliable your services were, in a period you choose: the last 24 hours, 7, 30 or 90 days, a year,
or your own dates. Limit it to a monitor or a group if you like. Each figure is compared with the period before it, of the
same length.

## The figures

| Figure | Meaning |
|---|---|
| Uptime | Share of the time in which the service was up or degraded |
| Downtime | Time in which it was down |
| Outages | How often it went down |
| Average response | Average time of the checks |
| Time to recovery | Average length of the outages that began and ended in the period |
| During provider incidents | Downtime that overlaps with an announcement of a [linked provider](providers.md#link-a-monitor). It is part of the downtime and is not subtracted |

Time in maintenance, paused, pending or with the Monitorly server switched off is left out, neither good nor bad.

What uptime means over 30 days:

| Uptime | Downtime |
|---|---|
| 99 % | 7 hours 12 minutes |
| 99.9 % | 43 minutes |
| 99.99 % | 4 minutes |

An outage begins with the first check that notices it. With an interval of 5 minutes, one that lasts 2 minutes may not be
noticed at all. For precise figures, use short intervals.

**Locations** shows the share of good checks for each location. This is not the uptime: a location can fail while the monitor
stays up, because the others decide with it.

**Why checks failed** counts the [reasons](monitors.md#why-a-check-failed).

## Export

**Export** creates a CSV or JSON file for the chosen period.

| Data | Contents |
|---|---|
| Summary | One line for each monitor |
| Series | Response time and availability over time |
| Outages | Every outage with start and end |
| Results | Every single check. Can be large |

In CSV files, texts that a spreadsheet could take for a formula begin with an apostrophe. An organisation can export 20 times
in 5 minutes. With the [API](api.md#export-data), you can do it regularly.

## How far back it goes

Single results, hourly averages and daily figures are kept for different periods, by default 14 days, 120 days and about 3
years. Periods of up to 2 days use single results, up to 100 days hourly averages, and longer ones daily figures. A short
period in the distant past can therefore be empty although a long one covering it is not. See
[how long data is kept](databases-and-backups.md#how-long-data-is-kept).

## The overview

The start page shows the present: what is down, open incidents and the last 24 hours. Editors arrange its panels for
the whole organisation with **Customise**. [Plugins](plugins.md) can add panels.
