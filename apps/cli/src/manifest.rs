//! Monitors as files: the format of `apply` and `export`, and the comparison between the two sides.

use std::{collections::HashMap, path::Path};

use anyhow::{Context, Result, bail, ensure};
use clap::ValueEnum;
use monitorly_core::{MASK, check::CheckSpec, model::MonitorSettings};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

#[derive(Debug, Clone, Copy, PartialEq, ValueEnum)]
pub enum Format {
    Yaml,
    Json,
    Toml,
}

impl Format {
    /// YAML is the fallback because every JSON document is also valid YAML.
    pub fn of(path: &Path) -> Self {
        match path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() {
            Some("json") => Self::Json,
            Some("toml") => Self::Toml,
            _ => Self::Yaml,
        }
    }

    pub fn parse(self, text: &str) -> Result<Value> {
        Ok(match self {
            Self::Yaml => serde_yaml_ng::from_str(text)?,
            Self::Json => serde_json::from_str(text)?,
            Self::Toml => toml::from_str(text)?,
        })
    }
}

/// Reads a file, or standard input for `-`.
pub fn read(path: &Path) -> Result<Value> {
    let text = if path == Path::new("-") {
        std::io::read_to_string(std::io::stdin()).context("could not read standard input")?
    } else {
        std::fs::read_to_string(path).with_context(|| format!("could not read {}", path.display()))?
    };
    Format::of(path).parse(&text).with_context(|| format!("{} is not valid", path.display()))
}

/// One monitor. Names stand in for ids in `group`, `settings.depends_on` and `settings.locations`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// Left out, the monitor stays paused or running as it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    pub spec: Value,
    #[serde(default = "empty", skip_serializing_if = "is_empty")]
    pub settings: Value,
}

fn empty() -> Value {
    json!({})
}
fn is_empty(v: &Value) -> bool {
    v.as_object().is_none_or(Map::is_empty)
}

#[derive(Debug, Serialize)]
pub struct Document {
    pub monitors: Vec<Entry>,
}

/// Validates everything that needs no server, so that a typo never leaves half a file applied.
pub fn entries(doc: Value) -> Result<Vec<Entry>> {
    let Value::Object(mut doc) = doc else { bail!("expected a `monitors` list at the top level") };
    let Some(Value::Array(list)) = doc.remove("monitors") else {
        bail!("expected a `monitors` list at the top level")
    };
    if let Some(k) = doc.keys().next() {
        bail!("unknown key `{k}` at the top level; only `monitors` is expected");
    }
    let mut out: Vec<Entry> = Vec::with_capacity(list.len());
    for (i, v) in list.into_iter().enumerate() {
        let label = match v["name"].as_str() {
            Some(n) => format!("monitor `{n}`"),
            None => format!("monitor number {}", i + 1),
        };
        let e = entry(v).context(label)?;
        ensure!(
            !out.iter().any(|o| o.name == e.name),
            "monitor `{}` is listed twice; names must be unique",
            e.name
        );
        out.push(e);
    }
    Ok(out)
}

pub fn entry(v: Value) -> Result<Entry> {
    let mut e: Entry = serde_json::from_value(v)?;
    ensure!(!e.name.trim().is_empty(), "`name` is empty");
    if e.settings.is_null() {
        e.settings = empty();
    }
    spec(&e.spec)?;
    settings(&e.settings)?;
    Ok(e)
}

pub fn spec(v: &Value) -> Result<CheckSpec> {
    let s: CheckSpec = serde_json::from_value(v.clone()).context("`spec` is not valid")?;
    no_unknown_keys("spec", v, &serde_json::to_value(&s)?)?;
    s.validate().map_err(|e| anyhow::anyhow!("spec.{e}"))?;
    Ok(s)
}

pub fn settings(v: &Value) -> Result<MonitorSettings> {
    let s: MonitorSettings = serde_json::from_value(v.clone()).context("`settings` is not valid")?;
    no_unknown_keys("settings", v, &serde_json::to_value(&s)?)?;
    Ok(s)
}

/// The domain types ignore unknown fields for compatibility; in a file they are almost always typos.
fn no_unknown_keys(at: &str, given: &Value, known: &Value) -> Result<()> {
    match (given, known) {
        (Value::Object(g), Value::Object(k)) => g.iter().try_for_each(|(key, v)| {
            let known = k.get(key).with_context(|| format!("unknown setting `{at}.{key}`"))?;
            no_unknown_keys(&format!("{at}.{key}"), v, known)
        }),
        (Value::Array(g), Value::Array(k)) => g
            .iter()
            .zip(k)
            .enumerate()
            .try_for_each(|(i, (g, k))| no_unknown_keys(&format!("{at}[{i}]"), g, k)),
        _ => Ok(()),
    }
}

/// Lookups between the names used in files and the ids used by the API.
#[derive(Debug, Default)]
pub struct Names {
    pub monitors: HashMap<String, String>,
    pub groups: HashMap<String, String>,
    pub agents: HashMap<String, String>,
}

impl Names {
    pub fn index(items: &[Value]) -> HashMap<String, String> {
        items
            .iter()
            .filter_map(|v| Some((v["name"].as_str()?.to_owned(), v["id"].as_str()?.to_owned())))
            .collect()
    }

    fn resolve(map: &HashMap<String, String>, name: &str) -> String {
        map.get(name).cloned().unwrap_or_else(|| name.to_owned())
    }

    fn name_of(map: &HashMap<String, String>, id: &str) -> String {
        map.iter().find(|(_, v)| *v == id).map_or_else(|| id.to_owned(), |(k, _)| k.clone())
    }
}

/// The request body that makes a monitor match `e`. Names that do not exist yet stay as they are.
pub fn body(e: &Entry, names: &Names) -> Result<Value> {
    let mut s = settings(&e.settings)?;
    for d in &mut s.depends_on {
        *d = Names::resolve(&names.monitors, d);
    }
    for l in &mut s.locations {
        *l = Names::resolve(&names.agents, l);
    }
    let mut b = json!({
        "name": e.name,
        "description": e.description,
        "group_id": e.group.as_ref().map(|g| Names::resolve(&names.groups, g)),
        "tags": e.tags,
        "spec": spec(&e.spec)?,
        "settings": s,
    });
    if let Some(on) = e.enabled {
        b["enabled"] = on.into();
    }
    Ok(b)
}

#[derive(Debug, Default, PartialEq)]
pub struct Diff {
    /// Human-readable paths, never values that could be secret.
    pub changes: Vec<String>,
    /// Credentials written into the file cannot be compared: the server never returns them.
    pub inline_secrets: bool,
}

/// Compares the wanted state with a monitor returned by the API.
pub fn diff(want: &Value, have: &Value) -> Diff {
    let mut d = Diff::default();
    for key in ["description", "group_id", "enabled"] {
        if want.get(key).is_some_and(|w| *w != have[key]) {
            d.changes.push(key.into());
        }
    }
    if sorted(&want["tags"]) != sorted(&have["tags"]) {
        d.changes.push("tags".into());
    }

    let parse = |v: &Value| serde_json::from_value::<CheckSpec>(v.clone()).ok();
    match (parse(&want["spec"]), parse(&have["spec"])) {
        (Some(mut w), Some(mut h)) => {
            d.inline_secrets = hide_inline_secrets(&mut w, &mut h);
            // Serialising plain data cannot fail.
            let (w, h) =
                (serde_json::to_value(w).unwrap_or_default(), serde_json::to_value(h).unwrap_or_default());
            compare("spec", &w, &h, &mut |path, _, _| d.changes.push(path.to_owned()));
        }
        _ => d.changes.push("spec".into()),
    }

    let full = |v: &Value| {
        let s: MonitorSettings = serde_json::from_value(v.clone()).unwrap_or_default();
        let mut v = serde_json::to_value(s).unwrap_or_default();
        for set in ["depends_on", "locations"] {
            v[set] = sorted(&v[set]);
        }
        v
    };
    compare("settings", &full(&want["settings"]), &full(&have["settings"]), &mut |path, w, h| {
        let scalar = !(w.is_array() || w.is_object() || h.is_array() || h.is_object());
        d.changes.push(if scalar { format!("{path}: {h} -> {w}") } else { path.to_owned() });
    });
    d
}

fn sorted(v: &Value) -> Value {
    let mut a: Vec<Value> = v.as_array().cloned().unwrap_or_default();
    a.sort_by_key(Value::to_string);
    a.dedup();
    Value::Array(a)
}

fn compare(path: &str, w: &Value, h: &Value, out: &mut dyn FnMut(&str, &Value, &Value)) {
    match (w, h) {
        (Value::Object(a), Value::Object(b)) if a.get("type") == b.get("type") => {
            let extra = b.keys().filter(|k| !a.contains_key(*k));
            for k in a.keys().chain(extra) {
                compare(&format!("{path}.{k}"), &w[k.as_str()], &h[k.as_str()], out);
            }
        }
        _ if w != h => out(path, w, h),
        _ => {}
    }
}

/// Blanks credentials given in plain text where the server holds a stored secret in the same place.
fn hide_inline_secrets(want: &mut CheckSpec, have: &mut CheckSpec) -> bool {
    let (w, h) = (want.sensitive_fields_mut(), have.sensitive_fields_mut());
    if w.iter().map(|(l, _)| l).ne(h.iter().map(|(l, _)| l)) {
        return false;
    }
    let mut found = false;
    for ((_, w), (_, h)) in w.into_iter().zip(h) {
        let inline = !w.is_empty() && !w.contains("{{secret:");
        if inline && (h.contains("{{secret:") || h.contains(MASK)) {
            found = true;
            w.clear();
            h.clear();
        }
    }
    found
}

/// Describes an existing monitor in the file format, leaving out everything that is a default.
pub fn export(m: &Value, names: &Names) -> Result<Entry> {
    let name = m["name"].as_str().context("a monitor has no name")?.to_owned();
    let mut sp = m["spec"].clone();
    minimise(&mut sp, &|v| {
        serde_json::from_value::<CheckSpec>(v).ok().and_then(|s| serde_json::to_value(s).ok())
    });
    let mut st: MonitorSettings = serde_json::from_value(m["settings"].clone())
        .with_context(|| format!("the settings of `{name}` could not be understood"))?;
    for d in &mut st.depends_on {
        *d = Names::name_of(&names.monitors, d);
    }
    for l in &mut st.locations {
        *l = Names::name_of(&names.agents, l);
    }
    let mut st = serde_json::to_value(st)?;
    minimise(&mut st, &|v| {
        serde_json::from_value::<MonitorSettings>(v).ok().and_then(|s| serde_json::to_value(s).ok())
    });
    let tags = m["tags"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_owned);
    Ok(Entry {
        name,
        description: m["description"].as_str().unwrap_or_default().to_owned(),
        group: m["group_id"].as_str().map(|g| Names::name_of(&names.groups, g)),
        tags: tags.collect(),
        enabled: (m["enabled"] == false).then_some(false),
        spec: sp,
        settings: st,
    })
}

/// Removes every key whose absence means the same. `canonical` expands defaults, or fails.
fn minimise(v: &mut Value, canonical: &dyn Fn(Value) -> Option<Value>) {
    fn paths(v: &Value, at: &str, out: &mut Vec<String>) {
        let children: Vec<(String, &Value)> = match v {
            Value::Object(o) => o
                .iter()
                .map(|(k, v)| (format!("{at}/{}", k.replace('~', "~0").replace('/', "~1")), v))
                .collect(),
            Value::Array(a) => a.iter().enumerate().map(|(i, v)| (format!("{at}/{i}"), v)).collect(),
            _ => return,
        };
        for (p, c) in children {
            if v.is_object() {
                out.push(p.clone());
            }
            paths(c, &p, out);
        }
    }
    let Some(full) = canonical(v.clone()) else { return };
    let mut all = Vec::new();
    paths(v, "", &mut all);
    for p in all {
        let Some((parent, key)) = p.rsplit_once('/') else { continue };
        let key = key.replace("~1", "/").replace("~0", "~");
        let mut smaller = v.clone();
        let removed =
            smaller.pointer_mut(parent).and_then(Value::as_object_mut).and_then(|o| o.remove(&key)).is_some();
        if removed && canonical(smaller.clone()).as_ref() == Some(&full) {
            *v = smaller;
        }
    }
}

pub fn render(entries: Vec<Entry>, format: Format) -> Result<String> {
    fn has_null(v: &Value) -> bool {
        match v {
            Value::Null => true,
            Value::Array(a) => a.iter().any(has_null),
            Value::Object(o) => o.values().any(has_null),
            _ => false,
        }
    }
    if format == Format::Toml
        && let Some(e) = entries.iter().find(|e| has_null(&e.spec) || has_null(&e.settings))
    {
        bail!("`{}` switches a default off, which TOML cannot express; export as YAML or JSON", e.name);
    }
    let doc = Document { monitors: entries };
    Ok(match format {
        Format::Yaml => serde_yaml_ng::to_string(&doc)?,
        Format::Json => serde_json::to_string_pretty(&doc)? + "\n",
        Format::Toml => toml::to_string(&doc)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = r#"
monitors:
  - name: Website
    group: Web
    tags: [prod, eu]
    spec: { type: http, url: "https://example.com" }
    settings: { interval_secs: 30 }
"#;

    fn parse(yaml: &str) -> Result<Vec<Entry>> {
        entries(Format::Yaml.parse(yaml)?)
    }

    /// What the API would return after creating `e`.
    fn stored(e: &Entry, names: &Names) -> Value {
        let mut b = body(e, names).unwrap();
        b["id"] = "mon_1".into();
        if b.get("enabled").is_none() {
            b["enabled"] = true.into();
        }
        b
    }

    fn names() -> Names {
        let map = |n: &str, id: &str| HashMap::from([(n.to_owned(), id.to_owned())]);
        Names {
            monitors: map("Database", "mon_9"),
            groups: map("Web", "grp_1"),
            agents: map("rack-1", "agt_1"),
        }
    }

    #[test]
    fn applied_state_has_no_differences() {
        let e = parse(FILE).unwrap().remove(0);
        let mut have = stored(&e, &names());
        assert_eq!(have["group_id"], "grp_1");
        assert_eq!(diff(&body(&e, &names()).unwrap(), &have), Diff::default());
        have["tags"] = json!(["eu", "prod"]);
        have["enabled"] = false.into();
        assert_eq!(diff(&body(&e, &names()).unwrap(), &have), Diff::default());
    }

    #[test]
    fn differences_are_named() {
        let e = parse(FILE).unwrap().remove(0);
        let mut have = stored(&e, &names());
        have["spec"]["url"] = "https://old.example.com".into();
        have["settings"]["interval_secs"] = 60.into();
        have["settings"]["retries"] = 3.into();
        have["group_id"] = Value::Null;
        let d = diff(&body(&e, &names()).unwrap(), &have);
        assert_eq!(
            d.changes,
            ["group_id", "spec.url", "settings.interval_secs: 60 -> 30", "settings.retries: 3 -> 1"]
        );
    }

    #[test]
    fn inline_credentials_are_compared_by_presence_and_never_shown() {
        let yaml = |v: &str| {
            format!(
                "monitors: [{{name: A, spec: {{type: http, url: 'https://x.com', auth: {{kind: bearer, token: '{v}'}}}}}}]"
            )
        };
        let e = parse(&yaml("hunter22")).unwrap().remove(0);
        let mut have = stored(&e, &names());
        have["spec"]["auth"]["token"] = "{{secret:auto_1}}".into();
        let d = diff(&body(&e, &names()).unwrap(), &have);
        assert!(d.inline_secrets && d.changes.is_empty());
        // A reference to a different secret is a real change.
        let e = parse(&yaml("{{secret:other}}")).unwrap().remove(0);
        let d = diff(&body(&e, &names()).unwrap(), &have);
        assert_eq!(d.changes, ["spec.auth.token"]);
    }

    #[test]
    fn mistakes_are_found_before_anything_is_sent() {
        for (bad, hint) in [
            ("[]", "monitors"),
            ("monitors: []\nmonitor: []", "`monitor`"),
            ("monitors: [{spec: {type: http, url: 'https://x.com'}}]", "number 1"),
            ("monitors: [{name: A, spec: {type: http, url: 'ftp://x.com'}}]", "spec.url"),
            ("monitors: [{name: A, spec: {type: http, url: 'https://x.com', methd: GET}}]", "spec.methd"),
            ("monitors: [{name: A, spec: {type: htp}}]", "htp"),
            ("monitors: [{name: A, intervl: 3, spec: {type: http, url: 'https://x.com'}}]", "intervl"),
            (
                "monitors: [{name: A, spec: {type: http, url: 'https://x.com'}, settings: {interval: 3}}]",
                "settings.interval",
            ),
        ] {
            let e = format!("{:#}", parse(bad).unwrap_err());
            assert!(e.contains(hint), "{bad}: {e}");
        }
        let twice = format!("{FILE}  - name: Website\n    spec: {{ type: ping, host: a }}\n");
        assert!(parse(&twice).unwrap_err().to_string().contains("twice"));
    }

    #[test]
    fn export_is_minimal_and_applies_cleanly_in_every_format() {
        let e = parse(
            "monitors: [{name: A, enabled: false, spec: {type: steps, steps: [{name: s, request: {url: 'https://x.com', method: POST}}]}, \
             settings: {locations: [rack-1], depends_on: [Database]}}]",
        )
        .unwrap()
        .remove(0);
        let have = stored(&e, &names());
        let out = export(&have, &names()).unwrap();
        assert_eq!(
            out.spec,
            json!({"type":"steps","steps":[{"name":"s","request":{"method":"POST","url":"https://x.com"}}]})
        );
        assert_eq!(out.settings, json!({"locations":["rack-1"],"depends_on":["Database"]}));
        for f in [Format::Yaml, Format::Json, Format::Toml] {
            let text = render(vec![out.clone()], f).unwrap();
            let again = entries(f.parse(&text).unwrap()).unwrap().remove(0);
            assert_eq!(diff(&body(&again, &names()).unwrap(), &have), Diff::default(), "{text}");
        }
    }

    #[test]
    fn switched_off_defaults_survive_or_are_reported() {
        let e =
            parse("monitors: [{name: A, spec: {type: http, url: 'https://x.com', cert_warn_days: null}}]")
                .unwrap()
                .remove(0);
        let have = stored(&e, &names());
        let out = export(&have, &names()).unwrap();
        assert_eq!(out.spec["cert_warn_days"], Value::Null);
        assert!(render(vec![out.clone()], Format::Yaml).unwrap().contains("cert_warn_days: null"));
        assert!(render(vec![out], Format::Toml).unwrap_err().to_string().contains("TOML"));
    }
}
