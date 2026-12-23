# Installation

Monitorly is one program. It contains the dashboard, the API, the scheduler and the status pages, and stores everything in
one database. Without further choices this is a single SQLite file, so there is nothing else to install.

| You have | Use |
|---|---|
| Docker | [Docker Compose](#docker-compose). The shortest way |
| A Linux server without Docker | [A systemd service](#linux-with-systemd) |
| Windows | [The installer script](#windows) |
| Another system, or changes of your own | [Building from source](#from-source) |

Afterwards, finish the [setup in the browser](#finish-the-setup) and add [HTTPS](#https) before other people use it.

To check services from another place or to watch a host, install an [agent](agents.md) there. The agent is a separate,
optional program.

## Docker Compose

You need Docker with Compose 2.

```sh
git clone https://github.com/Domin-Studio/Monitorly
cd Monitorly
docker compose up -d
docker compose logs monitorly
```

The log contains the address and the setup token. Open `http://localhost:8080` and continue with
[the setup](#finish-the-setup).

You do not need the whole repository: the file `docker-compose.yml` alone is enough. If the image cannot be downloaded,
Compose builds it from the source instead, which needs the repository and some time.

Settings go into a file named `.env` in the same directory as the Compose file:

```sh
MONITORLY_PUBLIC_URL=https://monitor.example.com
MONITORLY_PORT=8080
```

Compose passes on only the variables that the file names. To use another one from [configuration.md](configuration.md), add
it under `environment:`.

**What is kept.** The volume `monitorly-data` holds the database and `master.key`, the key that encrypts stored passwords.
`docker compose down` keeps the volume, `docker compose down --volumes` deletes it. Make
[backups](databases-and-backups.md#back-up).

### With another database, or with HTTPS

The files are in [deployment/docker](../deployment/docker). Each one is complete and used on its own.

| File | Contents |
|---|---|
| [compose.postgres.yml](../deployment/docker/compose.postgres.yml) | Monitorly and PostgreSQL |
| [compose.mysql.yml](../deployment/docker/compose.mysql.yml) | Monitorly and MySQL. A comment at the top explains the change to MariaDB |
| [compose.caddy.yml](../deployment/docker/compose.caddy.yml) | Monitorly with SQLite behind Caddy, which obtains certificates by itself. Needs [Caddyfile](../deployment/docker/Caddyfile) next to it |
| [compose.agent.yml](../deployment/docker/compose.agent.yml) | Only the agent, for another machine |

PostgreSQL and MySQL need a password. It becomes part of an address, so use only letters and digits:

```sh
cd deployment/docker
echo "DATABASE_PASSWORD=$(openssl rand -hex 24)" >> .env
docker compose -f compose.postgres.yml up -d
```

### The image

`ghcr.io/domin-studio/monitorly` exists for x86-64 and ARM64. The tag `latest` is the newest release, `1.2` the newest of
that series and `1.2.3` one exact version. Pre-releases have only their full version as a tag.

The container runs as an unprivileged user (number 65532), contains no shell, and works with a read-only file system. Only
`/data` must be writable. If you replace the volume by a directory of the host, give it to that user:
`sudo chown 65532:65532 /srv/monitorly`.

Without Compose:

```sh
docker run -d --name monitorly -p 8080:8080 -v monitorly-data:/data --restart unless-stopped \
  --stop-timeout 40 ghcr.io/domin-studio/monitorly:latest
```

## Linux with systemd

There is no installer script for the server. The steps below take a few minutes; run them as root. They work with every
distribution that uses systemd, on x86-64 and ARM64.

1. Download the program and check it. Use `aarch64` instead of `x86_64` on ARM64:

   ```sh
   base=https://github.com/Domin-Studio/Monitorly/releases/latest/download
   curl -fLO $base/monitorly-server-x86_64-unknown-linux-musl
   curl -fLO $base/SHA256SUMS
   sha256sum --ignore-missing -c SHA256SUMS
   ```

   The last line must say `OK`. This finds a damaged download. To find out whether the file really comes from the project,
   also [check the signature](#check-a-download).

2. Install the program and create a user for it:

   ```sh
   install -m 755 monitorly-server-x86_64-unknown-linux-musl /usr/local/bin/monitorly-server
   useradd --system --user-group --no-create-home --home-dir /var/lib/monitorly --shell /usr/sbin/nologin monitorly
   ```

3. Write the settings. This example accepts connections from the same machine only, for a reverse proxy:

   ```sh
   install -d -m 750 -g monitorly /etc/monitorly
   cat > /etc/monitorly/server.env <<'END'
   MONITORLY_DATA_DIR=/var/lib/monitorly
   MONITORLY_BIND=127.0.0.1:8080
   MONITORLY_PUBLIC_URL=https://monitor.example.com
   MONITORLY_TRUSTED_PROXIES=127.0.0.1
   END
   chown root:monitorly /etc/monitorly/server.env
   chmod 640 /etc/monitorly/server.env
   ```

   Without a proxy, use `MONITORLY_BIND=0.0.0.0:8080` and leave out the last line.

4. Install the service and start it:

   ```sh
   curl -fL -o /etc/systemd/system/monitorly.service \
     https://raw.githubusercontent.com/Domin-Studio/Monitorly/main/deployment/systemd/monitorly.service
   systemctl daemon-reload
   systemctl enable --now monitorly
   journalctl -u monitorly
   ```

The journal shows the setup token. Data is in `/var/lib/monitorly`. The service can write nowhere else and has two extra
rights: sending pings and using ports below 1024.

To remove Monitorly, run `systemctl disable --now monitorly`, then delete the service file, the program, `/etc/monitorly` and
`/var/lib/monitorly`. The last one is your data.

## Windows

You need 64-bit Windows on an x86-64 processor. Open PowerShell **as administrator**:

```powershell
Invoke-WebRequest https://raw.githubusercontent.com/Domin-Studio/Monitorly/main/deployment/windows/install-server.ps1 -OutFile install-server.ps1
powershell -ExecutionPolicy Bypass -File .\install-server.ps1
```

At the end the script prints the address and the setup token. Monitorly runs as a scheduled task named `Monitorly Server`,
which starts with the computer and uses the restricted account `LOCAL SERVICE`.

By default only this computer can open the dashboard. To let others in your network use it, install it like this and allow
the port in the Windows firewall:

```powershell
powershell -ExecutionPolicy Bypass -File .\install-server.ps1 -PublicUrl http://monitor.example.lan:8080 -Bind 0.0.0.0:8080
New-NetFirewallRule -DisplayName Monitorly -Direction Inbound -Protocol TCP -LocalPort 8080 -Action Allow
```

| Option | Meaning |
|---|---|
| `-PublicUrl` | Address people open in the browser. Default `http://localhost:8080` |
| `-Bind` | Address and port to listen on. Default `127.0.0.1:8080` |
| `-Version` | Install this version instead of the newest |
| `-Program` | Install this file instead of downloading one |
| `-Uninstall` | Remove the program and the task. Data and settings stay |

`-PublicUrl` and `-Bind` count only for the first installation. After that, change the settings file.

| What | Where |
|---|---|
| Program | `C:\Program Files\Monitorly Server\monitorly-server.exe` |
| Settings | `C:\ProgramData\Monitorly Server\server.env` |
| Data, with `master.key` | `C:\ProgramData\Monitorly Server` |
| Log | `C:\ProgramData\Monitorly Server\server.log` |

After a change of the settings, restart the task:

```powershell
Stop-ScheduledTask 'Monitorly Server'; Start-ScheduledTask 'Monitorly Server'
```

The script compares the checksum of the download, but it does not check the signature, because Windows PowerShell cannot
verify this kind. If that matters to you, [check the download yourself](#check-a-download) and pass the file with `-Program`.

## From source

You need Rust 1.100 or newer, Node.js 26 and pnpm. The dashboard comes first, because it is built into the server:

```sh
git clone https://github.com/Domin-Studio/Monitorly
cd Monitorly/apps/dashboard
pnpm install --frozen-lockfile
pnpm build
cd ../..
cargo build --locked --release -p monitorly-server
./target/release/monitorly-server
```

Without the dashboard, the server still builds and runs, but shows only a notice in the browser. By default the data goes to
`./data`, in the directory where you start the program.

To build the container image instead: `docker build -t monitorly .`

## Finish the setup

Open the address of your server. As long as there is no administrator, it leads to the setup.

1. **Setup token.** Copy it from the log. It proves that you control the server, so nobody else can claim a new installation
   before you. After a restart there is a new one.
2. **Administrator and organisation.** The first account owns the first organisation and also administers the whole server.
   The password needs at least 10 characters.
3. **Database.** SQLite is suggested. This choice cannot be changed here later, only by
   [moving the data](databases-and-backups.md#move-to-another-database). If `DATABASE_URL` is set, the step only tells you
   so.
4. **Public URL.** The address other people and your jobs use. It appears in messages, invitations and heartbeat commands.
   Include the port unless it is 80 or 443.
5. **Email.** Optional. Without it there are no email alerts, password resets, email confirmations or status page
   subscribers. Send a test before you go on.
6. **Access and network.** Who can create an account, and whether monitors may reach private addresses. If you want to check
   machines in your own network from the server, turn this on. See [private addresses](monitors.md#private-addresses).

The server continues without a restart. Everything except the database can be changed later in the dashboard.

The setup page exists only until the first administrator has been created. Until then, every other part of the API answers
with status 503.

**A token of your own.** For an unattended installation, set `MONITORLY_SETUP_TOKEN` to at least 16 characters. It is ignored
after the setup, and you can remove it. The routes used by the setup page are in the [API reference](openapi.yaml).

## HTTPS

Use HTTPS as soon as Monitorly is reachable from other machines. Without it, passwords and tokens can be read on the way.

Whichever way you choose, set the **public address** to the `https://` address, in the setup or later under **Settings,
Instance, General**. It decides whether cookies are marked as secure.

### Caddy

Caddy obtains and renews certificates by itself. With Docker:

```sh
cd deployment/docker
echo "MONITORLY_DOMAIN=monitor.example.com" >> .env
docker compose -f compose.caddy.yml up -d
```

The domain must point to this machine, and ports 80 and 443 must be reachable from the internet. This is also the simplest
way to have [status pages on their own domains](status-pages.md#your-own-domain): Caddy asks Monitorly which domains are
allowed and obtains certificates for them when the first visitor comes.

Without Docker, this `Caddyfile` does the same:

```caddyfile
{
	on_demand_tls {
		ask http://127.0.0.1:8080/api/v1/tls/ask
	}
}

monitor.example.com {
	reverse_proxy 127.0.0.1:8080
}

https:// {
	tls {
		on_demand
	}
	reverse_proxy 127.0.0.1:8080
}
```

If you do not need other domains for status pages, only the middle part is necessary. In both cases, set
`MONITORLY_TRUSTED_PROXIES=127.0.0.1`. The Compose file does this already.

### nginx

```nginx
map $http_upgrade $connection_upgrade {
    default upgrade;
    ''      close;
}

server {
    listen 443 ssl;
    server_name monitor.example.com;
    ssl_certificate     /etc/ssl/monitor.example.com.pem;
    ssl_certificate_key /etc/ssl/monitor.example.com.key;

    # Plugins can have up to 16 MiB. The default of nginx is 1 MiB.
    client_max_body_size 20m;

    location / {
        proxy_pass http://127.0.0.1:8080;
        proxy_http_version 1.1;
        proxy_set_header Host $host;
        proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
        proxy_set_header Upgrade $http_upgrade;
        proxy_set_header Connection $connection_upgrade;
        proxy_read_timeout 120s;
    }
}
```

### Any other proxy

It must do three things:

- **Pass on WebSocket connections**, that is the headers `Upgrade` and `Connection`. The dashboard receives live updates this
  way, and agents connect this way.
- **Keep the `Host` header.** Status pages on their own domains are recognised by it.
- **Add the address of the visitor** to `X-Forwarded-For`.

### Trusted proxies

Monitorly believes `X-Forwarded-For` only when the request comes from an address you name in `MONITORLY_TRUSTED_PROXIES`:

```sh
MONITORLY_TRUSTED_PROXIES=127.0.0.1,172.16.0.0/12
```

If you leave this out behind a proxy, all visitors seem to have the address of the proxy. They then share one limit for
sign-in attempts, and the audit log shows the wrong address. Name only your own proxies: anybody else on the list could
pretend to have any address.

When Monitorly runs in Docker and the proxy on the host, requests come from the gateway of the Docker network, which is
usually within `172.16.0.0/12`.

### Without a proxy

Monitorly can serve HTTPS itself:

```sh
MONITORLY_BIND=0.0.0.0:443
MONITORLY_TLS_CERT=/etc/monitorly/tls.crt
MONITORLY_TLS_KEY=/etc/monitorly/tls.key
```

Both files are in PEM format, and the certificate file contains the intermediate certificates too. The user `monitorly` must
be able to read them. When the files are replaced, the new certificate is used within a minute, without a restart.

Monitorly does not obtain certificates itself, does not redirect from `http://`, and uses this one certificate for every
name.

## Check a download

Every release contains `SHA256SUMS`, the checksums of all files, and `SHA256SUMS.sig`, a signature of that list. The matching
public key is in the repository as [apps/agent/release-key.pub](../apps/agent/release-key.pub). You need OpenSSL 3:

```sh
base=https://github.com/Domin-Studio/Monitorly/releases/latest/download
curl -fLO $base/SHA256SUMS
curl -fLO $base/SHA256SUMS.sig
curl -fLO https://raw.githubusercontent.com/Domin-Studio/Monitorly/main/apps/agent/release-key.pub

{ printf '\x30\x2a\x30\x05\x06\x03\x2b\x65\x70\x03\x21\x00'; openssl base64 -d -A < release-key.pub; } > release-key.der
openssl base64 -d -A < SHA256SUMS.sig > SHA256SUMS.bin
openssl pkeyutl -verify -pubin -keyform DER -inkey release-key.der -rawin -in SHA256SUMS -sigfile SHA256SUMS.bin
sha256sum --ignore-missing -c SHA256SUMS
```

The third command must print `Signature Verified Successfully` and the last one `OK` for your file. The odd-looking bytes are
the fixed beginning of every key of this kind.

The key is worth most when you did not fetch it together with the file. Keep a copy of the first one and compare.

Releases also carry a statement by GitHub about how they were built. With the GitHub command line client:

```sh
gh attestation verify monitorly-server-x86_64-unknown-linux-musl --repo Domin-Studio/Monitorly
```

What is checked automatically:

| | Checksum | Signature |
|---|---|---|
| Server on Windows, `install-server.ps1` | yes | no |
| Agent on Windows, `install-agent.ps1` | yes | no |
| Agent on Linux, `install-agent.sh` | yes | yes, if OpenSSL 3 is available |
| Updates of an agent | yes | yes |

## Next steps

- [Create monitors](monitors.md) and [heartbeats for your jobs](heartbeats.md).
- [Set up notifications](notifications.md). No alerts are sent before there is a channel and a rule.
- [Make backups](databases-and-backups.md#back-up), including the master key.
- [Invite others](accounts-and-permissions.md).
