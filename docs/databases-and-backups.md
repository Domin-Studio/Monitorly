# Databases and backups

Everything Monitorly knows is in one database, including uploaded images and installed plugins. Only one thing is outside:
the [master key](#the-master-key). You need both to restore an installation.

## Which database

| | SQLite | PostgreSQL | MySQL, MariaDB |
|---|---|---|---|
| Extra service | none | yes | yes |
| Choose it when | you want the least work. The right choice for most | you have very many monitors, or run PostgreSQL already | you run it already |
| Tested with | the built-in version | 14 and 18 | MySQL 8.4, MariaDB 11.8 |

All functions work with every database. You can [move later](#move-to-another-database), so it is safe to begin with SQLite.

**One server for each database.** Never let two Monitorly servers use the same database. Each would run all checks and send
all alerts. There is no cluster mode.

**Keep a SQLite file on a local disk**, not on a network share. Its `-wal` and `-shm` files belong to it.

### Addresses

| Database | `DATABASE_URL` |
|---|---|
| SQLite | `sqlite:///var/lib/monitorly/monitorly.db`, on Windows `sqlite://C:/Data/monitorly.db`. The file is created |
| PostgreSQL | `postgres://user:password@host:5432/monitorly` |
| MySQL | `mysql://user:password@host:3306/monitorly` |
| MariaDB | `mariadb://user:password@host:3306/monitorly` |

Special characters in a password must be encoded, for example `@` as `%40`. With PostgreSQL and MySQL, create the database
and a user who may create tables in it first:

```sql
-- PostgreSQL
CREATE USER monitorly PASSWORD 'secret';
CREATE DATABASE monitorly OWNER monitorly;

-- MySQL and MariaDB
CREATE DATABASE monitorly CHARACTER SET utf8mb4;
CREATE USER 'monitorly'@'%' IDENTIFIED BY 'secret';
GRANT ALL ON monitorly.* TO 'monitorly'@'%';
```

Monitorly creates its tables when it starts. If the database is not ready yet, it keeps trying for a while.

## Back up

```sh
monitorly-server backup monitorly-backup.jsonl
```

This works while the server runs and creates a file that fits every database. An existing file is not overwritten. The file
is not compressed; `gzip` makes it much smaller.

`--without-history` leaves out single check results, host metrics, events and plugin logs. The averages that charts and
uptime need stay in. Use it when the full file gets too large.

**Copy the master key once**, to a different place than the backups. It does not change.

### Docker Compose

```sh
docker compose exec monitorly /usr/local/bin/monitorly-server backup /data/backup.jsonl
docker compose cp monitorly:/data/backup.jsonl "monitorly-$(date +%F).jsonl"
docker compose cp monitorly:/data/master.key .
```

The program cannot replace the first file, and the container has no shell to delete it. For regular backups, use a name with
a date and a directory of the host. Add it to the Compose file, and give it to the user of the container:

```yaml
    volumes:
      - monitorly-data:/data
      - ./backups:/backups
```

```sh
sudo install -d -o 65532 -g 65532 -m 700 backups
docker compose up -d
docker compose exec -T monitorly /usr/local/bin/monitorly-server backup "/backups/monitorly-$(date +%F).jsonl"
```

### systemd

```sh
sudo install -d -o monitorly -g monitorly -m 700 /var/backups/monitorly
sudo -u monitorly monitorly-server --env-file /etc/monitorly/server.env \
  backup "/var/backups/monitorly/monitorly-$(date +%F).jsonl"
sudo cp /var/lib/monitorly/master.key /root/monitorly-master.key
```

For a backup every night, put this into `/etc/cron.d/monitorly`. In a crontab, `%` must be written as `\%`:

```cron
30 2 * * * monitorly /usr/local/bin/monitorly-server --env-file /etc/monitorly/server.env backup /var/backups/monitorly/monitorly-$(date +\%F).jsonl
35 2 * * * monitorly find /var/backups/monitorly -name '*.jsonl' -mtime +14 -delete
```

Copy the files to another machine, and let a [heartbeat](heartbeats.md) tell you when a backup did not run.

### Windows

As administrator:

```powershell
& "C:\Program Files\Monitorly Server\monitorly-server.exe" --env-file "C:\ProgramData\Monitorly Server\server.env" `
  backup "D:\Backups\monitorly-$(Get-Date -Format yyyy-MM-dd).jsonl"
Copy-Item "C:\ProgramData\Monitorly Server\master.key" D:\Safe\
```

### Good to know

- **Treat a backup as confidential.** Stored passwords and tokens in it are encrypted, but names, addresses, email addresses
  and password hashes are not hidden.
- **A backup is not a snapshot of one moment.** It reads the tables one after the other while the server goes on working. For
  an exact state, stop the server first.
- **The tools of your database work too**, such as `pg_dump`. Their files fit only the same kind of database. To copy a
  SQLite file directly, stop the server first.
- **Try a restore** before you need it.

## Restore

A backup is loaded into an **empty** database. If something goes wrong on the way, nothing is changed.

1. Install Monitorly in the same version or a newer one, but do not finish the setup. Stop it.
2. Put the master key in place: as `master.key` in the data directory, or its content in `MONITORLY_MASTER_KEY`.
3. Set `DATABASE_URL` permanently. Normally the setup would store it, but you skip the setup.
4. Load the backup and start the server.

With systemd:

```sh
sudo systemctl stop monitorly
sudo install -o monitorly -g monitorly -m 600 monitorly-master.key /var/lib/monitorly/master.key
echo 'DATABASE_URL=sqlite:///var/lib/monitorly/monitorly.db' | sudo tee -a /etc/monitorly/server.env
sudo install -o monitorly -g monitorly -m 600 monitorly-backup.jsonl /var/lib/monitorly/restore.jsonl
sudo -u monitorly monitorly-server --env-file /etc/monitorly/server.env restore /var/lib/monitorly/restore.jsonl
sudo rm /var/lib/monitorly/restore.jsonl
sudo systemctl start monitorly
```

With Docker Compose and SQLite, write these two lines into `.env`, the first with the content of your `master.key`:

```sh
MONITORLY_MASTER_KEY=...
DATABASE_URL=sqlite:///data/monitorly.db
```

Then, with a new and empty volume:

```sh
sudo chown 65532 monitorly-backup.jsonl
docker compose run --rm -v "$PWD/monitorly-backup.jsonl:/backup.jsonl:ro" monitorly restore /backup.jsonl
docker compose up -d
```

`compose.postgres.yml` and `compose.mysql.yml` already set `DATABASE_URL` and pass on the master key from `.env`.

| Message | Meaning |
|---|---|
| The database is not empty | It already has users. Use a new database |
| The backup is from a newer version | Update Monitorly first |
| The file is truncated | The backup was not finished, or the copy is not complete |

## Move to another database

This is a backup and a restore with a different `DATABASE_URL`. It works in every direction between SQLite, PostgreSQL, MySQL
and MariaDB.

1. Stop the server, so that nothing is added in the meantime.
2. Run `backup` with the old settings.
3. Create the new, empty database, and set `DATABASE_URL` to its address. The variable takes precedence over what the setup
   stored in `monitorly.toml`. Adjust `DATABASE_TYPE` if you use it.
4. Run `restore` with the new settings.
5. Start the server. The master key stays the same.

With Docker, `docker compose stop` and `docker compose run --rm monitorly backup /data/move.jsonl` do the first two steps.
Keep the volume `monitorly-data`: it still holds the master key.

Keep the old database until you have seen that everything is there.

## The master key

Monitorly encrypts everything it must be able to read again: the secrets in the vault, passwords in monitors and channels,
plugin settings, the password of the mail server and the keys for two-factor sign-in. Passwords of users are not among them,
because only a hash of them is stored.

The key is in `master.key` in the data directory, or in `MONITORLY_MASTER_KEY`. The setting takes precedence.

**Without the key, these values are lost.** There is no way around it. Everything else in the database stays readable, but
you would have to enter all credentials again.

**With the key and a copy of the database, all credentials can be read.** Keep the two apart. If you do not want the key next
to the data, take it from a password manager or the secret store of your platform through `MONITORLY_MASTER_KEY_FILE`.

### Change the key

Do this when somebody could have seen the key.

1. Create a new one with `monitorly-server generate-key`.
2. Set `MONITORLY_MASTER_KEY=NEW,OLD`, the new key first. The old one is the content of `master.key`, if you have not used
   the setting before.
3. Restart the server. It writes with the new key and still reads with both.
4. Run `monitorly-server rotate-keys`. It encrypts all values again.
5. Remove the old key from the setting and restart.

Backups made before that need the old key. Keep it as long as you keep them.

Afterwards, unsubscribe links in old messages of status pages no longer work, and visitors have to enter the password of a
protected page again. Somebody who has the old key *and* an old copy of the database can still read the old values, so change
the credentials themselves too.

## How long data is kept

Each organisation decides under **Settings, Data retention**. Every value can be from 1 to 3,650 days.

| Setting | Default | Covers |
|---|---|---|
| Single results | 14 days | Every check with its message, and the metrics of agents |
| Hourly averages | 120 days | Charts of weeks and months, and received heartbeats |
| Daily figures | 1,100 days | Uptime over long periods, and outages |

Fixed periods:

| Data | Kept for |
|---|---|
| Audit log | 730 days |
| Resolved announcements of providers | 400 days |
| Events | 180 days |
| Sent and failed notifications, runs of automations | 90 days |
| Expired invitations | 30 days |
| Plugin logs | 14 days |
| Status page subscribers who never confirmed | 7 days |

Incidents, maintenance and versions of status pages stay until somebody deletes them, or their page.

Old data is removed once an hour. If you shorten a period, older data is gone after the next run and cannot be restored.

## How much space it needs

Single results need by far the most. In SQLite, one check of a website takes about half a kilobyte. This gives for each
monitor and location, with the default of 14 days:

| Interval | Results a day | Space |
|---|---|---|
| 5 minutes | 288 | about 2 MB |
| 1 minute | 1,440 | about 10 MB |
| 10 seconds | 8,640 | about 60 MB |

So 100 monitors with a one-minute interval need about 1 GB. These figures are calculated from sample records; your own values
depend on the kind of check and the length of messages. The current size is shown under **Settings, Instance, System**.

Longer intervals and a shorter time for single results save the most. Uptime and long-term charts do not suffer, because they
use the averages.

A SQLite file shrinks step by step after old data is removed. A little free space stays inside and is used again.
