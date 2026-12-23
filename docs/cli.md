# Command line client

`monitorly` controls a Monitorly server from a terminal, a script or a CI pipeline. It can also report the result of scheduled
jobs, for which it needs no account.

## Install

Download the file for your system from the [releases page](https://github.com/Domin-Studio/Monitorly/releases), rename it to
`monitorly` and put it in a directory on your `PATH`. Or build it with Rust: `cargo build --release -p monitorly-cli`.

## Log in

1. In the dashboard, create an API token. Give it only the scopes you need: `monitors:read` is enough to look around.
2. Run:

   ```sh
   monitorly login --server https://monitorly.example.com
   ```

   Paste the token when asked. It is not shown while you type.
3. Try it: `monitorly status`

The address and the token are stored in a file that only you can read:

| System | File |
|---|---|
| Linux, macOS | `~/.config/monitorly/config.toml` |
| Windows | `%APPDATA%\Monitorly\config.toml` |

The token is only ever sent to the server you logged in to. `monitorly logout` deletes the file.

In scripts and CI, use variables instead of logging in:

| Variable | Meaning |
|---|---|
| `MONITORLY_URL` | Address of the server, same as `--server` |
| `MONITORLY_TOKEN` | API token. There is no option for it, because other users can see the arguments of a program |
| `MONITORLY_ORG` | Organisation id, slug or name, same as `--org`. Only needed when the token can use several |
| `MONITORLY_CONFIG_DIR` | Directory of the configuration file |
| `NO_COLOR` | Switches colours off |

Options win over variables, and variables win over the file.

## Everyday use

```sh
monitorly status                          # counts, problems and open incidents
monitorly monitors list --status down
monitorly monitors show "Web shop"        # by name or id
monitorly monitors pause "Web shop"
monitorly monitors resume "Web shop"
monitorly monitors check "Web shop"       # check now
monitorly monitors delete "Old site"      # asks first
```

`pause`, `resume`, `check` and `delete` accept several monitors. In a script, `delete` needs `--yes`.

Every command accepts `--json`, which prints the data of the API unchanged.

### Create a monitor

```sh
monitorly monitors create http --name "Web shop" --url https://shop.example.com --contains "Add to basket"
monitorly monitors create tcp --name Database --host db.example.com --port 5432 --interval 30
monitorly monitors create ping --name Router --host 192.0.2.1 --location rack-1
monitorly monitors create heartbeat --name "Nightly backup" --cron "0 3 * * *" --timezone Europe/Warsaw
```

`monitorly monitors create http --help` lists all options. For anything else, describe the monitor in a file:

```sh
monitorly monitors create --file monitor.yaml
```

### Try a check without saving it

```sh
monitorly test https://shop.example.com
monitorly test monitor.yaml
```

The check runs once on the server. The exit code is 0 when the target is up and 10 when it is down.

### Incidents

```sh
monitorly incidents list
monitorly incidents create --title "Slow checkout" --message "We are looking into it." --severity minor --monitor "Web shop"
monitorly incidents update inc_0192... --status identified --message "A database index is missing."
monitorly incidents resolve inc_0192... --message "The index is in place."
```

Updates are visible on the status pages of the incident unless you add `--private`. Subscribers get an e-mail only with `--notify`.

### Secrets

```sh
monitorly secrets list                          # names, never values
monitorly secrets set db-password < password.txt
monitorly secrets set db-password --server-env DB_PASSWORD
```

`set` creates the secret or replaces its value. The value is asked for or read from standard input, without its final line break.
`--server-env` stores no value: it names an environment variable of the server. Refer to a secret as `{{secret:db-password}}`.

## Monitors as a file

Keep your monitors in version control and let `apply` bring the server in line with the file:

```yaml
# monitors.yaml
monitors:
  - name: Web shop
    group: Production
    tags: [shop, public]
    spec:
      type: http
      url: https://shop.example.com
      assertions:
        - { source: body, op: contains, value: Add to basket }
    settings:
      interval_secs: 30
      depends_on: [Database]

  - name: Database
    group: Production
    spec: { type: tcp, host: db.example.com, port: 5432 }
    settings: { locations: [rack-1] }
```

```sh
monitorly apply -f monitors.yaml --dry-run    # show what would change
monitorly apply -f monitors.yaml
```

Applying the same file again changes nothing. TOML (`[[monitors]]`) and JSON files have the same structure.

To start from what you have:

```sh
monitorly export -o monitors.yaml
```

How it works:

- **Monitors are matched by name**, so names must be unique. A renamed monitor is a new one.
- **What you leave out gets its default value.** There is one exception: without `enabled`, a monitor stays paused or running as it is.
- **Groups, agents and other monitors are referred to by name.** Missing groups are created. `server` is the main server.
- **Mistakes stop everything early.** The whole file is checked, including misspelt settings, before anything is changed.
- **Monitors that are not in the file are left alone**, unless you add `--prune`, which deletes them together with their history.
  It asks first; in CI add `--yes`. Nothing is deleted when another change failed or when the file is empty.
- **A new heartbeat monitor prints its token** and signing secret. Store them: they are shown once.

**Passwords in the file.** Do not write them down. Save them with `monitorly secrets set` and use `{{secret:NAME}}`. If a file does
contain a plain password, the server moves it into its vault and never returns it, so `apply` cannot tell whether it changed. It
says so and leaves the stored value alone. `--update-secrets` sends it again.

Fields of `spec` for each type, and all `settings`, are described in the API reference.

Example for GitHub Actions:

```yaml
- run: monitorly apply -f monitors.yaml --prune --yes
  env:
    MONITORLY_URL: https://monitorly.example.com
    MONITORLY_TOKEN: ${{ secrets.MONITORLY_TOKEN }}
```

The token needs `monitors:read` and `monitors:write`, and `agents:read` when the file names agents.

## Report jobs with heartbeats

A heartbeat monitor raises an alarm when a job does **not** report in. Create one as shown above. You get a monitor id and a token
that starts with `mhb_`.

### Wrap a command

```sh
export MONITORLY_URL=https://monitorly.example.com
export MONITORLY_HEARTBEAT_TOKEN=mhb_...
monitorly heartbeat run mon_0192... -- /usr/local/bin/backup --full
```

This reports the start, runs the command, and reports success or failure with its duration and exit code.

- The exit code is the one of your command.
- Your command reads and writes the terminal directly. Ctrl-C and SIGTERM reach it, and its result is still reported.
- **Your job always runs.** If Monitorly is unreachable or the token is wrong, you get a warning on standard error and nothing else
  changes. The final report is tried three times, which can delay the end by up to about half a minute.
- The heartbeat token and signing secret are removed from the environment of your command.

There is no shell in between. For pipes, use one: `-- sh -c 'pg_dump shop | gzip > shop.gz'`.

In a crontab, keep the token in a file with mode 600:

```cron
MONITORLY_URL=https://monitorly.example.com
0 3 * * * monitorly heartbeat run mon_0192... --token-file /etc/backup/heartbeat-token -- /usr/local/bin/backup
```

### Send single heartbeats

```sh
monitorly heartbeat send mon_0192... --start
monitorly heartbeat send mon_0192...
monitorly heartbeat send mon_0192... --fail --message "Disk full"
monitorly heartbeat send mon_0192... --exit-code $?
```

Unlike `run`, this fails when the heartbeat cannot be delivered.

### Signed heartbeats

A heartbeat token can only report to its own monitor. If you want proof that a report was not forged by someone who saw the token,
require signatures in the monitor and pass the signing secret:

```sh
export MONITORLY_HEARTBEAT_SECRET=...
```

Each request is then signed with HMAC-SHA-256 together with the current time, and the server rejects signatures that are more than
five minutes old. The clock of the machine must be correct.

## Exit codes

| Code | Meaning |
|---|---|
| 0 | Success |
| 1 | Failure, including an `apply` that was only partly successful |
| 2 | Wrong usage, or a confirmation is missing |
| 3 | Not logged in, or the token is not valid or lacks a scope |
| 4 | Not found |
| 5 | Rejected as invalid, by the client or the server |
| 6 | The server is unreachable or overloaded |
| 10 | The target is down (`test`, and `status --exit-code`) |

`heartbeat run` returns the exit code of your command. If the command cannot be started, it is 127 or 126, as in a shell.

Error messages go to standard error. With `--json` they are JSON as well: `{"error": {"code", "message", "fields"}}`.

## Completions

```sh
monitorly completions bash > ~/.local/share/bash-completion/completions/monitorly
monitorly completions zsh > "${fpath[1]}/_monitorly"
monitorly completions fish > ~/.config/fish/completions/monitorly.fish
```

In PowerShell, add this line to your `$PROFILE`:

```powershell
monitorly completions powershell | Out-String | Invoke-Expression
```

## Security notes

- Use a separate token for every pipeline, with few scopes and an expiry date. Revoke it in the dashboard when it is no longer
  needed.
- `login` warns when the address is not encrypted.
- The client never follows redirects, so a token cannot be carried to another address.
- Text from the server is cleaned of control characters before it is shown in a terminal. `--json` output is left as it is.
