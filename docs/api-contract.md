# API contract

Source of truth for request and response shapes: `crates/core/src/{model,check,event,permission,agent}.rs`
and `crates/status-pages/src/schema.rs`. This page lists routes. The published reference is `docs/openapi.yaml`.

## Conventions

- Base path `/api/v1`. JSON in and out. Timestamps are Unix **milliseconds**.
- Organisation resources live under `/api/v1/orgs/{org}`; written `ORG/` below.
- Auth: session cookie `monitorly_session` (dashboard) or `Authorization: Bearer mly_...` (API token).
- Cookie-authenticated `POST/PUT/PATCH/DELETE` must send the header `X-Monitorly-Csrf: 1`.
- Lists return `{ "data": [...], "next_cursor": string|null }`; pass `?cursor=&limit=` (default 50, max 200).
- Errors: `{ "error": { "code", "message", "fields"?: { field: message } } }`. Codes: `not_found` 404,
  `validation_failed` 422, `conflict` 409, `unauthenticated` 401, `forbidden` 403, `rate_limited` 429
  (with `Retry-After`), `unavailable` 503, `internal` 500, `bad_request` 400, `payload_too_large` 413,
  `method_not_allowed` 405. Signing in has further codes, all 401, see below.
- Until the setup is finished, every route except those under `/setup` answers 503 `unavailable`.
- `PATCH` accepts any subset of the writable fields. `DELETE` and actions without a result return 204.
- "Writable" below names fields accepted by POST (create) and PATCH (update).

## Setup (only until the first administrator exists)

| Route | Body → Response |
|---|---|
| `GET /setup` | → `{ needed: bool, database_configured: bool, defaults: { public_url, database_url } }` |
| `POST /setup/test-database` | `{ token, database_url }` → `{ ok, message, version? }` |
| `POST /setup/test-email` | `{ token, smtp: Smtp, to }` → `{ ok, message }` |
| `POST /setup` | `{ token, admin: {email,name,password}, organisation, database_url?, public_url, smtp?: Smtp, registration: "closed"\|"invite"\|"open", allow_private_targets: bool }` → `{ ok: true }` |

`token` is the setup token printed in the server log. `Smtp = { host, port, encryption: "tls"|"starttls"|"none", username, password, from }`.
After a successful setup the server restarts its router in place; poll `GET /setup` until `needed` is false.

## Session and account

| Route | Body → Response |
|---|---|
| `GET /auth/config` | → `{ registration, email_enabled, auth_plugins: [{id,name}], version }` |
| `POST /auth/register` | `{ email, name, password, invite? }` → `{ user, verification_required }` |
| `POST /auth/login` | `{ email, password, code?, provider? }` → `{ user }` or 401 code `totp_required` / `invalid_credentials` / `email_unverified` / `locked` |
| `POST /auth/logout` | → 204 |
| `POST /auth/forgot` | `{ email }` → 204 always |
| `POST /auth/reset` | `{ token, password }` → 204 |
| `POST /auth/verify-email` | `{ token }` → 204 |
| `POST /auth/resend-verification` | `{ email }` → 204 always |
| `GET /me` | → `{ user: User, organisations: Organisation[] }` |
| `PATCH /me` | `{ name?, timezone? }` → User |
| `POST /me/password` | `{ current, password }` → 204 (ends other sessions) |
| `POST /me/totp/start` | `{ password }` → `{ secret, otpauth_url, qr_svg }` |
| `POST /me/totp/confirm` | `{ code }` → `{ recovery_codes: string[] }` |
| `POST /me/totp/disable` | `{ password, code }` → 204 |
| `GET /me/sessions` | → Session list; `DELETE /me/sessions/{id}`; `DELETE /me/sessions` ends all others |
| `POST /me/invitations/accept` | `{ token }` → Organisation |

`locked`: failed passwords count for each combination of email address and client address, 10 in 15 minutes. A second limit
of 200 in an hour counts for the email address from all clients together. Wrong second factors are counted for the account:
after 10, signing in pauses for 5 minutes, and longer each time.

## Organisations

| Route | Notes |
|---|---|
| `POST /orgs` | `{ name }` → Organisation |
| `GET/PATCH/DELETE ORG` | writable: `name, settings` |
| `GET ORG/members`; `PATCH/DELETE ORG/members/{user_id}` | `{ role }` |
| `GET/POST ORG/invitations`; `DELETE ORG/invitations/{id}` | POST `{ email, role }` → `{ invitation, url }` |
| `GET/POST ORG/api-tokens`; `DELETE ORG/api-tokens/{id}` | POST `{ name, scopes, expires_at? }` → `{ token, api_token }`; `token` is shown once |
| `GET ORG/audit-log` | AuditEntry list, `?action=&actor=` |

## Monitors

| Route | Notes |
|---|---|
| `GET ORG/monitors` | `?status=&kind=&group=&tag=&q=` |
| `POST ORG/monitors` | writable: `name, description, group_id, tags, spec, settings, enabled` → Monitor. Heartbeat monitors return `{ monitor, heartbeat_token, signing_secret }`; other kinds `{ monitor }`. Credentials in `spec`, including fields with `format: "password"` of plugin monitors, are moved to the vault and replaced by a reference |
| `POST ORG/monitors/test` | `{ spec, settings }` → CheckOutcome (runs once, not stored) |
| `GET/PATCH/DELETE ORG/monitors/{id}` | |
| `POST ORG/monitors/{id}/check` | run now → 202 |
| `POST ORG/monitors/{id}/pause`, `/resume` | → Monitor |
| `GET ORG/monitors/{id}/locations` | LocationState list |
| `GET ORG/monitors/{id}/results` | CheckResult list, newest first; `?location=&status=` |
| `GET ORG/monitors/{id}/series` | `?from=&to=&location=` → `{ bucket_ms, points: SeriesPoint[] }`; the server picks the bucket size (at most 400 points) |
| `GET ORG/monitors/{id}/uptime` | → `{ "1": UptimeStats, "7": …, "30": …, "90": … }` |
| `GET ORG/monitors/{id}/days` | `?days=90` → `[{ date, uptime_pct, downtime_ms }]` oldest first |
| `GET ORG/monitors/{id}/periods` | StatusPeriod list, newest first |
| `GET ORG/monitors/{id}/heartbeats` | HeartbeatRecord list |
| `GET ORG/monitors/{id}/heartbeat-tokens` | HeartbeatToken list |
| `POST ORG/monitors/{id}/heartbeat-tokens` | rotate: `{ grace_secs }` → `{ token, heartbeat_token }` |
| `DELETE ORG/monitors/{id}/heartbeat-tokens/{tid}` | |
| `POST ORG/monitors/{id}/signing-secret` | rotate → `{ signing_secret }` |
| `GET/POST ORG/groups`; `PATCH/DELETE ORG/groups/{id}` | writable: `name, description, position` |

## Heartbeat API (no session; monitor token)

`GET|POST /heartbeat/{monitor_id}`, `/heartbeat/{monitor_id}/start`, `/success`, `/fail`.
`Authorization: Bearer mhb_...`. The bare path means success. Optional JSON body
`{ duration_ms?, exit_code?, message?, metadata? }`; a non-zero `exit_code` means failure.
Signed requests add `X-Monitorly-Timestamp: <ms>` and `X-Monitorly-Signature: v1=<hex hmac-sha256(secret, "{ts}.{body}")>`.
→ `{ ok: true, status, next_expected_at }`

## Overview and analytics

| Route | Notes |
|---|---|
| `GET ORG/overview` | → `{ counts: { total, up, down, degraded, pending, maintenance, paused }, uptime_24h, uptime_30d, active_incidents: Incident[], events: Event[] (20), response: SeriesPoint[] (24 h), agents: Agent[], announcements: ProviderIncident[], monitors: [{id,name,status,latency_ms,bars: (number\|null)[]}] }`. `bars` = hourly uptime % for 24 h |
| `GET ORG/events` | Event list, `?kind=&monitor=` |
| `GET ORG/analytics` | `?from=&to=&monitor=&group=` → `{ total: UptimeStats, previous: UptimeStats, mttr_ms, series: SeriesPoint[], monitors: [{ monitor_id, name, stats: UptimeStats, provider_downtime_ms }], locations: [{ location, name, stats: UptimeStats }], incidents_by_day: [{date,count}], failures_by_kind: [{kind,count}] }` |
| `GET ORG/analytics/export` | `?format=csv\|json&dataset=summary\|series\|outages\|results&from=&to=&monitor=&group=` → file (streamed) |

## Incidents and maintenance

| Route | Notes |
|---|---|
| `GET ORG/incidents` | `?state=open\|resolved&monitor=` |
| `POST ORG/incidents` | `{ title, status, severity, message, monitor_ids, status_page_ids, notify_subscribers, started_at? }` → Incident |
| `GET/PATCH/DELETE ORG/incidents/{id}` | writable: `title, severity, cause, monitor_ids, status_page_ids` |
| `POST ORG/incidents/{id}/updates` | `{ status, message, public, notify_subscribers }` → Incident |
| `POST ORG/incidents/{id}/acknowledge` | → Incident |
| `GET/POST ORG/maintenance`; `GET/PATCH/DELETE ORG/maintenance/{id}` | writable: `title, description, starts_at, ends_at, recurrence, timezone, monitor_ids, status_page_ids, notify_subscribers`; PATCH also `status` |

## Notifications

| Route | Notes |
|---|---|
| `GET ORG/channel-kinds` | → `[{ kind, name, description, fields: [{ name, label, type: "text"\|"password"\|"textarea"\|"number"\|"select"\|"bool"\|"list", required, sensitive, help, options?: string[], default? }] }]`, plugins included |
| `GET/POST ORG/channels`; `PATCH/DELETE ORG/channels/{id}` | writable: `name, kind` (POST only)`, config, enabled, allow_private`. Sending the mask keeps a stored value, but when the destination changes, stored secrets must be sent again (422). `allow_private` needs an administrator and the instance setting |
| `POST ORG/channels/{id}/test` | → `{ ok, message }`; `POST ORG/channels/test` with `{ kind, config, allow_private? }` tests before saving |
| `GET/POST ORG/rules`; `PATCH/DELETE ORG/rules/{id}` | writable: `name, enabled, config: RuleConfig` |
| `GET ORG/deliveries` | `?status=&channel=`; `POST ORG/deliveries/{id}/retry` |

## Status pages

| Route | Notes |
|---|---|
| `GET/POST ORG/themes`; `GET/PATCH/DELETE ORG/themes/{id}` | writable: `name, theme` (the `theme` of a layout). `settings.dashboard_theme` of the organisation names the default: empty, `preset:<name>` or an ID |
| `GET/POST ORG/status-pages` | POST `{ name, slug, template?: "classic"\|"minimal"\|"detailed", monitor_ids? }` |
| `GET/PATCH/DELETE ORG/status-pages/{id}` | writable: `name, slug, custom_domain, access, password, indexable` |
| `PUT ORG/status-pages/{id}/draft` | `{ layout, base_updated_at }` → `{ draft_updated_at }`; 409 when someone else saved meanwhile |
| `POST ORG/status-pages/{id}/preview` | `{ layout }` → HTML (`text/html`). Elements carry `data-section`, `data-column`, `data-block` IDs. Not stored |
| `POST ORG/status-pages/{id}/publish` | `{ note }` → StatusPageVersion |
| `POST ORG/status-pages/{id}/unpublish` | → StatusPage |
| `GET ORG/status-pages/{id}/versions`, `/versions/{n}` | |
| `POST ORG/status-pages/{id}/versions/{n}/restore` | copies the version into the draft → StatusPage |
| `POST ORG/status-pages/{id}/verify-domain` | → `{ verified, message }` |
| `GET ORG/status-pages/{id}/subscribers`; `DELETE …/subscribers/{sid}` | |
| `GET/POST ORG/assets`; `DELETE ORG/assets/{id}` | POST multipart `file` (PNG, JPEG, WebP, GIF, SVG; 2 MiB) → Asset, served at `/assets/{id}` |

Public pages: `GET /status/{slug}` or the custom domain root, `/status/{slug}/summary.json`,
`/status/{slug}/feed.atom`, `/status/{slug}/badge.svg`, `POST /status/{slug}/subscribe`,
`GET|POST /status/{slug}/confirm|unsubscribe?token=`, `POST /status/{slug}/unlock`.

## Agents, secrets, providers, automations

| Route | Notes |
|---|---|
| `GET/POST ORG/agents`; `PATCH/DELETE ORG/agents/{id}` | writable: `name, location, enabled`; POST → `{ agent, token }` |
| `POST ORG/agents/{id}/token` | rotate → `{ token }` |
| `GET ORG/agents/{id}/metrics` | `?from=&to=` → HostMetrics[] oldest first (at most 400) |
| `GET /agent/connect` | WebSocket, `Authorization: Bearer mag_...` |
| `GET/POST ORG/secrets`; `PATCH/DELETE ORG/secrets/{id}` | writable: `name, description, source, value`; PATCH with `value` rotates |
| `POST ORG/secrets/{id}/reveal` | `{ password }` → `{ value }`; owner/admin, session only, audited |
| `GET ORG/providers` | Provider list |
| `POST ORG/providers` | custom: `{ name, website, format, url, mapping? }` → Provider (`webhook` also returns `webhook_url`) |
| `PATCH/DELETE ORG/providers/{id}` | writable: `subscribed, notify, filters`; DELETE for custom only |
| `POST ORG/providers/test` | `{ format, url, mapping? }` → `{ ok, message, items: ProviderIncident[] }` |
| `GET ORG/provider-incidents` | `?provider=&state=&kind=&subscribed=true` |
| `GET ORG/monitors/{id}/provider-incidents` | overlapping or active incidents of linked providers |
| `POST ORG/monitors/detect-provider` | `{ host }` → `{ provider_id: string\|null, evidence }` |
| `POST /provider-hooks/{token}` | inbound webhook for custom providers |
| `GET/POST ORG/automations`; `GET/PATCH/DELETE ORG/automations/{id}` | writable: `name, enabled, config`; PATCH also `rotate_webhook: true` for a new address. → `{ automation }`, with `webhook_url` only when the address is new: on creation, on a change to a webhook trigger and on rotation. `allow_private` in an HTTP action needs an administrator and the instance setting |
| `POST ORG/automations/{id}/run`; `GET ORG/automations/{id}/runs` | |
| `POST /hooks/{token}` | automation webhook trigger |

## Plugins (instance administrators; reading is open to members)

| Route | Notes |
|---|---|
| `GET /plugins`; `GET /plugins/{id}` | Plugin |
| `GET /plugins/marketplace` | → `{ plugins: MarketplaceEntry[], fetched_at }` |
| `POST /plugins/inspect` | multipart `file` or JSON `{ marketplace_id, version? }` → `{ upload_id, manifest, trust, permissions: [{ id, title, detail, sensitive }], compatible, problems: string[] }` |
| `POST /plugins/install` | `{ upload_id, granted: string[] }` → Plugin; also updates an installed plugin |
| `PATCH /plugins/{id}` | `{ enabled?, settings?, granted? }`; `DELETE /plugins/{id}` |
| `GET /plugins/{id}/logs` | PluginLog list |
| `GET ORG/widgets` | → `[{ plugin_id, widget, title, output, error }]` declarative output, see plugin docs. `error` is the reason if the widget failed, otherwise null |
| `GET ORG/monitor-kinds` | → plugin monitor types: `[{ plugin_id, name, description, config_schema }]` |
| `POST ORG/plugins/{plugin}/sources/{source}` | `{ config? }` → `{ columns: string[], rows: [][] }`. Reads a data source of a plugin; the result is not stored. Scope `plugins:read`, 60 a minute for each organisation |

Values of settings declared as passwords are encrypted, and masked when read.

## Instance administration

| Route | Notes |
|---|---|
| `GET/PATCH /admin/settings` | `{ public_url, registration, require_email_verification, allow_private_targets, allowed_networks: string[], smtp, marketplace_url, trusted_plugin_keys: string[], provider_poll_secs }`; `smtp.password` is masked |
| `POST /admin/settings/test-email` | `{ to }` → `{ ok, message }` |
| `GET /admin/users`; `PATCH /admin/users/{id}` | `{ disabled?, instance_admin? }` |
| `GET /admin/system` | → `{ version, uptime_secs, database: { type, version, size_bytes, ok }, scheduler: { monitors, running, queued, lag_ms }, writer_queue, deliveries_pending, agents_online, memory_bytes }` |

## Live updates

`GET /api/v1/live?org={org}` is a WebSocket that pushes `LiveMessage` JSON (`crates/core/src/event.rs`).
The connection is receive-only. On reconnect, refetch what is on screen.

## Operations

`GET /api/v1/tls/ask?domain=` answers 200 if a reverse proxy may obtain a certificate for the domain (no session needed).
`GET /healthz` (process is alive), `GET /readyz` (database reachable, scheduler running),
`GET /metrics` (Prometheus, needs `MONITORLY_METRICS_TOKEN` as bearer unless requested from loopback).
