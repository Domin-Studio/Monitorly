# Monitors

A monitor checks one thing at regular intervals and records whether it works. This page covers every kind of check, how a
status is decided, and the options all monitors share. For jobs that report to Monitorly, see [heartbeats](heartbeats.md).

## Create a monitor

1. Open **Monitors**, **New monitor**, and choose a type.
2. Fill in what to check. Everything else has a sensible default.
3. Press **Test now**. The check runs once and shows the result. Nothing is saved.
4. Save.

A new monitor is **pending** until its first result. No alerts are sent until there is a
[channel and a rule](notifications.md).

To create many at once, use the [command line client](cli.md#monitors-as-a-file) with a file, or the
[API](api.md#create-a-monitor).

## What the statuses mean

| Status | Meaning |
|---|---|
| Up | The check succeeds |
| Degraded | It works, but something needs attention: it is slow, a certificate expires soon, or some locations fail while others do not |
| Down | The check fails, in enough locations and often enough in a row |
| Pending | No result yet, or no location can run the check at the moment |
| Maintenance | [Planned work](incidents-and-maintenance.md#maintenance) is in progress. No alerts |
| Paused | Switched off by somebody, or by an automation |

**Degraded because of locations is intended.** With three locations and the default "most locations", one failing location
makes the monitor degraded and not down: the service is probably fine, and the network in between is not. If one location is
enough for you, change **Report down when**.

**Uptime** is measured in time, not in the number of checks. Degraded counts as up. Pending, paused and maintenance are left
out, and so is the time when the Monitorly server itself was off for more than two minutes.

## Options all monitors share

### When it runs

| Option | Default | Limits |
|---|---|---|
| Interval | 1 minute | 10 seconds to 7 days |
| Timeout | 10 seconds | 0.1 to 120 seconds. A test stops after 30 seconds |
| Active hours | always | Days of the week with a start and an end, in a time zone you choose. Outside them, no checks run |

A check never starts while the previous one of the same monitor and location is still running.

### When it counts as down

| Option | Default | Meaning |
|---|---|---|
| Retries | 1, after 5 seconds | A failed check is repeated shortly afterwards, up to 10 times, before it counts as failed |
| Failed checks until down | 1 | Failed checks in a row, each at its interval, before the location counts as down |
| Good checks until up again | 1 | The same for the recovery |
| Degraded above | off | A successful but slower check is degraded |

Retries hide short hiccups and cost only seconds. More failed checks until down avoid false alarms from unsteady services,
but every further one delays the alert by an interval.

Two failures are not retried because the answer would be the same: an address that is not allowed, and an expired certificate
or domain.

### Locations

A location is the server itself or an [agent](agents.md#use-the-agent-in-a-monitor). Each one checks independently and has
its own state, shown on the page of the monitor.

**Report down when** decides what they add up to:

| Choice | Down when |
|---|---|
| Any location fails | at least one fails |
| Most locations fail | more than half fail. With two locations, both |
| All locations fail | every one fails |

If only some fail and it is not enough, the monitor is degraded. An agent that is offline has no vote: the others decide
alone. If nobody is left, the monitor becomes pending, and you are told about the agent through the event "Agent goes
offline".

Host resources, processes, containers and scripts can only be checked by agents. Plugin monitors and heartbeats exist only on
the server.

### Dependencies

If a website runs on a server, one failure would cause two alerts. Under **Depends on**, name the monitors this one needs.
While one of them is down, no alert is sent for this one. It still shows its real status, and the outage counts.

Before Monitorly decides, it checks the other monitor again, so the order of the checks does not matter. If the other one
recovers and this one does not, you get the alert then.

### Provider and incidents

Under **Providers**, link the companies the service depends on. See [providers](providers.md#link-a-monitor). A monitor can
also deviate from the organisation's setting for [automatic incidents](incidents-and-maintenance.md#automatic-incidents).

## Web and API

### HTTP

Requests an address and examines the answer.

| Option | Default | Notes |
|---|---|---|
| Method | GET | GET, POST, PUT, PATCH, DELETE, HEAD, OPTIONS |
| Headers, body | none | Body up to 256 KiB |
| Sign-in | none | User name and password, bearer token, or an API key in a header |
| Expected status codes | `200-299` | Single codes and ranges |
| Conditions | none | See below |
| Follow redirects | yes, up to 5 | |
| Final URL starts with | | Finds a page that suddenly leads elsewhere |
| Verify the certificate | yes | |
| Warn before the certificate expires | 14 days | The monitor becomes degraded. Leave it empty for no warning |

**Conditions** test the body, a value in a JSON answer, a header, the status code or the response time. All must hold.
Comparisons are equal, contains, matches a regular expression, exists and greater than, with their opposites. The first 1 MiB
of the answer is read.

A JSON value is named by its path: `status`, `data.items.0.id`. If a name itself contains a dot, write `["a.b"]`.

Headers with credentials and the sign-in are not passed on when a redirect leads to another host.

### Multi-step HTTP

Up to 20 requests in a row, for example: sign in, open the account, sign out. A step can keep a value from the answer, taken
from JSON, a header or the body with a regular expression. Later steps use it as `{{var:NAME}}`. Cookies are kept between
steps.

The check ends at the first step that fails and names it. The timeout applies to all steps together.

### WebSocket

Connects to a `ws://` or `wss://` address. Optionally sends a message and waits for a reply that contains a text.

### TLS certificate

Watches the certificate of any TLS service, not only of websites. The default port is 443.

| Option | Default |
|---|---|
| Degraded before expiry | 14 days |
| Down before expiry | 3 days |
| Verify the certificate chain | yes. Turn it off for certificates of your own authority |
| Server name | the host. Set it if one address serves several certificates |

### Domain expiry

Asks the registry when a domain expires: degraded 30 days before and down 3 days before by default. Use the registered
domain, such as `example.com`, not `www.example.com`. It can also watch the nameservers and fails if they differ from your
list.

The information comes from RDAP, a public service of the registries. Some country domains do not offer it or do not publish
an expiry date. The test tells you. An interval of several hours is enough.

## Network

| Type | Checks | Options |
|---|---|---|
| **Ping** | Whether a host answers | Packets for each check (default 3), and the packet loss above which it is down (default 50 %) |
| **TCP port** | Whether a port accepts connections | Optionally a text to send and a text the reply must contain |
| **UDP** | Whether a service answers a packet | The payload, as text or hexadecimal, and what the reply contains. A service that never answers cannot be checked |
| **DNS** | Whether a name resolves | Record type (A, AAAA, CNAME, MX, NS, TXT, SOA, SRV, CAA, PTR), resolver, and the values that must be there. Optionally, nothing else may be in the answer |

In texts to send, `\r`, `\n`, `\t`, `\0`, `\\` and `\x1F` stand for control characters.

## Databases

Connects to PostgreSQL, MySQL, MariaDB, Redis, Valkey or MongoDB, signs in and optionally runs a query. The whole connection
URL is kept in the vault, because it contains the password.

| Database | Example | What is checked |
|---|---|---|
| PostgreSQL | `postgres://monitor:password@db.example.com:5432/shop` | Sign-in and a query |
| MySQL, MariaDB | `mysql://monitor:password@db.example.com:3306/shop` | Sign-in and a query |
| Redis, Valkey | `redis://:password@cache.example.com:6379` | Sign-in and a command |
| MongoDB | `mongodb://db.example.com:27017` | Only whether the server answers. No sign-in, no query |

**Use an account that can only read.** Queries run in a read-only transaction, but this is a safety net and not a permission.
A MySQL-compatible server that does not know such transactions runs the query anyway.

### Encryption of the connection

**For PostgreSQL and MySQL, certificates are not verified unless you ask for it.** Without an option, the connection is
encrypted if the server offers it and is otherwise plain. Neither case protects against somebody who can redirect the
connection. Over a network you do not control, add an option to the URL:

| PostgreSQL | MySQL, MariaDB | Effect |
|---|---|---|
| *nothing* | *nothing* | Encrypted if possible, not verified |
| `?sslmode=disable` | `?ssl-mode=DISABLED` | Never encrypted |
| `?sslmode=require` | `?ssl-mode=REQUIRED` | Encrypted or failed, but not verified |
| `?sslmode=verify-ca` | `?ssl-mode=VERIFY_CA` | The certificate must come from a trusted authority |
| `?sslmode=verify-full` | `?ssl-mode=VERIFY_IDENTITY` | It must also be made for this host. **Recommended** |

Redis and MongoDB are different. `redis://` and a plain `mongodb://` are not encrypted. `rediss://`, `mongodb://…?tls=true`
and `mongodb+srv://` are encrypted and verified.

## Game servers

Supports Source (Counter-Strike, Garry's Mod, Rust and many others that use the Steam query protocol), Minecraft Java,
Minecraft Bedrock and FiveM. It records the number of players.

With **Fewest players**, the monitor is down when fewer are online. Bots do not count on Source servers.

## On a host, through an agent

These need an [agent](agents.md) on the machine.

| Type | Down when |
|---|---|
| **Docker container** | the container does not run or, if you choose so, its own health check fails. The agent must have [access to Docker](agents.md#docker) |
| **Host resources** | processor, memory, a disk, load or network traffic is above your limit. The form suggests 90 % for processor and memory and 85 % for the disk |
| **Process or service** | fewer processes with this exact name run than required. Without `.exe` on Windows |
| **Script** | the script ends with anything except 0 (up) or 1 (degraded). Only scripts [named in the agent's configuration](agents.md#scripts) can run |

## From plugins

Installed [plugins](plugins.md) add further types. They run on the server.

## Passwords and tokens

Do not worry about where you type them. Credentials entered in a monitor are moved to the
[vault](accounts-and-permissions.md#the-vault) when you save, and are never shown again. To use one that is already there,
press the key button next to the field, or write `{{secret:NAME}}`.

## Private addresses

By default, the server refuses to check addresses that are not public: this machine (`localhost`), private networks such as
`192.168.0.0/16` and `10.0.0.0/8`, and other special ranges. Otherwise, everybody who may create a monitor could explore the
network of the server.

There are three ways to check something private:

| Way | When |
|---|---|
| **Run an [agent](agents.md)** in that network | Best for separate networks. The agent has its own rules |
| **Allow networks for everybody** | An instance administrator names them under Settings, Instance, General, "Except these networks". Then every monitor may reach them |
| **Allow it for single monitors** | An instance administrator turns on "Allow checks of private addresses". Then an administrator of the organisation turns on "Allow private and loopback addresses" in the monitor. From then on, only administrators can change that monitor |

Addresses of cloud metadata services are always blocked, because they hand out credentials. The check looks at the address
behind the name, for each connection and each redirect, so a DNS name does not get around it.

## Everyday actions

- **Check now** runs the check immediately, up to 10 times a minute for each monitor.
- **Pause** stops the checks. If the monitor was down, those who were alerted are told.
- **Duplicate** creates a copy to edit.
- **Delete** also deletes the whole history.

The type of a monitor can be changed later, except from or to a heartbeat.

## Why a check failed

| Reason | Meaning |
|---|---|
| Timeout | No complete answer in time |
| DNS lookup | The name does not exist or cannot be resolved |
| Connection | Refused, interrupted or unreachable |
| TLS | The certificate is not valid, or no encrypted connection was possible |
| Protocol | The other side answered, but not in the expected way |
| Status code | An HTTP status outside the expected ones |
| Assertion | A condition did not hold |
| Threshold | A measured value is beyond the limit |
| Expiry | A certificate or domain expires too soon |
| Missed heartbeat, Job failed | See [heartbeats](heartbeats.md) |
| Blocked by policy | The address or script is [not allowed](#private-addresses) on the server or the agent |
| Checker error | The check itself could not run, for example because a secret is missing |
