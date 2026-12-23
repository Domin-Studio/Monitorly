# Troubleshooting

First look at the log. It usually names the reason.

| Installation | Log |
|---|---|
| Docker Compose | `docker compose logs --tail 100 monitorly` |
| systemd | `journalctl -u monitorly -n 100` |
| Windows | `C:\ProgramData\Monitorly Server\server.log` |

For more detail, set `MONITORLY_LOG=debug` and restart. [Agents](agents.md#troubleshooting) and
[plugins](plugins.md#problems) have their own sections.

## Installation and start

**I cannot find the setup token.** It is in the log, in the line that begins with "Open". A restart writes a new one. If
there is none, the setup has been finished already.

**The dashboard does not open from another computer.** Look at `MONITORLY_BIND`: with `127.0.0.1`, only the same machine can
connect. This is the default of the Windows installer. Then check the firewall.

**"DATABASE_TYPE is …, but DATABASE_URL is a … URL".** The two contradict each other. Correct or remove `DATABASE_TYPE`.

**The server cannot connect to the database.** It tries again for a while and then ends. Check host, user and password.
Special characters in the password must be [encoded](databases-and-backups.md#addresses). In a container, `localhost` is the
container itself, not the host.

**"The database was created by a newer Monitorly version".** You started an older program. Install the newer one, or
[go back properly](upgrading.md#going-back).

**The browser says that this build contains no dashboard.** The program was compiled without it. Build the
[dashboard first](installation.md#from-source).

**The setup or every other page answers 503.** The installation is not finished. Open `/setup`.

## Checks

**"Checks are skipped: this machine is out of network ports or files".** Every check opens a new connection, and the operating
system keeps its port reserved for one to two minutes. With default settings that allows roughly 450 checks per second against the same
address on Linux, and roughly 130 in total on Windows. Skipped checks do not count as outages. Use longer intervals, move
monitors to [agents](agents.md), or widen the port range: `net.ipv4.ip_local_port_range` on Linux,
`netsh int ipv4 set dynamicport tcp` on Windows.

## Signing in

**Signing in seems to work, but the sign-in page comes back.** The public address begins with `https://`, but you opened the
dashboard with `http://`. The browser then does not send the cookie. Open the `https://` address.

**"Too many failed attempts".** Wait 15 minutes. If this concerns everybody behind a reverse proxy,
`MONITORLY_TRUSTED_PROXIES` is missing, and all of them share [one address](installation.md#trusted-proxies).

**Password or phone lost.** See [forgotten password](accounts-and-permissions.md#forgotten-password).

## Dashboard

**Nothing updates by itself, or agents cannot connect through the proxy.** The reverse proxy does not pass on WebSocket
connections, or changes the `Host` header. Compare it with the [nginx example](installation.md#nginx).

**Links in messages lead to the wrong address.** Change the public address under **Settings**, **Instance**, **General**.
`MONITORLY_PUBLIC_URL` has no effect after the setup.

**A plugin cannot be uploaded: status 413.** The limit of the reverse proxy is too low. For nginx, set
`client_max_body_size 20m`.

## Monitors

**"… is a restricted address".** The target is in a private network. See [private addresses](monitors.md#private-addresses).

**It works in my browser, but the check fails.** The server is somewhere else: it may use another DNS server, have no IPv6 or
be blocked by a firewall. Some websites refuse programs that are not browsers. Press **Test now** and read the message.

**A monitor is degraded, although one location reports a failure.** This is intended, as long as fewer locations fail than
you [require](monitors.md#locations).

**A monitor stays pending.** No location can run it. The agent is offline, or it is outside its active hours.

**Ping fails, everything else works.** Many networks block ping. If the message says that the machine allows neither ICMP
sockets nor the ping command, the server lacks the right to send it. The supplied systemd service has this right; if you
start the program in your own way, give it the capability `CAP_NET_RAW`.

**Checks start late.** Under **Settings**, **Instance**, **System**, look at how late checks start. If many are waiting,
raise `MONITORLY_MAX_CONCURRENT_CHECKS`. A slow disk or database has the same effect.

**"secret was encrypted with unknown master key".** The database does not belong to this `master.key`, for example after a
restore. [Put the right key in place](databases-and-backups.md#the-master-key).

## Notifications

**The monitor is down, but no message came.**

1. Is there a [rule](notifications.md#rules) with this event and this monitor? A channel alone does nothing.
2. Look at **Notifications**, **Deliveries**. If the message is there, the reason for the failure is too.
3. If it is not there, see [when no alert is sent](notifications.md#when-no-alert-is-sent).

**Emails do not arrive.** Send a test under **Settings**, **Instance**, **Email**. If it succeeds, look in the spam folder
and check that the sender belongs to a domain your mail server may use.

**Too many messages.** Add a retry or require more failed checks, use [dependencies](monitors.md#dependencies), and let the
rule [collect events](notifications.md#whom-to-tell-and-when).

## Status pages

**The change is not visible.** Drafts are visible only after **Publish**. Figures can be 15 seconds old.

**The domain cannot be verified.** Look at the record yourself: `nslookup -type=TXT _monitorly.status.example.com`. Many DNS
providers add your domain to the name automatically, so enter only `_monitorly.status` there.

**The browser warns about the certificate of my own domain.** Your proxy has no certificate for it. See
[certificate](status-pages.md#certificate).

## Space

**The database is large or grows quickly.** See [how much space it needs](databases-and-backups.md#how-much-space-it-needs).
Shorten the time for single results. A SQLite file keeps its size but reuses the space.

## Ask for help

Open an [issue](https://github.com/Domin-Studio/Monitorly/issues) with the version, the kind of installation, the database
and the relevant lines of the log. Remove names, addresses and tokens first. Do not report security problems there; see
[SECURITY.md](../SECURITY.md).
