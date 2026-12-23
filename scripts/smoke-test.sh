#!/usr/bin/env bash
# Starts a Compose file from nothing, finishes the wizard, creates a monitor, restarts everything and
# checks that the data is still there. Used by CI; needs Docker, curl and jq.
set -euo pipefail
file=${1:?usage: scripts/smoke-test.sh COMPOSE_FILE}
export COMPOSE_PROJECT_NAME=monitorly-smoke MONITORLY_PORT=18099 DATABASE_PASSWORD=smoketest
export MONITORLY_SETUP_TOKEN=smoke-test-setup-token
url=http://127.0.0.1:$MONITORLY_PORT
jar=$(mktemp)

compose() { docker compose -f "$file" "$@"; }
finish() {
    status=$?
    [ $status = 0 ] || compose logs --tail 80
    docker rm -f monitorly-smoke-agent >/dev/null 2>&1 || true
    compose down --volumes --timeout 45
    rm -f "$jar"
    exit $status
}
trap finish EXIT

ready() {
    for _ in $(seq 90); do
        if curl -fsS "$url$1" >/dev/null 2>&1; then return 0; fi
        sleep 1
    done
    echo "$url$1 does not answer" >&2
    return 1
}
api() { # method path [json]
    curl -fsS --fail-with-body -b "$jar" -c "$jar" -X "$1" "$url/api/v1$2" \
        -H 'X-Monitorly-Csrf: 1' -H 'Content-Type: application/json' ${3:+-d "$3"}
}

compose up --detach --no-build
ready /healthz
api POST /setup '{"token":"smoke-test-setup-token","organisation":"Smoke","public_url":"http://localhost:18099",
    "admin":{"email":"smoke@example.com","name":"Smoke","password":"correct horse battery"},"allow_private_targets":true}' >/dev/null
ready /readyz
api POST /auth/login '{"email":"smoke@example.com","password":"correct horse battery"}' >/dev/null
org=$(api GET /me | jq -r '.organisations[0].id')

# The dashboard is part of the image.
curl -fsS "$url/" | grep -q '<script'
# The server can reach the internet with verified TLS, and ping works without privileges.
api POST "/orgs/$org/monitors/test" '{"spec":{"type":"http","url":"https://github.com"},"settings":{"timeout_ms":15000}}' \
    | tee /dev/stderr | jq -e '.status == "up"' >/dev/null
api POST "/orgs/$org/monitors/test" '{"spec":{"type":"ping","host":"127.0.0.1"},"settings":{"allow_private":true}}' \
    | tee /dev/stderr | jq -e '.status == "up"' >/dev/null

id=$(api POST "/orgs/$org/monitors" '{"name":"Itself","spec":{"type":"http","url":"http://127.0.0.1:8080/healthz"},
    "settings":{"interval_secs":10,"allow_private":true}}' | jq -r .monitor.id)

# An agent in its own container, on the host network.
token=$(api POST "/orgs/$org/agents" '{"name":"Smoke","location":"CI"}' | jq -r .token)
docker run --detach --name monitorly-smoke-agent --network host --read-only --cap-drop ALL \
    -e MONITORLY_AGENT_SERVER="$url" -e MONITORLY_AGENT_TOKEN="$token" ghcr.io/domin-studio/monitorly-agent:latest >/dev/null
online=
for _ in $(seq 30); do
    if api GET "/orgs/$org/agents" | jq -e '.data[0].online' >/dev/null; then online=yes; break; fi
    sleep 1
done
[ -n "$online" ] || { docker logs monitorly-smoke-agent; exit 1; }

compose down --timeout 45
compose up --detach --no-build
ready /readyz
api GET "/orgs/$org/monitors/$id" | jq -e '.name == "Itself" and .status == "up"' >/dev/null
echo "OK: $file"
