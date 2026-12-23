#!/bin/sh
# Installs the Monitorly agent as a systemd service. See docs/agents.md.
#
#   curl -fsSL https://raw.githubusercontent.com/Domin-Studio/Monitorly/main/deployment/agent/install-agent.sh -o install-agent.sh
#   sudo sh install-agent.sh --server https://monitorly.example.com
#
# Running it again upgrades the program and keeps the configuration.
set -eu

REPO=https://github.com/Domin-Studio/Monitorly
# Public release key, the same as apps/agent/release-key.pub.
RELEASE_KEY="GKdrzYHGuO3ApiOYcGwDuBYEfw4dBfKky6qI0vAifnU="

BIN=/usr/local/bin/monitorly-agent
CONFIG_DIR=/etc/monitorly
CONFIG=$CONFIG_DIR/agent.toml
STATE_DIR=/var/lib/monitorly-agent
UNIT_DIR=/etc/systemd/system
SERVICE_USER=monitorly-agent

say() { printf '%s\n' "$*"; }
warn() { printf 'warning: %s\n' "$*" >&2; }
die() { printf 'error: %s\n' "$*" >&2; exit 1; }
has() { command -v "$1" >/dev/null 2>&1; }

usage() {
    cat <<'EOF'
Usage: sudo sh install-agent.sh --server URL [options]

  --server URL           Address of the Monitorly server
  --token-file FILE      Read the agent token from a file. Without it, the token is taken from
                         MONITORLY_AGENT_TOKEN or asked for
  --version X.Y.Z        Install this version instead of the newest
  --allow-process        Allow checks that look for a running process
  --docker               Allow container checks. This gives the agent access to the Docker socket,
                         which is equivalent to root
  --insecure-transport   Accept http:// to a server on a trusted network
  --auto-update          Install new signed releases automatically, once a day
  --uninstall            Remove the agent but keep its configuration
  --purge                With --uninstall: also remove configuration, state and user
EOF
}

fetch() { # url file
    if has curl; then
        curl -fsSL --proto '=https' --retry 3 -o "$2" "$1" || die "could not download $1"
    elif has wget; then
        wget -q -O "$2" "$1" || die "could not download $1"
    else
        die "curl or wget is required"
    fi
}

# An Ed25519 public key in PEM form is a fixed 12-byte header followed by the 32-byte key.
verify_signature() { # directory
    if [ -z "$RELEASE_KEY" ]; then
        warn "this script contains no release key, so only the checksum is verified"
        return 0
    fi
    if ! has openssl || ! openssl pkeyutl -help 2>&1 | grep -q rawin; then
        warn "OpenSSL 3 is not available, so only the checksum is verified"
        return 0
    fi
    printf -- '-----BEGIN PUBLIC KEY-----\nMCowBQYDK2VwAyEA%s\n-----END PUBLIC KEY-----\n' "$RELEASE_KEY" >"$1/key.pem"
    openssl base64 -d -A -in "$1/SHA256SUMS.sig" -out "$1/sig.bin" || die "the signature file is damaged"
    openssl pkeyutl -verify -pubin -inkey "$1/key.pem" -rawin -in "$1/SHA256SUMS" -sigfile "$1/sig.bin" \
        >/dev/null 2>&1 || die "the signature of the release is not valid; nothing was installed"
    say "Signature verified"
}

download() { # directory, version or empty
    case "$(uname -m)" in
        x86_64 | amd64) arch=x86_64 ;;
        aarch64 | arm64) arch=aarch64 ;;
        *) die "there is no release for $(uname -m); build the agent from source, see docs/agents.md" ;;
    esac
    asset=monitorly-agent-$arch-unknown-linux-musl
    if [ -n "$2" ]; then base=$REPO/releases/download/v${2#v}; else base=$REPO/releases/latest/download; fi
    say "Downloading $asset"
    fetch "$base/SHA256SUMS" "$1/SHA256SUMS"
    fetch "$base/SHA256SUMS.sig" "$1/SHA256SUMS.sig"
    fetch "$base/$asset" "$1/$asset"
    verify_signature "$1"
    want=$(awk -v f="$asset" '$2 == f || $2 == "*" f { print $1; exit }' "$1/SHA256SUMS")
    [ -n "$want" ] || die "SHA256SUMS does not list $asset"
    have=$(sha256sum "$1/$asset" | awk '{ print $1 }')
    [ "$want" = "$have" ] || die "the checksum of $asset is wrong; nothing was installed"
    say "Checksum verified"
    chmod 755 "$1/$asset"
    "$1/$asset" --version >/dev/null || die "the downloaded program does not start on this system"
}

write_units() {
    cat >"$UNIT_DIR/monitorly-agent.service" <<'EOF'
[Unit]
Description=Monitorly agent
Documentation=https://github.com/Domin-Studio/Monitorly/blob/main/docs/agents.md
Wants=network-online.target
After=network-online.target

[Service]
User=monitorly-agent
Group=monitorly-agent
ExecStart=/usr/local/bin/monitorly-agent run
Restart=always
RestartSec=5
StateDirectory=monitorly-agent
TimeoutStopSec=20

# Ping needs raw sockets on some distributions. Nothing else is granted.
AmbientCapabilities=CAP_NET_RAW
CapabilityBoundingSet=CAP_NET_RAW

NoNewPrivileges=true
ProtectSystem=strict
ProtectHome=read-only
PrivateTmp=true
PrivateDevices=true
ProtectClock=true
ProtectControlGroups=true
ProtectHostname=true
ProtectKernelLogs=true
ProtectKernelModules=true
ProtectKernelTunables=true
RestrictAddressFamilies=AF_INET AF_INET6 AF_UNIX AF_NETLINK
RestrictNamespaces=true
RestrictRealtime=true
RestrictSUIDSGID=true
LockPersonality=true
MemoryDenyWriteExecute=true
SystemCallArchitectures=native
UMask=0022
MemoryMax=512M

[Install]
WantedBy=multi-user.target
EOF
    cat >"$UNIT_DIR/monitorly-agent-update.service" <<'EOF'
[Unit]
Description=Install a new Monitorly agent release
Documentation=https://github.com/Domin-Studio/Monitorly/blob/main/docs/agents.md
Wants=network-online.target
After=network-online.target

[Service]
Type=oneshot
# Skips the rest unless auto_update = true and a newer release exists.
ExecCondition=/usr/local/bin/monitorly-agent update --check --unattended
ExecStart=/usr/local/bin/monitorly-agent update --unattended
ExecStartPost=/usr/bin/env systemctl try-restart monitorly-agent.service

NoNewPrivileges=true
ProtectSystem=strict
ReadWritePaths=/usr/local/bin
ProtectHome=true
PrivateTmp=true
EOF
    cat >"$UNIT_DIR/monitorly-agent-update.timer" <<'EOF'
[Unit]
Description=Check daily for a new Monitorly agent release

[Timer]
OnCalendar=daily
RandomizedDelaySec=6h
Persistent=true

[Install]
WantedBy=timers.target
EOF
}

uninstall() { # purge
    if has systemctl; then
        systemctl disable --now monitorly-agent-update.timer monitorly-agent.service >/dev/null 2>&1 || true
    fi
    rm -f "$UNIT_DIR/monitorly-agent.service" "$UNIT_DIR/monitorly-agent-update.service" \
        "$UNIT_DIR/monitorly-agent-update.timer" "$BIN" "$BIN.old"
    if has systemctl; then systemctl daemon-reload || true; fi
    if [ "$1" = yes ]; then
        rm -f "$CONFIG"
        rmdir "$CONFIG_DIR" 2>/dev/null || true
        rm -rf "$STATE_DIR"
        userdel "$SERVICE_USER" 2>/dev/null || true
        say "Removed the agent, its configuration and its user"
    else
        say "Removed the agent. Its configuration is still in $CONFIG_DIR"
    fi
}

ask_token() {
    [ -z "${MONITORLY_AGENT_TOKEN:-}" ] || return 0
    [ -r /dev/tty ] || die "no token; set MONITORLY_AGENT_TOKEN or use --token-file"
    printf 'Agent token (starts with mag_): ' >/dev/tty
    trap 'stty echo </dev/tty; exit 1' INT TERM
    stty -echo </dev/tty
    read -r MONITORLY_AGENT_TOKEN </dev/tty || true
    stty echo </dev/tty
    trap - INT TERM
    printf '\n' >/dev/tty
}

main() {
    server="" token_file="" version="" process="" docker="" insecure="" auto="" remove="" purge=no
    while [ $# -gt 0 ]; do
        case "$1" in
            --server) [ $# -ge 2 ] || die "--server needs a value"; server=$2; shift ;;
            --token-file) [ $# -ge 2 ] || die "--token-file needs a value"; token_file=$2; shift ;;
            --version) [ $# -ge 2 ] || die "--version needs a value"; version=$2; shift ;;
            --allow-process) process=yes ;;
            --docker) docker=yes ;;
            --insecure-transport) insecure=yes ;;
            --auto-update) auto=yes ;;
            --uninstall) remove=yes ;;
            --purge) purge=yes ;;
            -h | --help) usage; exit 0 ;;
            *) usage >&2; die "unknown option: $1" ;;
        esac
        shift
    done
    [ "$(uname -s)" = Linux ] || die "this script supports Linux; see docs/agents.md for other systems"
    [ "$(id -u)" = 0 ] || die "run this script as root, for example with sudo"
    if [ -n "$remove" ]; then uninstall "$purge"; exit 0; fi
    if [ ! -e "$CONFIG" ]; then
        [ -n "$server" ] || { usage >&2; die "--server is required"; }
        if [ -n "$token_file" ]; then MONITORLY_AGENT_TOKEN=$(cat "$token_file"); fi
        ask_token
    fi

    tmp=$(mktemp -d)
    trap 'rm -rf "$tmp"' EXIT
    download "$tmp" "$version"

    if ! id "$SERVICE_USER" >/dev/null 2>&1; then
        nologin=$(command -v nologin || echo /bin/false)
        useradd --system --user-group --no-create-home --home-dir "$STATE_DIR" --shell "$nologin" "$SERVICE_USER"
    fi
    # Renamed into place: a running program cannot be overwritten.
    install -m 755 "$tmp/$asset" "$BIN.new"
    mv -f "$BIN.new" "$BIN"

    install -d -m 750 -g "$SERVICE_USER" "$CONFIG_DIR"
    if [ -e "$CONFIG" ]; then
        say "Keeping the existing $CONFIG; edit that file to change settings"
    else
        # The token goes through the environment, because arguments are visible to every user.
        MONITORLY_AGENT_TOKEN=$MONITORLY_AGENT_TOKEN "$BIN" --config "$CONFIG" init --server "$server" \
            ${process:+--allow-process} ${docker:+--docker /var/run/docker.sock} ${insecure:+--insecure-transport} >/dev/null
        [ -z "$auto" ] || sed -i 's/^auto_update = false$/auto_update = true/' "$CONFIG"
        chown "root:$SERVICE_USER" "$CONFIG"
        chmod 640 "$CONFIG"
        say "Wrote $CONFIG"
    fi
    if [ -n "$docker" ]; then
        if getent group docker >/dev/null 2>&1; then
            usermod -aG docker "$SERVICE_USER"
        else
            warn "there is no docker group; give $SERVICE_USER access to the Docker socket yourself"
        fi
    fi

    if ! has systemctl || [ ! -d /run/systemd/system ]; then
        say "systemd is not running here. Start the agent yourself as $SERVICE_USER: $BIN run"
        exit 0
    fi
    write_units
    systemctl daemon-reload
    systemctl enable monitorly-agent.service >/dev/null 2>&1
    systemctl restart monitorly-agent.service
    if grep -q '^auto_update = true' "$CONFIG"; then
        systemctl enable --now monitorly-agent-update.timer >/dev/null 2>&1
    fi

    n=0
    while [ $n -lt 20 ]; do
        if "$BIN" healthcheck >/dev/null 2>&1; then
            say "The agent is running and connected"
            exit 0
        fi
        n=$((n + 1))
        sleep 1
    done
    warn "the agent is installed but not connected yet"
    "$BIN" status || true
    say "Look at its log with: journalctl -u monitorly-agent"
}

# Last line, so that an incomplete download does nothing.
main "$@"
