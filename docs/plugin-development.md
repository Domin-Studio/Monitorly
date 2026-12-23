# Plugin development

A plugin is a WebAssembly module with a manifest. This guide builds one in Rust, tests it, packages it and publishes it. The
second half is the reference. For what users see, read [plugins](plugins.md).

- [Your first plugin](#your-first-plugin)
- [Test](#test)
- [Package, install, publish](#package-install-publish)
- [Manifest](#manifest)
- [Methods](#methods)
- [Host functions](#host-functions)
- [Permissions](#permissions)
- [Declarative UI](#declarative-ui)
- [Configuration schemas](#configuration-schemas)
- [Limits and errors](#limits-and-errors)
- [Package format](#package-format)
- [ABI, for other languages](#abi-for-other-languages)

## Your first plugin

You need Rust and the WebAssembly target:

```sh
rustup target add wasm32-unknown-unknown
git clone https://github.com/Domin-Studio/Monitorly
cargo new --lib queue-depth
cd queue-depth
```

`Cargo.toml`:

```toml
[package]
name = "queue-depth"
version = "1.0.0"
edition = "2024"

[lib]
crate-type = ["cdylib", "rlib"] # rlib lets `cargo test` run natively

[dependencies]
monitorly-plugin-sdk = { path = "../Monitorly/crates/plugin-sdk" }
serde = { version = "1", features = ["derive"] }
serde_json = "1"

[profile.release]
opt-level = "s"
lto = true
codegen-units = 1
panic = "abort"
strip = true
```

`src/lib.rs`, a monitor that reports down when a queue grows too long:

```rust
use monitorly_plugin_sdk::prelude::*;
use serde::Deserialize;

struct QueueDepth;

#[derive(Deserialize)]
struct Config {
    url: String,
    max: u64,
}

#[derive(Deserialize)]
struct Stats {
    depth: u64,
}

impl Plugin for QueueDepth {
    fn check(_: &Context, request: CheckRequest) -> Result<CheckOutcome> {
        let config: Config = request.config()?;
        let response = match host::http(HttpRequest::get(&config.url).timeout_ms(request.timeout_ms)) {
            Ok(r) if r.is_success() => r,
            Ok(r) => return Ok(CheckOutcome::down(FailureKind::Status, format!("Status {}", r.status))),
            Err(e) => return Ok(CheckOutcome::down(FailureKind::Connect, e)),
        };
        let depth = response.json::<Stats>()?.depth;
        let outcome = if depth > config.max {
            CheckOutcome::down(FailureKind::Threshold, format!("{depth} jobs waiting, more than {}", config.max))
        } else {
            CheckOutcome::up(response.latency_ms, format!("{depth} jobs waiting"))
        };
        Ok(outcome.with("depth", depth))
    }
}

export_plugin!(QueueDepth);
```

`manifest.json`:

```json
{
  "id": "example.queue-depth",
  "name": "Queue depth",
  "version": "1.0.0",
  "api_version": 1,
  "min_monitorly": ">=0.1.0",
  "description": "Reports down when too many jobs are waiting.",
  "author": "Example Ltd",
  "capabilities": [
    {
      "type": "monitor",
      "name": "Queue depth",
      "config_schema": {
        "type": "object",
        "required": ["url", "max"],
        "properties": {
          "url": { "type": "string", "format": "uri", "title": "Statistics URL" },
          "max": { "type": "integer", "title": "Maximum length", "default": 100, "minimum": 0 }
        }
      }
    }
  ],
  "permissions": { "http": ["*"] }
}
```

Three things to know before you go on:

- **There is no state.** Every call gets a new instance. Statics are reset; keep data with `host::kv_set`.
- **Down is a result, an error is not.** Return `Ok(CheckOutcome::down(…))` when the target has a problem. Return `Err(…)` when
  the check could not be made, for example because an API refused your token.
- **The standard library is limited.** `std::time`, `std::fs`, `std::net`, `std::env` and threads do not work on this target. Use
  `host::now_ms()`, `host::random_bytes()` and `host::http()`. Panics are written to the plugin log.

## Test

Plugins are ordinary Rust, so most tests need no WebAssembly. `testing::MockHost` answers the host functions:

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_queue_is_down() {
        let mock = testing::MockHost::new().respond("GET", "https://q.example/", 200, r#"{"depth": 500}"#).install();
        let request = CheckRequest::new(serde_json::json!({ "url": "https://q.example/stats", "max": 100 }));
        let outcome = QueueDepth::check(&Context::default(), request).unwrap();
        assert_eq!(outcome.status, CheckStatus::Down);
        assert_eq!(mock.requests().len(), 1);
    }
}
```

The mock matches the method and the start of the URL. It also holds secrets, stored values, the clock and the log. It does not
check permissions. To cover those as well, run the package in the real runtime, as
[`crates/plugins/tests/examples.rs`](../crates/plugins/tests/examples.rs) does.

## Package, install, publish

Build the module, then the package. `pack` is a small tool in the Monitorly repository; run it from there.

```sh
cargo build --release --target wasm32-unknown-unknown

cd ../Monitorly
cargo run -p monitorly-plugins --example pack -- build \
  --dir ../queue-depth \
  --wasm ../queue-depth/target/wasm32-unknown-unknown/release/queue_depth.wasm \
  --out ../queue-depth/dist
cargo run -p monitorly-plugins --example pack -- inspect ../queue-depth/dist/example.queue-depth-1.0.0.mplug
```

`--dir` is where `manifest.json` and, if present, `README.md`, `CHANGELOG.md` and `icon.svg` are. `inspect` prints what an
administrator will be asked. Upload the file on the **Plugins** page to try it.

**Sign it**, so that users can tell your releases from anybody else's:

```sh
cargo run -p monitorly-plugins --example pack -- keygen
export MONITORLY_PLUGIN_SIGNING_KEY=…   # the private key; keep it out of the repository
```

With the variable set, `build` signs, and `pack sign <file>` signs an existing package. Publish the public key where your
users can find it. Those who add it to their trusted plugin keys see your packages as verified. If you lose the private key,
create a new one and announce it; there is no other way to continue.

**Release an update** by raising `version` and describing it in `changelog`. Never change the `id`: settings and stored data
belong to it.

**Get listed** in the marketplace by opening a pull request that adds an entry to
[`marketplace/index.json`](../marketplace/README.md#format), with your package at a permanent URL. You can also host
[your own index](../marketplace/README.md#your-own-marketplace).

## Manifest

| Field | Required | Meaning |
|---|---|---|
| `id` | yes | Parts of lower-case letters, digits, `-` and `_`, separated by dots; at most 60 characters. Start with a name you own, such as `example.queue-depth` |
| `name` | yes | At most 60 characters |
| `version` | yes | [Semantic version](https://semver.org) |
| `api_version` | yes | `1` |
| `min_monitorly` | yes | Version requirement, usually `>=x.y.z` |
| `description` | yes | At most 500 characters |
| `author` | yes | At most 100 characters |
| `capabilities` | yes | See below. May be empty only for a plugin with the `events` permission |
| `permissions` | no | See [permissions](#permissions). Nothing is allowed by default |
| `settings_schema` | no | Instance-wide settings, passed to every call. See [schemas](#configuration-schemas) |
| `categories` | no | Up to 5 slugs, for example `monitors`, `notifications`, `providers`, `automation`, `widgets`, `status-pages`, `authentication` |
| `homepage`, `license` | no | Web URL; SPDX identifier |
| `changelog` | no | What is new in this version |
| `screenshots` | no | Up to 8 web URLs |
| `dependencies` | no | `{ "other.plugin": "^1.2" }`. These must be installed first. Plugins cannot call each other |

Unknown fields are ignored, except under `permissions`, where they are an error.

### Capabilities

| `type` | Further fields | Method | Per plugin |
|---|---|---|---|
| `monitor` | `name`, `description`, `config_schema` | `monitor.check` | 1 |
| `notifier` | `name`, `config_schema` | `notifier.send` | 1 |
| `provider` | `id`, `name`, `website` | `provider.fetch` | several |
| `widget` | `id`, `title` | `widget.render` | several |
| `status_component` | `id`, `name`, `config_schema` | `status.render` | several |
| `auth_provider` | `name` | `auth.authenticate` | 1 |
| `action` | `id`, `name`, `input_schema` | `action.run` | several |
| `data_source` | `id`, `name`, `config_schema` | `source.fetch` | several |

## Methods

Each method has a function in the `Plugin` trait. Implement the ones your capabilities need. The payloads below are the JSON
that crosses the boundary; the SDK has a type for each. Timestamps are Unix milliseconds. Monitorly fills in defaults from
the schema and removes unknown fields before a configuration reaches you.

Every call also has a deadline, which includes your HTTP requests.

### `monitor.check` → `Plugin::check`

Called on the monitor's schedule and by "Test". Deadline: the monitor's timeout.

```jsonc
// input
{ "config": { … }, "timeout_ms": 10000 }
// result
{
  "status": "up",            // up, degraded, down
  "latency_ms": 12.5,        // or null
  "message": "12 jobs waiting",
  "failure": null,           // timeout, dns, connect, tls, protocol, status, assertion, threshold,
                             // expiry, missed, job_failed, blocked, internal
  "details": { "depth": 12 } // up to 64 values
}
```

Retries, thresholds and notifications are applied by Monitorly afterwards. An `Err` counts as down with the reason
`internal`.

### `notifier.send` → `Plugin::notify`

Called for each alert and by "Send test". Deadline: 20 seconds.

```jsonc
{
  "config": { … },
  "message": {
    "id": "evt_…",            // the same for every attempt: use it to avoid duplicates
    "title": "API is down",
    "body": "Connection timed out",
    "severity": "critical",   // info, warning, critical
    "recovery": false,
    "url": "https://…",       // or null
    "event": { … }            // see event; null when several events were combined
  }
}
```

There is no result. Fail with `Error::retryable` if another attempt may help, for example after a timeout, status 429 or 5xx;
`HttpResponse::error` chooses this for you. With `Error::new` the delivery fails for good.

### `provider.fetch` → `Plugin::fetch_provider`

Called periodically for all organisations together. Deadline: 30 seconds.

```jsonc
// input
{ "provider": "slack" }        // capability id
// result: up to 500 items
[{
  "external_id": "1584",       // stable; items are updated by it
  "kind": "incident",          // incident, maintenance
  "title": "Messages are delayed",
  "body": "Plain text",
  "state": "active",           // scheduled, active, resolved
  "impact": "major",           // none, minor, major, critical
  "components": ["Messaging"], "regions": [],
  "url": "https://…",          // or null
  "starts_at": 0, "ends_at": null, "updated_at": 0
}]
```

Keep returning an item for some time after it has been resolved, so that Monitorly learns about it. If a request fails, return
an error rather than a partial list.

### `widget.render` → `Plugin::render_widget`

Called when somebody opens the overview. Deadline: 8 seconds; store slow results with `kv_set`.

Input: `{ "widget": "budgets", "org_id": "org_…" }`. Result: a [view](#declarative-ui).

### `status.render` → `Plugin::render_status`

Called when a status page is rendered. Deadline: 5 seconds. **The result is public.**

Input: `{ "component": "error-budget", "org_id": "org_…", "config": { … } }`. Result: a [view](#declarative-ui). If the call fails,
the block is left out of the page.

### `auth.authenticate` → `Plugin::authenticate`

Called when somebody signs in with this method. Needs the `authenticate` permission. Deadline: 15 seconds.

```jsonc
// input
{ "username": "ada", "password": "…" }
// result, or null to refuse
{ "external_id": "42", "email": "ada@example.com", "name": "Ada Lovelace" }
```

`external_id` links the account; it must never change or be given to somebody else. Return `null` only for wrong credentials
and an error for everything else. Never log or store the password.

### `action.run` → `Plugin::run_action`

Called by an automation. Deadline: 30 seconds.

Input: `{ "action": "create_issue", "org_id": "org_…", "input": { … } }`. Placeholders such as `{{event.title}}` have
already been replaced. The result can be any JSON value; the first 500 characters are recorded with the run.

### `event` → `Plugin::on_event`

Called for each event of each organisation if the manifest requests `events`. This is a permission, not a capability. Deadline:
10 seconds.

```jsonc
{ "event": {
  "id": "evt_…", "kind": "monitor.down", "org_id": "org_…", "at": 0, "severity": "critical",
  "title": "API is down", "message": "Connection timed out",
  "monitor": { "id": "mon_…", "name": "API", "kind": "http", "target": "https://…", "group_id": null, "tags": [] },
  "incident_id": null, "subject": "…", "url": "https://…", "data": {}
} }
```

Kinds: `monitor.down`, `monitor.up`, `monitor.degraded`, `certificate.expiring`, `domain.expiring`, `heartbeat.missed`,
`heartbeat.failed`, `agent.offline`, `agent.online`, `incident.created`, `incident.updated`, `incident.resolved`,
`maintenance.scheduled`, `maintenance.started`, `maintenance.completed`, `provider.incident`, `provider.maintenance`,
`provider.resolved`, `test`. Ignore kinds you do not know.

Events are not repeated if the call fails, and two calls can overlap. Use `at`, not the order of arrival.

### `source.fetch` → `Plugin::fetch_source`

Input: `{ "source": "…", "org_id": "org_…", "config": { … } }`. Result: `{ "columns": ["Region", "Users"], "rows": [["eu", 120]] }`
with up to 50 columns and 5,000 rows of text, numbers, booleans or null.

Called when somebody presses **Read** in the section Data on the page of the plugin, or with the API:
`POST /api/v1/orgs/{org}/plugins/{plugin}/sources/{source}` with `{ "config": { … } }`. The token needs the scope
`plugins:read`, and an organisation can do this 60 times a minute. The configuration is checked against `config_schema`
first. The call may take 20 seconds. The result goes to the caller and is not stored.

## Host functions

| SDK | Needs | Notes |
|---|---|---|
| `host::http(request)` | `http` | `Ok` for every status. `Err` if there was no response or the request is not allowed |
| `host::kv_get`, `kv_set`, `kv_delete` | `storage` | Text values; `kv_get_json` and `kv_set_json` convert. Shared by all organisations |
| `host::secret(name)` | `secrets` | `None` if it has no value |
| `host::log`, `info`, `warn` | – | Shown on the plugin's page. Do not log secrets |
| `host::now_ms()` | – | |
| `host::random_bytes::<N>()` | – | Up to 256 bytes per call, cryptographically secure |

**HTTP.** Bodies are text: invalid UTF-8 in a response is replaced. Header names in responses are lower-case, and repeated
headers are joined with `, `. Redirects are not followed, because the target may be a host you have no permission for; send
another request to `location` if you want to. URLs with a username or password are refused, and so are the request headers
`Host`, `Connection`, `Content-Length`, `Transfer-Encoding`, `Upgrade`, `TE`, `Trailer` and `Proxy-Authorization`. Timeouts are
shortened so that a tenth of the remaining time is left for you to react.

**Storage.** Keys have up to 256 bytes, values up to 256 KiB, and a plugin can have 1,000 keys. There are no transactions.
Give independent facts their own keys, and put `org_id` in the key if the data belongs to an organisation.

## Permissions

```json
"permissions": {
  "http": ["api.example.com", "*.example.org"],
  "storage": true,
  "secrets": ["api_token"],
  "events": true,
  "authenticate": true,
  "private_network": true
}
```

| Key | Identifier when granted | Meaning |
|---|---|---|
| `http` | `http:<pattern>` | `api.example.com` is exactly this host. `*.example.org` is every subdomain at any depth, without `example.org`. `*` is every host. Ports are not restricted; IP addresses are written without brackets |
| `storage` | `storage` | Key-value store |
| `secrets` | `secret:<name>` | Read this field of the plugin's settings with `host::secret`. Declare it in `settings_schema` with `format: "password"` |
| `events` | `events` | Receive `event` calls |
| `authenticate` | `authenticate` | Receive `auth.authenticate` calls; required by `auth_provider` |
| `private_network` | `private_network` | HTTP to private and loopback addresses, within `http` |

Administrators can grant only some of them. Host functions then return an error such as
`permission "http:api.example.com" has not been granted`; pass it on, so that the administrator sees what is missing.

Ask for as little as possible. Request `*` only when users enter the address themselves, and explain every sensitive
permission in your README.

## Declarative UI

Widgets and status page components return data, not HTML: `{ "nodes": [ … ] }`. Monitorly draws the nodes in its own style, in
both themes. The builders are in `monitorly_plugin_sdk::ui`.

| `type` | Fields |
|---|---|
| `stat` | `label`, `value`, `unit`?, `tone`?, `detail`? |
| `text` | `text`, `tone`?, `url`? |
| `table` | `columns`: texts, `rows`: lists of `{ text, tone?, url? }`, one per column |
| `list` | `items`: `{ text, detail?, tone?, url? }` |
| `progress` | `label`, `value` from 0 to 100, `tone`?, `detail`? |
| `sparkline` | `label`, `points`: numbers or null, oldest first, `unit`?, `tone`? |
| `badge` | `text`, `tone`? |
| `group` | `title`?, `direction`?: `column` or `row`, `children`: nodes |

`tone` is `neutral`, `up`, `degraded`, `down` or `maintenance`. It states a status; do not use it for decoration, and say the
same in words.

Links must start with `http://` or `https://`. Text is never interpreted as markup. A view can have 100 nodes, nested four deep.
Texts can have 2,000 characters, labels and cells 200, tables 10 columns and 100 rows, lists 100 items, sparklines 400 points.
A view that breaks a rule is rejected as a whole.

```rust
use monitorly_plugin_sdk::ui::{Tone, View, progress, row, stat};

View::new([
    row(vec![stat("Uptime", "99.95%", Tone::Up), stat("Objective", "99.9%", Tone::Neutral)]),
    progress("Budget left", 52.0, Tone::Up, Some("21 min of 43 min used".into())),
]);
```

## Configuration schemas

Forms are generated from a subset of JSON Schema. The outermost type is always `object`.

| Keyword | Applies to |
|---|---|
| `type`: `string`, `number`, `integer`, `boolean`, `array`, `object` | all |
| `title`, `description` | all; the label and the help text |
| `default` | all; must be valid itself |
| `enum` | all; shown as a choice |
| `format`: `password`, `uri` | strings. Passwords in the outermost object are encrypted and masked. `uri` accepts http and https |
| `minimum`, `maximum` | numbers |
| `properties`, `required` | objects |
| `items` | arrays; required |

Other keywords are an error, so that nobody relies on a rule that is not enforced. An empty text counts as missing. Fields that
are not in the schema are dropped, which lets you remove a setting without breaking stored configurations. When you add a
required field, give it a default.

## Limits and errors

| Limit per call | Value |
|---|---|
| Memory | 32 MiB |
| Instructions | about 1,000,000,000 |
| Input, output | 1 MiB each |
| Host calls | 1,000, of which 25 HTTP |
| HTTP response | 2 MiB |
| Log | 100 lines of 2,000 bytes; the rest is dropped |
| Calls at once | 4 per plugin, 16 in total; others wait within their deadline |

Going over a limit, a panic and an invalid result are **faults**. After ten in a row the plugin is disabled. An `Err` you return
is not a fault and resets the count.

Error messages are shown to users. Write what happened and what to do, and leave out tokens and internal addresses.

## Package format

A `.mplug` file is a zip archive with these files at the top level and no others:

| File | Limit | |
|---|---|---|
| `manifest.json` | 256 KiB | required |
| `plugin.wasm` | 8 MiB | required |
| `README.md`, `CHANGELOG.md` | 512 KiB each | |
| `icon.svg` | 64 KiB | square; shown as an image, so scripts and external files do not work |
| `signature.json` | 4 KiB | |

The archive and its contents can each have up to 16 MiB. Duplicate names, archive comments and data before or after the
archive are refused.

`signature.json` is `{ "public_key": "…", "signature": "…" }`, both base64. It is an Ed25519 signature of this text, where each line
ends with a line feed and the digests are lower-case hex:

```text
monitorly-plugin-v1
<sha256 of manifest.json>
<sha256 of plugin.wasm>
```

## ABI, for other languages

Any language that compiles to a core WebAssembly module without WASI can be used. The module must not have a start function.

**Exports**

| Name | Type | |
|---|---|---|
| `memory` | memory | At most 512 pages |
| `monitorly_alloc` | `(len: i32) -> i32` | Returns the address of `len` free bytes. Called once, for the input |
| `monitorly_call` | `(ptr: i32, len: i32) -> i64` | Handles one call and returns `address << 32 \| length` of the output |

Input: `{ "method": "monitor.check", "input": { … }, "settings": { … } }`. Output: `{ "ok": <result> }` or
`{ "error": { "message": "…", "retryable": false } }`. Both are UTF-8 JSON.

**Imports** from the module `monitorly`. No others are available.

| Name | Type | Argument → reply |
|---|---|---|
| `http` | `(ptr, len) -> i32` | `{ method, url, headers, body, timeout_ms }` → `{ status, headers, body, latency_ms }`. Only `url` is required |
| `kv_get` | `(ptr, len) -> i32` | `{ key }` → text or null |
| `kv_set` | `(ptr, len) -> i32` | `{ key, value }` → null |
| `kv_delete` | `(ptr, len) -> i32` | `{ key }` → null |
| `secret` | `(ptr, len) -> i32` | `{ name }` → text or null |
| `read` | `(ptr, len) -> i32` | Copies the waiting reply to `ptr` and returns the number of bytes |
| `log` | `(level, ptr, len)` | 0 debug, 1 info, 2 warning, 3 error; UTF-8 text |
| `now` | `() -> i64` | Unix milliseconds |
| `random` | `(ptr, len)` | Fills up to 256 bytes |

All parameters are `i32`. The first five functions take a JSON object and return the length of their reply. Allocate that many
bytes and fetch it with `read` before the next host call. A reply is `{ "ok": … }` or `{ "error": "…" }`.

An address outside your memory, a larger argument than allowed and too many host calls end the call as a fault.

This is version 1 of the API. New optional fields, event kinds and host functions can be added to it; ignore what you do not
know. Incompatible changes will get a new `api_version`.
