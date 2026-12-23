//! Commands that mostly translate one API call into text.

use std::path::Path;

use anyhow::Result;
use monitorly_core::check::CheckSpec;
use serde_json::{Value, json};

use crate::{
    Common, Create, Incidents, Monitors, Secrets,
    api::{Api, exit, failure},
    confirm, manifest,
    output::{self, ago, field, latency, pairs, percent, table, time},
    read_secret,
};

fn target(m: &Value) -> String {
    let spec = serde_json::from_value::<CheckSpec>(m["spec"].clone());
    spec.map_or_else(|_| "-".into(), |s| output::clean(&s.target()))
}

/// Returns whether anything is down.
pub async fn status(api: &Api, json: bool) -> Result<bool> {
    let o = api.get(&["overview"]).await?;
    let down = o["counts"]["down"].as_i64().unwrap_or(0) > 0;
    if json {
        output::json(&o);
        return Ok(down);
    }
    let counts: Vec<String> = ["up", "down", "degraded", "maintenance", "pending", "paused"]
        .iter()
        .filter_map(|k| o["counts"][k].as_i64().filter(|n| *n > 0 || *k == "up").map(|n| format!("{n} {k}")))
        .collect();
    let mut text = pairs(&[
        ("Monitors", counts.join(", ")),
        ("Uptime", format!("{} (24 h), {} (30 days)", percent(&o["uptime_24h"]), percent(&o["uptime_30d"]))),
    ]);
    let problems: Vec<Vec<String>> = o["monitors"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| matches!(m["status"].as_str(), Some("down" | "degraded")))
        .map(|m| vec![field(m, "status"), field(m, "name"), latency(&m["latency_ms"]), field(m, "id")])
        .collect();
    if !problems.is_empty() {
        text.push_str(&format!("\n{}", table(&["STATUS", "NAME", "LATENCY", "ID"], &problems)));
    }
    let open = o["active_incidents"].as_array().map(Vec::as_slice).unwrap_or_default();
    if !open.is_empty() {
        text.push_str(&format!("\n{}", incident_table(open)));
    }
    if problems.is_empty() && open.is_empty() {
        text.push_str("\nNo problems.\n");
    }
    output::print(&text);
    Ok(down)
}

pub async fn monitors(api: &Api, cmd: &Monitors, json: bool) -> Result<()> {
    match cmd {
        Monitors::List { status, kind, tag, query } => {
            let filters: Vec<(&str, &str)> = [("status", status), ("kind", kind), ("tag", tag), ("q", query)]
                .into_iter()
                .filter_map(|(k, v)| Some((k, v.as_deref()?)))
                .collect();
            let all = api.list(&["monitors"], &filters).await?;
            if json {
                output::json(&json!({ "data": all }));
                return Ok(());
            }
            if all.is_empty() {
                output::print("No monitors found.\n");
                return Ok(());
            }
            let rows: Vec<Vec<String>> = all
                .iter()
                .map(|m| {
                    vec![
                        field(m, "status"),
                        field(m, "name"),
                        field(&m["spec"], "type"),
                        target(m),
                        latency(&m["last_latency_ms"]),
                        ago(&m["last_check_at"]),
                        field(m, "id"),
                    ]
                })
                .collect();
            output::print(&table(&["STATUS", "NAME", "TYPE", "TARGET", "LATENCY", "CHECKED", "ID"], &rows));
        }
        Monitors::Show { monitor } => {
            let id = api.monitor_id(monitor).await?;
            let m = api.get(&["monitors", &id]).await?;
            let up = api.get(&["monitors", &id, "uptime"]).await?;
            if json {
                output::json(&json!({ "monitor": m, "uptime": up }));
                return Ok(());
            }
            let uptime = [("1", "24 h"), ("7", "7 days"), ("30", "30 days"), ("90", "90 days")]
                .map(|(k, label)| format!("{} ({label})", percent(&up[k]["uptime_pct"])));
            let tags: Vec<String> = m["tags"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(output::clean)
                .collect();
            output::print(&pairs(&[
                ("Name", field(&m, "name")),
                ("Id", field(&m, "id")),
                ("Status", field(&m, "status")),
                ("Since", time(&m["status_since"])),
                ("Type", field(&m["spec"], "type")),
                ("Target", target(&m)),
                ("Interval", format!("{} s", m["settings"]["interval_secs"])),
                ("Tags", if tags.is_empty() { "-".into() } else { tags.join(", ") }),
                ("Checked", ago(&m["last_check_at"])),
                ("Latency", latency(&m["last_latency_ms"])),
                ("Message", field(&m, "last_message")),
                ("Uptime", uptime.join(", ")),
            ]));
        }
        Monitors::Create { file, name, kind } => {
            let body = match (file, kind) {
                (Some(f), _) => from_file(api, f, name.as_deref()).await?,
                (None, Some(k)) => from_flags(api, k).await?,
                (None, None) => return Err(failure(2, "give a type (http, tcp, ping, heartbeat) or --file")),
            };
            let r = api.post(&["monitors"], &body).await?;
            if json {
                output::json(&r);
                return Ok(());
            }
            let m = &r["monitor"];
            let mut text = format!("Created {} ({})\n", field(m, "name"), field(m, "id"));
            if r["heartbeat_token"].is_string() {
                let id = field(m, "id");
                text.push_str(&format!(
                    "\nHeartbeat token  {}\nSigning secret   {}\nBoth are shown only once. Use the token like this:\n\n  \
                     export MONITORLY_HEARTBEAT_TOKEN=<token>\n  monitorly heartbeat run {id} -- your-command\n",
                    field(&r, "heartbeat_token"),
                    field(&r, "signing_secret"),
                ));
            }
            output::print(&text);
        }
        Monitors::Pause { monitors } => each(api, monitors, "pause", "Paused", json).await?,
        Monitors::Resume { monitors } => each(api, monitors, "resume", "Resumed", json).await?,
        Monitors::Check { monitors } => each(api, monitors, "check", "Check requested for", json).await?,
        Monitors::Delete { monitors, yes } => {
            let mut ids = Vec::new();
            for m in monitors {
                ids.push(api.monitor_id(m).await?);
            }
            confirm(&format!("Delete {} and all recorded history?", monitors.join(", ")), *yes)?;
            for (m, id) in monitors.iter().zip(&ids) {
                api.delete(&["monitors", id]).await?;
                if !json {
                    output::print(&format!("Deleted {m}\n"));
                }
            }
            if json {
                output::json(&json!({ "deleted": ids }));
            }
        }
    }
    Ok(())
}

async fn each(api: &Api, monitors: &[String], action: &str, done: &str, json: bool) -> Result<()> {
    // Every name is resolved first, so that a typo does not leave the list half done.
    let mut ids = Vec::new();
    for m in monitors {
        ids.push(api.monitor_id(m).await?);
    }
    let mut out = Vec::new();
    for (m, id) in monitors.iter().zip(&ids) {
        out.push(api.post(&["monitors", id, action], &json!({})).await?);
        if !json {
            output::print(&format!("{done} {m}\n"));
        }
    }
    if json {
        output::json(&json!({ "data": out }));
    }
    Ok(())
}

async fn lookup(api: &Api, collection: &str, what: &str, name: &str) -> Result<String> {
    let all = api.list(&[collection], &[]).await?;
    all.iter()
        .find(|v| v["id"] == name || v["name"] == name)
        .and_then(|v| v["id"].as_str())
        .map(str::to_owned)
        .ok_or_else(|| failure(exit::NOT_FOUND, format!("there is no {what} named `{name}`")))
}

async fn from_file(api: &Api, file: &Path, name: Option<&str>) -> Result<Value> {
    let invalid = |e: anyhow::Error| failure(exit::INVALID, format!("{}: {e:#}", file.display()));
    let doc = manifest::read(file).map_err(invalid)?;
    // A bare check carries its `type` at the top level.
    let mut doc =
        if doc["type"].is_string() { json!({ "name": name.unwrap_or_default(), "spec": doc }) } else { doc };
    if let Some(n) = name {
        doc["name"] = n.into();
    }
    if doc["name"].as_str().is_none_or(str::is_empty) {
        return Err(failure(2, "the file has no name; add one with --name"));
    }
    let e = manifest::entry(doc).map_err(invalid)?;
    let mut names = manifest::Names::default();
    let s = manifest::settings(&e.settings)?;
    if let Some(g) = &e.group {
        names.groups.insert(g.clone(), lookup(api, "groups", "group", g).await?);
    }
    for l in s.locations.iter().filter(|l| *l != "server") {
        names.agents.insert(l.clone(), lookup(api, "agents", "agent", l).await?);
    }
    for d in &s.depends_on {
        names.monitors.insert(d.clone(), api.monitor_id(d).await?);
    }
    manifest::body(&e, &names)
}

async fn from_flags(api: &Api, kind: &Create) -> Result<Value> {
    let (spec, c) = match kind {
        Create::Http { url, method, expect_status, contains, common } => {
            let assertions: Vec<Value> =
                contains.iter().map(|t| json!({"source": "body", "op": "contains", "value": t})).collect();
            let spec = json!({
                "type": "http", "url": url, "method": method.to_ascii_uppercase(),
                "expected_status": expect_status, "assertions": assertions,
            });
            (spec, common)
        }
        Create::Tcp { host, port, common } => (json!({"type": "tcp", "host": host, "port": port}), common),
        Create::Ping { host, common } => (json!({"type": "ping", "host": host}), common),
        Create::Heartbeat { every, cron, timezone, grace, require_signature, common } => {
            let spec = json!({
                "type": "heartbeat", "interval_secs": every.unwrap_or(0), "grace_secs": grace,
                "cron": cron, "timezone": timezone, "require_signature": require_signature,
            });
            (spec, common)
        }
    };
    body(api, spec, c).await
}

async fn body(api: &Api, spec: Value, c: &Common) -> Result<Value> {
    let spec = manifest::spec(&spec).map_err(|e| failure(exit::INVALID, format!("{e:#}")))?;
    let mut settings = json!({});
    if let Some(i) = c.interval {
        settings["interval_secs"] = i.into();
    }
    if let Some(t) = c.timeout {
        settings["timeout_ms"] = (u64::from(t) * 1000).into();
    }
    if c.allow_private {
        settings["allow_private"] = true.into();
    }
    if !c.locations.is_empty() {
        let mut ids = Vec::new();
        for l in &c.locations {
            ids.push(if l == "server" { l.clone() } else { lookup(api, "agents", "agent", l).await? });
        }
        settings["locations"] = ids.into();
    }
    let group = match &c.group {
        Some(g) => Some(lookup(api, "groups", "group", g).await?),
        None => None,
    };
    Ok(json!({
        "name": c.name, "description": c.description, "tags": c.tags, "group_id": group,
        "spec": spec, "settings": settings, "enabled": !c.paused,
    }))
}

fn incident_table(items: &[Value]) -> String {
    let rows: Vec<Vec<String>> = items
        .iter()
        .map(|i| {
            vec![
                field(i, "severity"),
                field(i, "status"),
                field(i, "title"),
                time(&i["started_at"]),
                field(i, "id"),
            ]
        })
        .collect();
    table(&["SEVERITY", "STATUS", "INCIDENT", "STARTED", "ID"], &rows)
}

pub async fn incidents(api: &Api, cmd: &Incidents, json: bool) -> Result<()> {
    let (incident, done) = match cmd {
        Incidents::List { resolved, all } => {
            let filter: &[(&str, &str)] = match (all, resolved) {
                (true, _) => &[],
                (_, true) => &[("state", "resolved")],
                _ => &[("state", "open")],
            };
            let items = api.list(&["incidents"], filter).await?;
            if json {
                output::json(&json!({ "data": items }));
            } else if items.is_empty() {
                output::print("No incidents.\n");
            } else {
                output::print(&incident_table(&items));
            }
            return Ok(());
        }
        Incidents::Create { title, message, severity, status, monitors, status_pages, notify } => {
            let mut ids = Vec::new();
            for m in monitors {
                ids.push(api.monitor_id(m).await?);
            }
            let body = json!({
                "title": title, "message": message, "severity": severity, "status": status,
                "monitor_ids": ids, "status_page_ids": status_pages, "notify_subscribers": notify,
            });
            (api.post(&["incidents"], &body).await?, "Created")
        }
        Incidents::Update { id, message, status, private, notify } => {
            let status = match status {
                Some(s) => s.clone(),
                None => field(&api.get(&["incidents", id]).await?, "status"),
            };
            let body = json!({"status": status, "message": message, "public": !private, "notify_subscribers": notify});
            (api.post(&["incidents", id, "updates"], &body).await?, "Updated")
        }
        Incidents::Resolve { id, message, notify } => {
            let body = json!({"status": "resolved", "message": message, "public": true, "notify_subscribers": notify});
            (api.post(&["incidents", id, "updates"], &body).await?, "Resolved")
        }
    };
    if json {
        output::json(&incident);
    } else {
        output::print(&format!("{done} {} ({})\n", field(&incident, "title"), field(&incident, "id")));
    }
    Ok(())
}

/// Returns whether the target is up.
pub async fn test(api: &Api, spec: &str, json: bool) -> Result<bool> {
    let doc = if spec.starts_with("http://") || spec.starts_with("https://") {
        json!({"type": "http", "url": spec})
    } else {
        manifest::read(Path::new(spec)).map_err(|e| failure(exit::INVALID, format!("{e:#}")))?
    };
    let (check, settings) = if doc["type"].is_string() {
        (doc, json!({}))
    } else {
        (doc["spec"].clone(), doc["settings"].clone())
    };
    let settings = if settings.is_null() { json!({}) } else { settings };
    let invalid = |e: anyhow::Error| failure(exit::INVALID, format!("{e:#}"));
    let body = json!({
        "spec": manifest::spec(&check).map_err(invalid)?,
        "settings": manifest::settings(&settings).map_err(invalid)?,
    });
    let r = api.post(&["monitors", "test"], &body).await?;
    if json {
        output::json(&r);
    } else {
        let mut rows = vec![
            ("Status", field(&r, "status")),
            ("Message", field(&r, "message")),
            ("Latency", latency(&r["latency_ms"])),
        ];
        if r["failure"].is_string() {
            rows.push(("Failure", field(&r, "failure")));
        }
        let mut text = pairs(&rows);
        for (k, v) in r["details"].as_object().into_iter().flatten() {
            text.push_str(&format!("  {}: {}\n", output::clean(k), output::clean(&v.to_string())));
        }
        output::print(&text);
    }
    Ok(r["status"] != "down")
}

pub async fn secrets(api: &Api, cmd: &Secrets, json: bool) -> Result<()> {
    match cmd {
        Secrets::List => {
            let all = api.list(&["secrets"], &[]).await?;
            if json {
                output::json(&json!({ "data": all }));
            } else if all.is_empty() {
                output::print("No secrets.\n");
            } else {
                let rows: Vec<Vec<String>> = all
                    .iter()
                    .map(|s| {
                        vec![
                            field(s, "name"),
                            field(s, "source"),
                            field(s, "version"),
                            ago(&s["last_used_at"]),
                            field(s, "description"),
                        ]
                    })
                    .collect();
                output::print(&table(&["NAME", "SOURCE", "VERSION", "USED", "DESCRIPTION"], &rows));
            }
        }
        Secrets::Set { name, description, server_env } => {
            let (source, value) = match server_env {
                Some(v) => ("env", v.clone()),
                None => ("value", read_secret(&format!("Value of {name}: "))?),
            };
            if value.is_empty() {
                return Err(failure(exit::INVALID, "the value is empty"));
            }
            let mut body = json!({"name": name, "source": source, "value": value});
            if let Some(d) = description {
                body["description"] = d.as_str().into();
            }
            let all = api.list(&["secrets"], &[]).await?;
            let existing = all.iter().find(|s| s["name"] == name.as_str()).and_then(|s| s["id"].as_str());
            let (r, done) = match existing {
                Some(id) => (api.patch(&["secrets", id], &body).await?, "Updated"),
                None => {
                    body["description"] = description.as_deref().unwrap_or_default().into();
                    (api.post(&["secrets"], &body).await?, "Created")
                }
            };
            if json {
                output::json(&r);
            } else {
                output::print(&format!("{done} {name}. Use it in checks as {{{{secret:{name}}}}}\n"));
            }
        }
    }
    Ok(())
}
