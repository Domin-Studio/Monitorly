//! `monitorly apply` and `monitorly export`.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};
use serde_json::{Value, json};

use crate::{
    api::{Api, exit, failure},
    confirm,
    manifest::{self, Entry, Format, Names},
    output,
};

pub struct Options {
    pub file: PathBuf,
    pub dry_run: bool,
    pub prune: bool,
    pub update_secrets: bool,
    pub yes: bool,
    pub json: bool,
}

#[derive(Default)]
struct Report {
    created: Vec<String>,
    updated: Vec<(String, Vec<String>)>,
    unchanged: Vec<String>,
    deleted: Vec<String>,
    failed: Vec<(String, String)>,
    /// Creation responses with values that are shown only once.
    heartbeats: Vec<Value>,
}

impl Report {
    fn json(&self, dry_run: bool) -> Value {
        json!({
            "dry_run": dry_run,
            "created": self.created,
            "updated": self.updated.iter().map(|(n, c)| json!({"name": n, "changes": c})).collect::<Vec<_>>(),
            "unchanged": self.unchanged,
            "deleted": self.deleted,
            "failed": self.failed.iter().map(|(n, e)| json!({"name": n, "error": e})).collect::<Vec<_>>(),
            "heartbeats": self.heartbeats,
        })
    }

    fn text(&self, dry_run: bool) -> String {
        let mut out = String::new();
        for n in &self.created {
            out.push_str(&format!("+ {}\n", output::clean(n)));
        }
        for (n, changes) in &self.updated {
            out.push_str(&format!("~ {}\n", output::clean(n)));
            for c in changes {
                out.push_str(&format!("    {}\n", output::clean(c)));
            }
        }
        for n in &self.deleted {
            out.push_str(&format!("- {}\n", output::clean(n)));
        }
        for h in &self.heartbeats {
            out.push_str(&format!(
                "\nHeartbeat monitor {} (shown only once)\n  token           {}\n  signing secret  {}\n",
                output::field(h, "name"),
                output::field(h, "heartbeat_token"),
                output::field(h, "signing_secret"),
            ));
        }
        let verb = if dry_run { " (dry run, nothing was changed)" } else { "" };
        out.push_str(&format!(
            "{} created, {} updated, {} deleted, {} unchanged{verb}\n",
            self.created.len(),
            self.updated.len(),
            self.deleted.len(),
            self.unchanged.len()
        ));
        out
    }
}

async fn names(api: &Api, monitors: &[Value], need_agents: bool) -> Result<Names> {
    let groups = api.list(&["groups"], &[]).await?;
    let agents = if need_agents { api.list(&["agents"], &[]).await? } else { vec![] };
    Ok(Names {
        monitors: Names::index(monitors),
        groups: Names::index(&groups),
        agents: Names::index(&agents),
    })
}

fn uses_agents(settings: &Value) -> bool {
    settings["locations"].as_array().into_iter().flatten().any(|l| l != "server")
}

/// References in the file must lead somewhere before anything is changed.
fn check_references(entries: &[Entry], names: &Names) -> Result<()> {
    let listed: HashSet<&str> = entries.iter().map(|e| e.name.as_str()).collect();
    for e in entries {
        let s = manifest::settings(&e.settings)?;
        for d in &s.depends_on {
            let known = listed.contains(d.as_str())
                || names.monitors.contains_key(d)
                || names.monitors.values().any(|id| id == d);
            if !known || *d == e.name {
                return Err(failure(
                    exit::INVALID,
                    format!("monitor `{}`: depends_on names `{d}`, which is not another monitor", e.name),
                ));
            }
        }
        for l in s.locations.iter().filter(|l| *l != "server") {
            if !names.agents.contains_key(l) && !names.agents.values().any(|id| id == l) {
                return Err(failure(
                    exit::INVALID,
                    format!("monitor `{}`: there is no agent named `{l}`", e.name),
                ));
            }
        }
    }
    Ok(())
}

pub async fn apply(api: &Api, o: &Options) -> Result<()> {
    let entries = manifest::read(&o.file)
        .and_then(manifest::entries)
        .map_err(|e| failure(exit::INVALID, format!("{}: {e:#}", o.file.display())))?;
    if o.prune && entries.is_empty() {
        return Err(failure(
            exit::INVALID,
            "the file lists no monitors, so --prune would delete all of them; delete them explicitly instead",
        ));
    }
    let existing = api.list(&["monitors"], &[]).await?;
    let mut names = names(api, &existing, entries.iter().any(|e| uses_agents(&e.settings))).await?;
    check_references(&entries, &names)?;

    let mut report = Report::default();
    let mut create = Vec::new();
    let mut update = Vec::new();
    for e in &entries {
        let same: Vec<&Value> = existing.iter().filter(|m| m["name"] == e.name.as_str()).collect();
        let current = match same[..] {
            [] => {
                create.push(e);
                continue;
            }
            [m] => m,
            _ => {
                return Err(failure(
                    exit::INVALID,
                    format!("several existing monitors are named `{}`; rename them first", e.name),
                ));
            }
        };
        let mut d = manifest::diff(&manifest::body(e, &names)?, current);
        if d.inline_secrets && o.update_secrets {
            d.changes.push("credentials".into());
        } else if d.inline_secrets {
            eprintln!(
                "note: `{}` contains credentials in plain text, which cannot be compared. Use {{{{secret:NAME}}}}, \
                 or pass --update-secrets to send them again.",
                e.name
            );
        }
        if d.changes.is_empty() {
            report.unchanged.push(e.name.clone())
        } else {
            update.push((e, current, d.changes))
        }
    }
    let wanted: HashSet<&str> = entries.iter().map(|e| e.name.as_str()).collect();
    let prune: Vec<&Value> = existing
        .iter()
        .filter(|m| o.prune && !m["name"].as_str().is_some_and(|n| wanted.contains(n)))
        .collect();

    if o.dry_run {
        report.created = create.iter().map(|e| e.name.clone()).collect();
        report.updated = update.into_iter().map(|(e, _, c)| (e.name.clone(), c)).collect();
        report.deleted = prune.iter().map(|m| output::field(m, "name")).collect();
        return finish(&report, o);
    }
    if !prune.is_empty() {
        let list: Vec<String> = prune.iter().map(|m| output::field(m, "name")).collect();
        confirm(&format!("Delete {} not in the file: {}?", list.len(), list.join(", ")), o.yes)?;
    }

    for g in entries.iter().filter_map(|e| e.group.as_ref()) {
        if !names.groups.contains_key(g) && !names.groups.values().any(|id| id == g) {
            let made = api
                .post(&["groups"], &json!({"name": g, "description": "", "position": 0}))
                .await
                .with_context(|| format!("could not create the group `{g}`"))?;
            names.groups.insert(g.clone(), made["id"].as_str().unwrap_or_default().to_owned());
        }
    }

    // Dependencies between new monitors are added once all of them exist.
    let mut later = Vec::new();
    for e in create {
        let mut b = manifest::body(e, &names)?;
        let known: HashSet<&String> = names.monitors.values().collect();
        if let Some(deps) = b["settings"]["depends_on"].as_array_mut() {
            let before = deps.len();
            deps.retain(|d| d.as_str().is_some_and(|d| known.contains(&d.to_owned())));
            if deps.len() < before {
                later.push(e);
            }
        }
        match api.post(&["monitors"], &b).await {
            Ok(r) => {
                names
                    .monitors
                    .insert(e.name.clone(), r["monitor"]["id"].as_str().unwrap_or_default().to_owned());
                if r["heartbeat_token"].is_string() {
                    report.heartbeats.push(json!({
                        "name": e.name,
                        "id": r["monitor"]["id"],
                        "heartbeat_token": r["heartbeat_token"],
                        "signing_secret": r["signing_secret"],
                    }));
                }
                report.created.push(e.name.clone());
            }
            Err(err) => report.failed.push((e.name.clone(), format!("{err:#}"))),
        }
    }
    for e in later {
        if let Some(id) = names.monitors.get(&e.name) {
            let b = json!({ "settings": manifest::body(e, &names)?["settings"] });
            if let Err(err) = api.patch(&["monitors", id], &b).await {
                report
                    .failed
                    .push((e.name.clone(), format!("created, but without its dependencies: {err:#}")));
            }
        }
    }
    for (e, current, changes) in update {
        let id = current["id"].as_str().unwrap_or_default();
        match api.patch(&["monitors", id], &manifest::body(e, &names)?).await {
            Ok(_) => report.updated.push((e.name.clone(), changes)),
            Err(err) => report.failed.push((e.name.clone(), format!("{err:#}"))),
        }
    }
    // Deleting while other changes failed could remove the replacement's predecessor.
    if report.failed.is_empty() {
        for m in prune {
            let name = output::field(m, "name");
            match api.delete(&["monitors", m["id"].as_str().unwrap_or_default()]).await {
                Ok(_) => report.deleted.push(name),
                Err(err) => report.failed.push((name, format!("{err:#}"))),
            }
        }
    }
    finish(&report, o)
}

fn finish(r: &Report, o: &Options) -> Result<()> {
    if o.json {
        output::json(&r.json(o.dry_run))
    } else {
        output::print(&r.text(o.dry_run))
    }
    if r.failed.is_empty() {
        return Ok(());
    }
    let list: Vec<String> = r.failed.iter().map(|(n, e)| format!("\n{n}: {e}")).collect();
    Err(failure(exit::FAILED, format!("{} could not be applied:{}", r.failed.len(), list.concat())))
}

pub async fn export(api: &Api, format: Option<Format>, file: Option<&Path>) -> Result<()> {
    let monitors = api.list(&["monitors"], &[]).await?;
    let names = names(api, &monitors, monitors.iter().any(|m| uses_agents(&m["settings"]))).await?;
    if names.monitors.len() < monitors.len() {
        eprintln!("warning: some monitors share a name; rename them before using this file with `apply`");
    }
    let mut entries = monitors.iter().map(|m| manifest::export(m, &names)).collect::<Result<Vec<_>>>()?;
    entries.sort_by(|a, b| a.name.cmp(&b.name));
    let format = format.unwrap_or_else(|| file.map_or(Format::Yaml, Format::of));
    let count = entries.len();
    let text = manifest::render(entries, format)?;
    match file {
        Some(f) => {
            std::fs::write(f, text).with_context(|| format!("could not write {}", f.display()))?;
            eprintln!("Wrote {count} monitors to {}", f.display());
        }
        None => output::print(&text),
    }
    Ok(())
}
