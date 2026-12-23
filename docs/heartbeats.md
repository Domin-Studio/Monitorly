# Heartbeats

Most monitors ask a service whether it works. A heartbeat monitor waits: your job reports to Monitorly, and when a report does not
arrive in time, you get an alarm. This suits backups, imports, scheduled tasks and everything else that has no address to check. It
also notices when the job did not run at all, or the machine is off.

## Set up

1. Create a monitor of the type heartbeat. Enter either an interval or the cron expression and time zone of the job, and a grace
   period for normal delays.
2. Copy the ID of the monitor (`mon_...`) and its token (`mhb_...`). The token is shown once.
3. Let the job report when it has finished:

   ```sh
   curl -fsS -m 10 --retry 3 --retry-connrefused -X POST -H "Authorization: Bearer mhb_..." \
     https://monitor.example.com/api/v1/heartbeat/mon_...
   ```

The token can do nothing except report for this one monitor. With the API, create the monitor like this; the answer contains
`heartbeat_token` and `signing_secret`:

```json
{
  "name": "Nightly backup",
  "spec": {
    "type": "heartbeat",
    "cron": "0 3 * * *",
    "timezone": "Europe/Berlin",
    "interval_secs": 86400,
    "grace_secs": 900,
    "max_runtime_secs": 7200
  }
}
```

`interval_secs` must always be present, but is ignored when there is a cron expression.

## When the alarm comes

- **Before the first report** the monitor is pending and raises no alarm, so you can create it first and change the job later. Send
  one report by hand to see that it arrives.
- **With an interval**, the next report is expected one interval after the last one.
- **With a cron expression**, it is expected at the next time of the schedule after the last report.
- **The grace period** is added to that time. When it has passed without a report, the monitor is down.
- **The next successful report** ends the outage.

With a cron expression, a report that arrives slightly *before* the planned time, because the clock of the machine is fast, counts
for that time. "Slightly" is the grace period, but at most a tenth of the time between two runs.

## Start, success and failure

| Address | Meaning |
|---|---|
| `/api/v1/heartbeat/{id}/start` | The job begins |
| `/api/v1/heartbeat/{id}/success`, or without an ending | The job has finished |
| `/api/v1/heartbeat/{id}/fail` | The job has failed |

One report at the end is enough. A start report gives you two more things:

- Monitorly measures how long the job runs.
- With `max_runtime_secs`, a job that has started but does not finish within this time raises an alarm. During the run this limit
  replaces the normal schedule, and the grace period is not added. Without `max_runtime_secs`, a start report does not postpone
  anything.

A failure counts at once. If a job may fail now and then, raise `failure_threshold` in the settings of the monitor.

Use POST when you can. GET works as well, for tools that offer nothing else.

## Details in a report

The body is optional. As JSON, all fields are optional too:

```json
{
  "exit_code": 0,
  "duration_ms": 93500,
  "message": "Saved 1204 files",
  "metadata": { "files": 1204, "bytes": 73400320 }
}
```

- `exit_code`: any value except 0 makes the report a failure, even at `/success`. So a script can always call the same address.
- `duration_ms`: the run time, if you measure it yourself. Otherwise the time since the start report is used.
- `message`: shown in the history and in alarms. Cut off after 500 characters.
- `metadata`: any JSON object of up to 8 KiB, kept with the report.

A body that is not JSON becomes the message:

```sh
/usr/local/bin/backup 2>&1 | tail -n 5 | curl -fsS -m 10 -X POST -H "Authorization: Bearer mhb_..." \
  -H "Content-Type: text/plain" --data-binary @- https://monitor.example.com/api/v1/heartbeat/mon_...
```

This example reports success even when the backup fails, because the shell looks only at the end of the pipe. The scripts below do
it right.

The answer tells the new state:

```json
{ "ok": true, "status": "up", "next_expected_at": 1893463200000 }
```

| Status | Reason |
|---|---|
| 401 | The token is wrong, has expired, or belongs to another monitor |
| 403 | The signature is wrong or missing |
| 422 | The body is not valid |
| 429 | More than 120 reports in a minute for one monitor |

## Advice for jobs

- **The job comes first.** A report must never stop it: set a time limit, and only print a warning when a report fails.
- **Try again** two or three times, so that a short network problem does not cause a false alarm.
- **Keep the token out of the script**, in an environment variable or in a file that only the user of the job can read.
- **Use one monitor for each job** and machine. If two jobs share a monitor, one hides the failure of the other.

## New token

Create a new token in the dashboard, or with `POST /api/v1/orgs/{org}/monitors/{id}/heartbeat-tokens`. With
`{"grace_secs": 86400}` the old one works for another day, so you can change the job without a gap.

## Signed reports

The token travels with every request. Whoever sees it, for example in a log of a proxy, can send reports. A signature protects
against that: it proves that the sender knows a second secret, which is never transmitted, and that the body was not changed.

1. Copy the signing secret (`mhs_...`). It is shown once, together with the token. You can create a new one at any time; the old one
   stops working at once.
2. Add two headers to every report:

   ```
   X-Monitorly-Timestamp: 1893456000000
   X-Monitorly-Signature: v1=5d0c...
   ```

   The timestamp is the Unix time in milliseconds. The signature is the HMAC-SHA256 of the timestamp, a dot and the exact body, as
   lowercase hexadecimal digits. The key is the complete secret including `mhs_`. An empty body is signed as `1893456000000.`
3. When it works, turn on `require_signature` in the monitor. From then on, reports without a signature are refused.

The timestamp may be at most five minutes off, so the clock of the machine must be right. Within these five minutes a recorded
request can be sent again; HTTPS prevents recording.

To check your own implementation: the secret `mhs_example`, the timestamp `1893456000000` and the body `{"exit_code":0}` give

```
v1=a6fc4be0705f03b71f03f340395682bc167a86bb030edb36eb2f6bccc021f874
```

## Ready-made scripts

All scripts read these variables. They sign their reports when a secret is set.

| Variable | Content |
|---|---|
| `MONITORLY_URL` | Address of the server, such as `https://monitor.example.com` |
| `MONITORLY_MONITOR` | ID of the monitor, `mon_...` |
| `MONITORLY_HEARTBEAT_TOKEN` | Token, `mhb_...` |
| `MONITORLY_HEARTBEAT_SECRET` | Signing secret, `mhs_...`. Optional |

If you can install a program on the machine, `monitorly heartbeat run` does the same without a script: see [cli.md](cli.md).

### Bash and cron

[heartbeat.sh](../examples/heartbeat/bash/heartbeat.sh) runs a command, reports its start and its exit code, and ends with the same
exit code. It works in every POSIX shell and needs `curl`.

```sh
heartbeat.sh /usr/local/bin/backup --full
```

In a crontab, load the variables from a file with mode 600:

```cron
0 3 * * * . "$HOME/.config/backup-heartbeat" && "$HOME/bin/heartbeat.sh" /usr/local/bin/backup --full
```

For a pipe, use one shell for all of it: `heartbeat.sh bash -o pipefail -c 'pg_dump shop | gzip > shop.gz'`.

### PowerShell

[heartbeat.ps1](../examples/heartbeat/powershell/heartbeat.ps1) does the same on Windows. It works with Windows PowerShell 5.1 and
PowerShell 7.

```powershell
$env:MONITORLY_URL = 'https://monitor.example.com'
$env:MONITORLY_MONITOR = 'mon_...'
$env:MONITORLY_HEARTBEAT_TOKEN = 'mhb_...'
.\heartbeat.ps1 -Program C:\Tools\backup.exe -Arguments '--full'
```

### Windows Task Scheduler

Save the token in a file that only the user of the task can read. Then let
[register-task.ps1](../examples/heartbeat/powershell/register-task.ps1), which must be next to `heartbeat.ps1`, create the task:

```powershell
.\register-task.ps1 -Name 'Nightly backup' -Program C:\Tools\backup.exe -At 03:00 `
    -Url https://monitor.example.com -Monitor mon_... -TokenFile C:\Tools\heartbeat-token.txt
```

With `-WhatIf` it only shows what it would do. To change an existing task by hand, enter `powershell.exe` as the program and this as
its arguments:

```
-NoProfile -NonInteractive -ExecutionPolicy Bypass -File "C:\Tools\heartbeat.ps1" -Program "C:\Tools\backup.exe" -Url "https://monitor.example.com" -Monitor "mon_..." -TokenFile "C:\Tools\heartbeat-token.txt"
```

### Python

[heartbeat.py](../examples/heartbeat/python/heartbeat.py) needs no packages. An exception in the block is reported as a failure:

```python
from heartbeat import heartbeat

with heartbeat() as details:
    files = back_up()
    details["message"] = f"Saved {files} files"
```

### Node.js

[heartbeat.mjs](../examples/heartbeat/node/heartbeat.mjs) needs no packages:

```js
import { withHeartbeat } from "./heartbeat.mjs";

await withHeartbeat(async () => {
  const files = await backUp();
  return { message: `Saved ${files} files` };
});
```

### Rust

[main.rs](../examples/heartbeat/rust/src/main.rs) uses the crate `ureq`. Copy `send` and `report`, and put your work into `job`.

### PHP

[heartbeat.php](../examples/heartbeat/php/heartbeat.php) needs the curl extension:

```php
with_heartbeat(function (): array {
    $files = back_up();
    return ['message' => "Saved $files files"];
});
```

### Docker

For a container that runs once and ends, put `heartbeat.sh` into the image, with `curl` installed, and start the job through it:

```dockerfile
ENTRYPOINT ["heartbeat.sh"]
CMD ["/usr/local/bin/backup", "--full"]
```

Pass the variables with `docker run --env-file heartbeat.env`. [examples/heartbeat/docker](../examples/heartbeat/docker) contains a
complete image that runs its job on a schedule with the cron daemon of Alpine.

A report from inside a container goes to the address of the server as seen from there. `localhost` is the container itself.
