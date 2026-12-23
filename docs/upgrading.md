# Upgrading

An upgrade replaces the program. The database is adapted automatically at the next start.

1. Read the [notes of the release](https://github.com/Domin-Studio/Monitorly/releases).
2. [Make a backup](databases-and-backups.md#back-up). It is the only way back, see [below](#going-back).
3. Install the new version.
4. Look at the log, and open the dashboard. **Settings, Instance, System** shows the version.

Monitoring pauses for the seconds of the restart. Running checks are finished first and their results are stored.
Notifications that wait in the queue are sent afterwards. Agents reconnect by themselves. An interruption of more than two
minutes is recorded as unknown time and counts neither as uptime nor as downtime.

## Docker Compose

```sh
docker compose pull
docker compose up -d
docker compose logs --tail 50 monitorly
```

The Compose files use the tag `latest`. To decide yourself when to change the version, write an exact one, for example
`ghcr.io/domin-studio/monitorly:1.2.3`.

A new version of Monitorly does not need a new version of PostgreSQL or MySQL. Be careful with the image of the database: a
new major version of PostgreSQL cannot read the files of the old one. Use a
[backup and restore](databases-and-backups.md#move-to-another-database) for that.

## Linux with systemd

Download and check the new program as in the [installation](installation.md#linux-with-systemd), then:

```sh
sudo install -m 755 monitorly-server-x86_64-unknown-linux-musl /usr/local/bin/monitorly-server
sudo systemctl restart monitorly
journalctl -u monitorly -n 50
```

## Windows

Run the [installer](installation.md#windows) again as administrator. It keeps data and settings:

```powershell
powershell -ExecutionPolicy Bypass -File .\install-server.ps1
```

## Agents

Agents are updated separately, see [updates of the agent](agents.md#updates). Update the server first.

## Plugins

Plugins are not updated together with Monitorly. When the marketplace has a newer version, it offers **Update** there. See
[plugins](plugins.md).

## Going back

A new version can change the structure of the database. An older program then refuses to start and says that the database was
created by a newer version. To go back:

1. Stop the server.
2. Install the old version.
3. [Restore the backup](databases-and-backups.md#restore) from before the upgrade into a new, empty database.

Everything recorded after the backup is lost. If the new version did not change the structure, the old program simply starts
again.

**With MySQL and MariaDB**, a change of the structure that fails half-way cannot be undone by the database. Never skip the
backup there. SQLite and PostgreSQL return to the state before the change.
