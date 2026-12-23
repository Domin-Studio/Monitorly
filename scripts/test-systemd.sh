#!/usr/bin/env bash
# Installs server and agent as services on a disposable machine and checks that they work under the
# restrictions of their units. CI only: it changes the system. Needs root, curl and jq.
set -euo pipefail
bin=${1:?usage: sudo scripts/test-systemd.sh DIRECTORY_WITH_PROGRAMS}
[ -n "${CI:-}${FORCE:-}" ] || { echo "refusing to change this machine outside CI (set FORCE=1)" >&2; exit 1; }
root=$(cd "$(dirname "$0")/.." && pwd)
url=http://127.0.0.1:8080
finish() {
    status=$?
    [ $status = 0 ] || journalctl --no-pager -n 80 -u monitorly -u monitorly-agent
    exit $status
}
trap finish EXIT

useradd --system --user-group --no-create-home --home-dir /var/lib/monitorly --shell /usr/sbin/nologin monitorly
install -m 755 "$bin/monitorly-server" "$bin/monitorly-agent" "$bin/monitorly" /usr/local/bin/
install -d -m 750 -g monitorly /etc/monitorly
printf 'MONITORLY_BIND=127.0.0.1:8080\nMONITORLY_SETUP_TOKEN=systemd-setup-token\n' >/etc/monitorly/server.env
cp "$root/deployment/systemd/monitorly.service" "$root"/deployment/agent/*.service "$root"/deployment/agent/*.timer /etc/systemd/system/
systemd-analyze verify /etc/systemd/system/monitorly*.service
systemctl daemon-reload
systemctl enable --now monitorly
for _ in $(seq 30); do curl -fsS $url/healthz >/dev/null 2>&1 && break; sleep 1; done

jar=$(mktemp)
api() { curl -fsS --fail-with-body -b "$jar" -c "$jar" -X "$1" "$url/api/v1$2" -H 'X-Monitorly-Csrf: 1' -H 'Content-Type: application/json' ${3:+-d "$3"}; }
api POST /setup '{"token":"systemd-setup-token","organisation":"CI","public_url":"http://localhost:8080","allow_private_targets":true,
    "admin":{"email":"ci@example.com","name":"CI","password":"correct horse battery"}}' >/dev/null
for _ in $(seq 30); do curl -fsS $url/readyz >/dev/null 2>&1 && break; sleep 1; done
api POST /auth/login '{"email":"ci@example.com","password":"correct horse battery"}' >/dev/null
org=$(api GET /me | jq -r '.organisations[0].id')
api POST "/orgs/$org/monitors/test" '{"spec":{"type":"ping","host":"127.0.0.1"},"settings":{"allow_private":true}}' | tee /dev/stderr | jq -e '.status == "up"' >/dev/null

created=$(api POST "/orgs/$org/agents" '{"name":"CI","location":"Runner"}')
agent=$(jq -r .agent.id <<<"$created")
useradd --system --user-group --no-create-home --home-dir /var/lib/monitorly-agent --shell /usr/sbin/nologin monitorly-agent
MONITORLY_AGENT_TOKEN=$(jq -r .token <<<"$created") monitorly-agent --config /etc/monitorly/agent.toml init \
    --server $url --allow-process --docker /var/run/docker.sock --insecure-transport
chown root:monitorly-agent /etc/monitorly/agent.toml && chmod 640 /etc/monitorly/agent.toml && chmod 755 /etc/monitorly
usermod -aG docker monitorly-agent
systemctl enable --now monitorly-agent
for _ in $(seq 30); do monitorly-agent healthcheck >/dev/null 2>&1 && break; sleep 1; done
monitorly-agent status

docker run --detach --name ci-target nginx:alpine >/dev/null
check() { # name, spec
    id=$(api POST "/orgs/$org/monitors" "{\"name\":\"$1\",\"spec\":$2,\"settings\":{\"locations\":[\"$agent\"],\"interval_secs\":10,\"retries\":0}}" | jq -r .monitor.id)
    for _ in $(seq 20); do
        m=$(api GET "/orgs/$org/monitors/$id")
        [ "$(jq -r .status <<<"$m")" = pending ] || break
        sleep 1
    done
    jq -c '[.name, .status, .last_message]' <<<"$m"
    jq -e '.status == "up"' <<<"$m" >/dev/null
}
check ping '{"type":"ping","host":"127.0.0.1"}'
check process '{"type":"process","name":"systemd"}'
check system '{"type":"system"}'
check docker '{"type":"docker","container":"ci-target"}'

# A restart keeps the data, and a stop is quick and clean.
systemctl restart monitorly
for _ in $(seq 30); do curl -fsS $url/readyz >/dev/null 2>&1 && break; sleep 1; done
api GET "/orgs/$org/monitors" | jq -e '.data | length == 4' >/dev/null
systemctl stop monitorly
[ "$(systemctl show monitorly -p Result --value)" = success ]
stat -c '%a %n' /var/lib/monitorly/master.key
[ "$(stat -c %a /var/lib/monitorly/master.key)" = 600 ]
echo OK
