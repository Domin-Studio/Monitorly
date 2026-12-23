# API guide

Everything the dashboard does goes through the HTTP API of your Monitorly server, and you can use the same API. This page explains
the rules that apply to all requests and shows the most common tasks. [openapi.yaml](openapi.yaml) describes every route, field and
limit. Runnable programs in several languages are in [examples/api](../examples/api).

To report the result of a job, you need only one request and no API token: see [heartbeats.md](heartbeats.md). For work in a
terminal or a CI pipeline, the [command line client](cli.md) may be all you need.

## Create a token

1. In the dashboard, open the settings of the organisation and create an API token.
2. Give it a name that tells where it is used, only the scopes it needs, and an expiry date if it is temporary.
3. Copy the token. It starts with `mly_` and is shown once.

A token acts for the person who created it, in one organisation. It never has more rights than that person: when their role is
reduced, the token loses the same rights, and when they leave the organisation, the token is deleted.

Send the token with every request:

```sh
export MONITORLY_URL=https://monitor.example.com
export MONITORLY_TOKEN=mly_...

curl -H "Authorization: Bearer $MONITORLY_TOKEN" "$MONITORLY_URL/api/v1/me"
```

The answer contains the user and the organisation of the token. Its `id` is part of most addresses:

```sh
export ORG=org_...
```

Keep tokens out of source code and out of browsers. The API does not send CORS headers, so scripts on other websites cannot use it.
The only exception is the public status summary, `/status/{slug}/summary.json`.

### Sessions

The dashboard uses a cookie instead of a token. `POST /api/v1/auth/login` sets the cookie `monitorly_session`; every later request
except GET and HEAD must also have the header `X-Monitorly-Csrf` with any value. A few operations accept only a session, never a
token: the account itself, API tokens, creating and deleting organisations, revealing secrets, plugins, and the administration of
the instance. For everything else, use a token.

## Scopes

A request needs one scope, which the reference names. A `write` scope does not include reading, so most programs need both.

| Scope | Lowest role | Covers |
|---|---|---|
| `monitors:read`, `monitors:write` | viewer, editor | Monitors, groups, results, overview, events, live updates |
| `incidents:read`, `incidents:write` | viewer, editor | Incidents and maintenance |
| `status_pages:read`, `status_pages:write` | viewer, editor | Status pages, images, subscribers |
| `notifications:read`, `notifications:write` | viewer, editor | Channels, rules, deliveries |
| `automations:read`, `automations:write` | viewer, editor | Automations and their runs |
| `providers:read`, `providers:write` | viewer, editor | Status of third parties |
| `analytics:read` | viewer | Analytics and exports |
| `plugins:read` | viewer | Data that plugins offer |
| `agents:read`, `agents:write` | viewer, admin | Agents and host metrics |
| `secrets:read`, `secrets:write` | admin | The vault. Values are never returned to a token |
| `members:read`, `members:write` | admin | Members and invitations |
| `audit:read` | admin | Audit log |
| `org:write` | admin | Name and settings of the organisation |

Without the scope the answer is 403. An organisation the token does not belong to gives 404, as if it did not exist.

## Requests and answers

- Send JSON in UTF-8 with `Content-Type: application/json`. A body can have 3 MiB.
- Times are Unix time in milliseconds. Durations carry their unit in the name: `interval_secs`, `latency_ms`.
- Identifiers such as `mon_...` are opaque strings. Do not take them apart.
- PATCH changes only the fields you send. `null` clears a field that can be empty.
- Creating something answers 201 with the new object, deleting answers 204 without a body. 202 means that the work happens in the
  background.
- Passwords and tokens you store are never returned. Where one is set, you get `••••••••`. Send that text back to keep the value.
- New versions can add fields to answers. Ignore fields you do not know.

## Lists and pages

Every list has the same form:

```json
{ "data": [], "next_cursor": null }
```

Long lists accept `limit` (default 50, at most 200) and `cursor`. To read the next page, repeat the request with `cursor` set to
`next_cursor`, until it is `null`:

```sh
cursor=
while :; do
  page=$(curl -sSf -G -H "Authorization: Bearer $MONITORLY_TOKEN" \
    -d limit=200 ${cursor:+--data-urlencode "cursor=$cursor"} \
    "$MONITORLY_URL/api/v1/orgs/$ORG/monitors")
  echo "$page" | jq -r '.data[] | "\(.status)\t\(.name)"'
  cursor=$(echo "$page" | jq -r '.next_cursor // empty')
  [ -n "$cursor" ] || break
done
```

A cursor is not a page number: entries that appear while you read do not shift the pages. Short lists, such as channels or agents,
are always complete.

## Errors

An error has a status of 400 or more and this body:

```json
{
  "error": {
    "code": "validation_failed",
    "message": "interval_secs: must be between 10 and 604800",
    "fields": { "interval_secs": "must be between 10 and 604800" }
  }
}
```

Decide by `code`; `message` is meant for people and can change. `fields` is there only when single fields are to blame.

| Status | `code` | Meaning |
|---|---|---|
| 400 | `bad_request` | Not valid JSON, a missing field or `Content-Type`, or a wrong type |
| 401 | `unauthenticated` | The token is missing, wrong or expired |
| 403 | `forbidden` | The scope or the role is not sufficient |
| 404 | `not_found` | Does not exist, or is not visible to you |
| 405 | `method_not_allowed` | The address exists, but not with this method |
| 409 | `conflict` | Does not fit the current state, for example because something is still in use |
| 413 | `payload_too_large` | The body is too large |
| 422 | `validation_failed` | A value is not allowed |
| 429 | `rate_limited` | Too many requests |
| 500 | `internal` | A fault in the server; its log has the details |
| 503 | `unavailable` | Something the server needs does not answer, or its setup is not finished |

A failed check is not an error of the API: testing a monitor or a channel answers 200 and tells in the body what went wrong.
A proxy in front of the server can answer with its own errors, so be prepared for bodies that are not JSON.

## Rate limits

A token can send 600 requests a minute. Actions that cause work elsewhere have lower limits of their own, among them:

| Action | Limit |
|---|---|
| Check a monitor now | 10 a minute for one monitor |
| Test unsaved check settings | 30 a minute for one organisation |
| Test a channel | 15 a minute for one organisation |
| Export data | 20 in five minutes for one organisation |
| Run an automation | 10 a minute for one automation |
| Heartbeats | 120 a minute for one monitor |

Above a limit the answer is 429 with the header `Retry-After`, the number of seconds to wait. The allowance refills steadily, so a
short burst is fine. After a 503 or a lost connection, wait a little longer before each new attempt. Be careful when you repeat a
POST without having seen an answer: the object may exist already.

If you want to know about changes at once, do not poll. Use a webhook channel, an automation, or the WebSocket
`/api/v1/live?org=...`.

## Examples

The following commands use `curl` and [jq](https://jqlang.org). To shorten them, define:

```sh
api() { # api METHOD PATH [JSON]
  curl -sS --fail-with-body -X "$1" -H "Authorization: Bearer $MONITORLY_TOKEN" \
    ${3:+-H "Content-Type: application/json" --data "$3"} "$MONITORLY_URL/api/v1/orgs/$ORG$2"
}
```

### Create a monitor

Needs `monitors:write`.

```sh
MONITOR=$(api POST /monitors '{
  "name": "Web shop",
  "tags": ["production"],
  "spec": {
    "type": "http",
    "url": "https://shop.example.com",
    "assertions": [{ "source": "body", "op": "contains", "value": "Add to cart" }]
  },
  "settings": { "interval_secs": 60, "failure_threshold": 2 }
}' | jq -r .monitor.id)
```

`spec` says what to check; its fields depend on `type`. `settings` says how often, from where and when to raise an alarm. Everything
except `name` and `spec` has a default. The first check runs at once.

To try a check without saving it, send `spec` to `/monitors/test`:

```sh
api POST /monitors/test '{ "spec": { "type": "tcp", "host": "shop.example.com", "port": 443 } }'
```

Do not put passwords into a monitor in plain text. Store them once in the vault and write `{{secret:NAME}}` instead. If a check does
contain a password, the server moves it into the vault.

### Read uptime

Needs `monitors:read`. The answer has one entry each for the last 1, 7, 30 and 90 days:

```sh
api GET "/monitors/$MONITOR/uptime" | jq '."30" | {uptime_pct, downtime_ms, outages, avg_ms}'
```

`uptime_pct` is `null` when there is no data in the period. Related routes: `/days` for one value a day, `/series` for response
times, `/periods` for each change of status, and `/results` for single checks.

For any other period, and for several monitors together, use the analytics, which need `analytics:read`:

```sh
to=$(($(date +%s) * 1000))
from=$((to - 7 * 86400000))
api GET "/analytics?from=$from&to=$to"
```

### Open an incident

Needs `incidents:write`.

```sh
INCIDENT=$(api POST /incidents "{
  \"title\": \"Payments are delayed\",
  \"message\": \"We are looking into slow card payments.\",
  \"severity\": \"major\",
  \"monitor_ids\": [\"$MONITOR\"]
}" | jq -r .id)
```

To show it to visitors, add the status pages in `status_page_ids`. Post further updates while you work on it. The status
`resolved` closes the incident; any other status opens it again:

```sh
api POST "/incidents/$INCIDENT/updates" '{ "status": "identified", "message": "A provider has problems." }'
api POST "/incidents/$INCIDENT/updates" '{ "status": "resolved", "message": "Payments work again." }'
```

Monitorly opens and resolves incidents for failing monitors by itself. You need this only for problems it cannot see.

### Export data

Needs `analytics:read`. `dataset` is `summary`, `series`, `outages` or `results`, and `format` is `csv` or `json`:

```sh
api GET "/analytics/export?dataset=outages&format=csv&from=$from&to=$to" > outages.csv
```

Add `monitor=` or `group=` with an ID to limit the export. The file is sent while it is made, so even large periods need little
memory. If the connection breaks, `curl` reports an error and the file is incomplete: check the exit code before you use it. Times
in the file are in UTC. Single results are kept only for the time set in the organisation; summaries reach further back.
