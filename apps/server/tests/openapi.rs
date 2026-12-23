//! Keeps `docs/openapi.yaml` true: it lists exactly the routes of the server, and real answers match
//! the documented schemas.

mod common;

use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

use common::*;
use reqwest::Method;
use serde_json::{Value, json};

const METHODS: &[&str] = &["get", "post", "put", "patch", "delete", "head", "options", "trace"];

fn read(path: &str) -> String {
    std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(path)).unwrap()
}

fn document() -> Value {
    serde_yaml_ng::from_str(&read("../../docs/openapi.yaml")).expect("docs/openapi.yaml is valid YAML")
}

/// Every operation as (method, path, definition).
fn operations(doc: &Value) -> Vec<(String, String, &Value)> {
    let mut all = vec![];
    for (path, item) in doc["paths"].as_object().unwrap() {
        for (method, op) in item.as_object().unwrap() {
            assert!(METHODS.contains(&method.as_str()), "{path}: `{method}` is not a method");
            all.push((method.clone(), path.clone(), op));
        }
    }
    all
}

// ---------------------------------------------------------------------------------------------
// Route tables

/// The arguments between the parenthesis that `text` starts with and its partner.
fn arguments(text: &str) -> &str {
    let (mut depth, mut quoted, mut escaped) = (0, false, false);
    for (i, c) in text.char_indices() {
        match c {
            _ if escaped => escaped = false,
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            '(' if !quoted => depth += 1,
            ')' if !quoted => {
                depth -= 1;
                if depth == 0 {
                    return &text[1..i];
                }
            }
            _ => {}
        }
    }
    panic!("unbalanced parentheses in the route table");
}

/// Calls that are chained at the top level of an expression: `.route(..)`, `get(..)`, `.post(..)`.
fn calls(text: &str) -> Vec<(&str, &str)> {
    let mut found = vec![];
    let mut at = 0;
    while let Some(open) = text[at..].find('(').map(|i| i + at) {
        let name = text[at..open].trim_end();
        let name = &name[name.rfind(|c: char| !c.is_alphanumeric() && c != '_').map_or(0, |i| i + 1)..];
        let args = arguments(&text[open..]);
        found.push((name, args));
        at = open + args.len() + 2;
    }
    found
}

/// Routes of a router expression. `named` finds the expression behind a function or a variable.
fn collect<'a>(
    expression: &'a str,
    prefix: &str,
    named: &dyn Fn(&str) -> &'a str,
    out: &mut BTreeSet<(String, String)>,
) {
    for (name, args) in calls(expression) {
        let literal = || {
            let (path, rest) = args.trim_start().strip_prefix('"').and_then(|a| a.split_once('"')).unwrap();
            (path, rest.trim_start().strip_prefix(',').unwrap())
        };
        match name {
            "route" => {
                let (path, handlers) = literal();
                let path = format!("{prefix}{}", if path == "/" && !prefix.is_empty() { "" } else { path });
                let mut methods = 0;
                for (method, _) in calls(handlers) {
                    match method {
                        "layer" => {}
                        m if METHODS.contains(&m) => {
                            out.insert((m.to_owned(), path.clone()));
                            methods += 1;
                        }
                        m => panic!("{path}: this test does not know `{m}(..)`"),
                    }
                }
                assert!(methods > 0, "{path}: no method");
            }
            "nest" => {
                let (path, inner) = literal();
                collect(named(inner), &format!("{prefix}{path}"), named, out);
            }
            "merge" => collect(named(args), prefix, named, out),
            _ => {}
        }
    }
}

/// Source without comments, so that they cannot be mistaken for routes.
fn code(path: &str) -> String {
    read(path).lines().filter(|l| !l.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n")
}

fn served() -> BTreeSet<(String, String)> {
    let mut out = BTreeSet::new();
    let api = code("src/api/mod.rs");
    let function = |call: &str| -> &str {
        let name = call.trim().trim_end_matches(',').trim_end_matches("()");
        let start = api.find(&format!("fn {name}(")).unwrap_or_else(|| panic!("no function {name}"));
        let body = &api[start..];
        &body[..body.find("\n}").unwrap()]
    };
    collect(function("router"), "", &function, &mut out);
    let setup = code("src/setup.rs");
    let variable = |name: &str| -> &str {
        let name = name.trim().trim_end_matches(',');
        let start = setup.find(&format!("let {name} = Router::new()")).unwrap_or_else(|| panic!("no {name}"));
        &setup[start..start + setup[start..].find(";\n").unwrap()]
    };
    collect(variable("router"), "", &variable, &mut out);
    out
}

#[test]
fn the_route_table_is_read_correctly() {
    let inner = "Router::new().route(\"/\", get(a::b).patch(c))\n.route(\n \"/x/{id}\",\n get(|| async { f(1) })\n .delete(d),\n)";
    let outer = "Router::new().nest(\"/api\", inner()).merge(inner()).route(\"/(\", post(p).layer(l(2)))";
    let mut out = BTreeSet::new();
    collect(outer, "", &|_| inner, &mut out);
    let found: Vec<String> = out.iter().map(|(m, p)| format!("{m} {p}")).collect();
    let expected =
        ["delete /api/x/{id}", "delete /x/{id}", "get /", "get /api", "get /api/x/{id}", "get /x/{id}"];
    assert_eq!(found[..6], expected);
    assert_eq!(found[6..], ["patch /", "patch /api", "post /("]);
}

#[test]
fn every_route_is_documented_and_nothing_else() {
    let doc = document();
    let documented: BTreeSet<_> = operations(&doc).into_iter().map(|(m, p, _)| (m, p)).collect();
    let served = served();
    assert!(served.len() > 150, "only {} routes found, the parser is broken", served.len());
    let list = |a: &BTreeSet<(String, String)>, b: &BTreeSet<(String, String)>| -> String {
        a.difference(b).map(|(m, p)| format!("\n  {} {p}", m.to_uppercase())).collect()
    };
    let (missing, stale) = (list(&served, &documented), list(&documented, &served));
    assert!(
        missing.is_empty() && stale.is_empty(),
        "docs/openapi.yaml differs from the routes.\nNot documented:{missing}\nDocumented but not served:{stale}"
    );
}

// ---------------------------------------------------------------------------------------------
// The document itself

fn walk<'a>(v: &'a Value, at: &str, f: &mut dyn FnMut(&str, &'a Value)) {
    f(at, v);
    match v {
        Value::Object(o) => o.iter().for_each(|(k, v)| walk(v, &format!("{at}/{k}"), f)),
        Value::Array(a) => a.iter().enumerate().for_each(|(i, v)| walk(v, &format!("{at}/{i}"), f)),
        _ => {}
    }
}

#[test]
fn references_resolve_and_names_are_unique() {
    let doc = document();
    let mut problems = vec![];
    let mut used = BTreeSet::new();
    walk(&doc, "", &mut |at, v| {
        let mapping = v["discriminator"]["mapping"].as_object().into_iter().flat_map(|m| m.values());
        for target in v.get("$ref").into_iter().chain(mapping).filter_map(Value::as_str) {
            used.insert(target.to_owned());
            if target.strip_prefix('#').and_then(|p| doc.pointer(p)).is_none() {
                problems.push(format!("{at}: {target} does not exist"));
            }
        }
    });
    for (kind, entries) in doc["components"].as_object().unwrap() {
        for name in entries.as_object().unwrap().keys().filter(|_| kind != "securitySchemes") {
            if !used.contains(&format!("#/components/{kind}/{name}")) {
                problems.push(format!("components/{kind}/{name} is not used"));
            }
        }
    }
    let schemes = doc["components"]["securitySchemes"].as_object().unwrap();
    let tags: BTreeSet<_> = doc["tags"].as_array().unwrap().iter().map(|t| t["name"].as_str()).collect();
    let mut ids = BTreeSet::new();
    for (method, path, op) in operations(&doc) {
        let id = op["operationId"].as_str().unwrap_or_default();
        if id.is_empty() || !ids.insert(id) {
            problems.push(format!("{method} {path}: operationId `{id}` is missing or taken"));
        }
        for tag in op["tags"].as_array().unwrap() {
            if !tags.contains(&tag.as_str()) {
                problems.push(format!("{method} {path}: unknown tag {tag}"));
            }
        }
        let security = op["security"].as_array().unwrap_or_else(|| panic!("{method} {path}: no security"));
        for name in security.iter().flat_map(|s| s.as_object().unwrap().keys()) {
            if !schemes.contains_key(name) {
                problems.push(format!("{method} {path}: unknown security scheme {name}"));
            }
        }
        let parameters: Vec<&Value> = op["parameters"].as_array().into_iter().flatten().collect();
        let in_path: BTreeSet<_> = parameters
            .iter()
            .map(|p| p["$ref"].as_str().map_or(*p, |r| doc.pointer(&r[1..]).unwrap_or(p)))
            .filter(|p| p["in"] == "path")
            .map(|p| p["name"].as_str().unwrap())
            .collect();
        let expected: BTreeSet<_> = path.split(['{', '}']).skip(1).step_by(2).collect();
        if in_path != expected {
            problems.push(format!("{method} {path}: documents the path parameters {in_path:?}"));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn examples_match_their_schemas() {
    let spec = Spec::load();
    let mut checked = 0;
    let mut problems = vec![];
    walk(&spec.doc["paths"], "/paths", &mut |at, v| {
        if let (Some(example), Some(schema)) = (v.get("example"), v.get("schema")) {
            checked += 1;
            problems.extend(spec.errors(schema, example).into_iter().map(|e| format!("{at}: {e}")));
        }
    });
    walk(&spec.doc["components"]["responses"], "/components/responses", &mut |at, v| {
        if let (Some(example), Some(schema)) = (v.get("example"), v.get("schema")) {
            checked += 1;
            problems.extend(spec.errors(schema, example).into_iter().map(|e| format!("{at}: {e}")));
        }
    });
    assert!(checked > 25, "{checked}");
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

// ---------------------------------------------------------------------------------------------
// Real answers

struct Spec {
    doc: Value,
    /// The components, with objects closed: a field the document does not mention is an error here,
    /// although clients are told to expect new ones.
    components: Value,
}

fn close(v: &mut Value) {
    match v {
        Value::Object(o) => {
            o.values_mut().for_each(close);
            if o.get("properties").is_some_and(Value::is_object) && !o.contains_key("additionalProperties") {
                o.insert("additionalProperties".into(), false.into());
            }
        }
        Value::Array(a) => a.iter_mut().for_each(close),
        _ => {}
    }
}

impl Spec {
    fn load() -> Self {
        let doc = document();
        let mut components = json!({ "schemas": doc["components"]["schemas"] });
        close(&mut components);
        Self { doc, components }
    }

    fn errors(&self, schema: &Value, value: &Value) -> Vec<String> {
        let mut root = schema.clone();
        close(&mut root);
        root["components"] = self.components.clone();
        let validator = jsonschema::draft202012::new(&root).expect("a valid schema");
        validator.iter_errors(value).map(|e| format!("at `{}`: {e}", e.instance_path())).collect()
    }

    fn resolve<'a>(&'a self, v: &'a Value) -> &'a Value {
        v["$ref"].as_str().map_or(v, |r| self.doc.pointer(&r[1..]).unwrap())
    }
}

/// Calls operations by their documented path and checks both directions against the document.
struct Checker {
    spec: Spec,
    seen: std::sync::Mutex<BTreeMap<String, BTreeSet<u16>>>,
    problems: std::sync::Mutex<Vec<String>>,
}

impl Checker {
    fn new() -> Self {
        Self { spec: Spec::load(), seen: Default::default(), problems: Default::default() }
    }

    /// `target` is `METHOD /path?query` with the path as documented; `ids` fill the parameters after
    /// `{org}`.
    async fn call(&self, who: &User, target: &str, ids: &[&str], body: Option<Value>) -> Reply {
        let (method, rest) = target.split_once(' ').unwrap();
        let (path, query) = rest.split_once('?').map_or((rest, None), |(p, q)| (p, Some(q)));
        let full = match path.strip_prefix("ORG") {
            Some(p) => format!("/api/v1/orgs/{{org}}{p}"),
            None if path.starts_with('~') => path[1..].to_owned(),
            None => format!("/api/v1{path}"),
        };
        let op = &self.spec.doc["paths"][&full][method.to_lowercase()];
        assert!(op.is_object(), "{method} {full} is not documented");
        let mut url = full.replace("{org}", &who.org);
        for id in ids {
            let (start, end) = (url.find('{').unwrap(), url.find('}').unwrap());
            url.replace_range(start..=end, id);
        }
        assert!(!url.contains('{'), "{target}: a path parameter is missing");
        for name in query.into_iter().flat_map(|q| q.split('&')).map(|p| p.split('=').next().unwrap()) {
            let known = op["parameters"].as_array().into_iter().flatten().map(|p| self.spec.resolve(p));
            assert!(
                known.clone().any(|p| p["in"] == "query" && p["name"] == name),
                "{target}: the parameter `{name}` is not documented"
            );
        }
        let url = format!("~{url}{}", query.map(|q| format!("?{q}")).unwrap_or_default());
        let mut request = who.request(Method::from_bytes(method.as_bytes()).unwrap(), &url);
        if let Some(b) = &body {
            request = request.json(b);
        }
        let reply = who.send(request).await;
        if let Some(b) = body.filter(|_| reply.status < 400) {
            let schema = &op["requestBody"]["content"]["application/json"]["schema"];
            assert!(schema.is_object(), "{target}: the request body is not documented");
            self.report(target, "request", self.spec.errors(schema, &b));
        }
        self.answer(target, op, &reply);
        self.seen
            .lock()
            .unwrap()
            .entry(op["operationId"].as_str().unwrap().to_owned())
            .or_default()
            .insert(reply.status);
        reply
    }

    fn answer(&self, target: &str, op: &Value, reply: &Reply) {
        let status = reply.status.to_string();
        // Failures that every operation can have are documented once, as `default`.
        let default = op["responses"].get("default").filter(|_| reply.status >= 500);
        let Some(response) = op["responses"].get(&status).or(default) else {
            return self.report(
                target,
                "answer",
                vec![format!("status {status} is not documented: {}", reply.text)],
            );
        };
        let response = self.spec.resolve(response);
        let Some(content) = response["content"].as_object() else {
            if !reply.text.is_empty() {
                self.report(target, "answer", vec![format!("{status} has a body: {}", reply.text)]);
            }
            return;
        };
        let kind = reply.headers.get("content-type").and_then(|v| v.to_str().ok()).unwrap_or_default();
        let kind = kind.split(';').next().unwrap();
        let documented =
            content.get(kind).or_else(|| content.get("image/*").filter(|_| kind.starts_with("image/")));
        let Some(media) = documented else {
            return self.report(
                target,
                "answer",
                vec![format!("{status} has the type `{kind}`: {}", reply.text)],
            );
        };
        if kind == "application/json" {
            let value = reply.json();
            let errors = self.spec.errors(&media["schema"], &value);
            self.report(target, &format!("{status} answer"), errors);
        }
    }

    fn report(&self, target: &str, what: &str, errors: Vec<String>) {
        self.problems.lock().unwrap().extend(errors.into_iter().map(|e| {
            // Some messages repeat the whole answer.
            format!("{target}, {what}: {e}").chars().take(900).collect()
        }));
    }

    #[track_caller]
    fn finish(self) {
        let problems = self.problems.into_inner().unwrap();
        assert!(problems.is_empty(), "{} differences:\n{}", problems.len(), problems.join("\n"));
    }
}

fn id(v: &Value) -> String {
    v["id"].as_str().unwrap_or_else(|| panic!("no id in {v}")).to_owned()
}

#[tokio::test(flavor = "multi_thread")]
async fn setup_answers_as_documented() {
    let dir = tempfile::tempdir().unwrap();
    let url = new_database(dir.path()).await;
    let server = Instance::start(config(dir.path(), Some(url))).await;
    let (c, anyone) = (Checker::new(), User::anonymous(&server.url));
    c.call(&anyone, "GET /setup", &[], None).await.ok();
    c.call(&anyone, "GET ~/healthz", &[], None).await.ok();
    assert_eq!(c.call(&anyone, "GET ~/readyz", &[], None).await.status, 503);
    c.call(&anyone, "GET /me", &[], None).await.fails(503, "unavailable");
    let db = json!({ "token": SETUP_TOKEN, "database_url": "postgres://nobody:x@127.0.0.1:1/x" });
    c.call(&anyone, "POST /setup/test-database", &[], Some(db)).await.ok();
    let smtp = json!({
        "token": SETUP_TOKEN,
        "smtp": { "host": "127.0.0.1", "port": 1, "encryption": "none", "username": "", "password": "", "from": "monitor@example.com" },
        "to": "admin@example.com",
    });
    c.call(&anyone, "POST /setup/test-email", &[], Some(smtp)).await.ok();
    let mut wrong = setup_body();
    wrong["token"] = "wrong".into();
    c.call(&anyone, "POST /setup", &[], Some(wrong)).await.fails(422, "validation_failed");
    c.call(&anyone, "POST /setup", &[], Some(setup_body())).await.ok();
    wait_ready(&server.url).await;
    c.call(&anyone, "GET /setup", &[], None).await.ok();
    c.call(&anyone, "GET ~/readyz", &[], None).await.ok();
    server.stop().await;
    c.finish();
}

#[tokio::test(flavor = "multi_thread")]
async fn answers_match_the_documentation() {
    let w = world().await;
    let (c, me) = (Checker::new(), &w.owner);
    let anyone = User::anonymous(&me.base);
    let site = Site::start().await;

    // Accounts and the organisation.
    c.call(&anyone, "GET /auth/config", &[], None).await.ok();
    let login = json!({ "email": "owner@example.com", "password": PASSWORD });
    let second = c.call(&anyone, "POST /auth/login", &[], Some(login)).await;
    let second = User { cookie: Some(session_cookie(&second)), ..me.clone() };
    let wrong = json!({ "email": "owner@example.com", "password": "wrong" });
    c.call(&anyone, "POST /auth/login", &[], Some(wrong)).await.fails(401, "invalid_credentials");
    c.call(&anyone, "GET /me", &[], None).await.fails(401, "unauthenticated");
    c.call(me, "GET /me", &[], None).await.ok();
    c.call(me, "PATCH /me", &[], Some(json!({ "name": "Olive", "timezone": "Europe/Berlin" }))).await.ok();
    c.call(me, "GET /me/sessions", &[], None).await.ok();
    c.call(me, "POST /me/totp/start", &[], Some(json!({ "password": PASSWORD }))).await.ok();
    c.call(&second, "POST /auth/logout", &[], None).await.ok();
    c.call(me, "GET ORG", &[], None).await.ok();
    c.call(me, "PATCH ORG", &[], Some(json!({ "name": "Example" }))).await.ok();
    c.call(me, "GET ORG/members", &[], None).await.ok();
    let invite = json!({ "email": "new@example.com", "role": "viewer" });
    c.call(me, "POST ORG/invitations", &[], Some(invite)).await.ok();
    c.call(me, "GET ORG/invitations", &[], None).await.ok();
    let token = json!({ "name": "Reader", "scopes": ["monitors:read"], "expires_at": monitorly_core::now_ms() + 86_400_000 });
    let token = c.call(me, "POST ORG/api-tokens", &[], Some(token)).await.ok();
    let reader = me.with_token(token["token"].as_str().unwrap());
    c.call(me, "GET ORG/api-tokens", &[], None).await.ok();
    c.call(&reader, "GET /me", &[], None).await.ok();
    c.call(&reader, "GET ORG/secrets", &[], None).await.fails(403, "forbidden");
    let foreign = User { org: "org_missing".into(), ..me.clone() };
    c.call(&foreign, "GET ORG/monitors", &[], None).await.fails(404, "not_found");

    // Monitors: an outage gives results, periods, events and an incident.
    let settings = json!({ "interval_secs": 604_800, "retries": 0, "allow_private": true });
    let group = id(&c.call(me, "POST ORG/groups", &[], Some(json!({ "name": "Shop" }))).await.ok());
    c.call(me, "PATCH ORG/groups/{id}", &[&group], Some(json!({ "name": "Web shop" }))).await.ok();
    c.call(me, "GET ORG/groups", &[], None).await.ok();
    let spec = json!({ "type": "http", "url": site.url, "assertions": [{ "source": "status", "op": "equals", "value": "200" }] });
    let test = json!({ "spec": spec, "settings": { "allow_private": true } });
    c.call(me, "POST ORG/monitors/test", &[], Some(test)).await.ok();
    let body = json!({ "name": "Shop", "group_id": group, "tags": ["production"], "spec": spec, "settings": settings });
    let shop = id(&c.call(me, "POST ORG/monitors", &[], Some(body)).await.ok()["monitor"]);
    let bad = json!({ "name": "", "spec": { "type": "tcp", "host": "example.com", "port": 1 } });
    c.call(me, "POST ORG/monitors", &[], Some(bad)).await.fails(422, "validation_failed");
    c.call(me, "POST ORG/monitors", &[], Some(json!({ "name": "x" }))).await.fails(400, "bad_request");
    me.check_until(&shop, "up").await;
    site.set(500);
    me.check_until(&shop, "down").await;
    eventually("the results are stored", 20, || async {
        let r = me.get(&format!("ORG/monitors/{shop}/results?status=down")).await.ok();
        r["data"].as_array().is_some_and(|d| !d.is_empty())
    })
    .await;
    eventually("the incident is open", 20, || async {
        let r = me.get("ORG/incidents?state=open").await.ok();
        r["data"].as_array().is_some_and(|d| !d.is_empty())
    })
    .await;
    for spec in [
        json!({ "type": "ping", "host": "127.0.0.1" }),
        json!({ "type": "tcp", "host": "127.0.0.1", "port": 1 }),
        json!({ "type": "dns", "name": "example.com", "record": "A" }),
        json!({ "type": "tls", "host": "example.com", "port": 443 }),
        json!({ "type": "udp", "host": "127.0.0.1", "port": 53 }),
        json!({ "type": "domain", "domain": "example.com" }),
        json!({ "type": "websocket", "url": "wss://example.com/" }),
        json!({ "type": "database", "engine": "redis", "url": "redis://user:hunter2@127.0.0.1:6379/0" }),
    ] {
        let kind = spec["type"].as_str().unwrap().to_owned();
        let body = json!({ "name": kind, "enabled": false, "spec": spec });
        let r = c.call(me, "POST ORG/monitors", &[], Some(body)).await;
        assert_eq!(r.status, 201, "{kind}: {}", r.text);
    }
    c.call(me, "GET ORG/monitors?q=shop&status=down&tag=production&kind=http", &[], None).await.ok();
    let page = c.call(me, "GET ORG/monitors?limit=1", &[], None).await.ok();
    let next = format!("GET ORG/monitors?limit=1&cursor={}", page["next_cursor"].as_str().unwrap());
    assert_ne!(c.call(me, &next, &[], None).await.ok()["data"], page["data"]);
    for path in
        ["", "/locations", "/results", "/series", "/uptime", "/days", "/periods", "/provider-incidents"]
    {
        c.call(me, &format!("GET ORG/monitors/{{id}}{path}"), &[&shop], None).await.ok();
    }
    let change = json!({ "description": "The shop", "settings": { "failure_threshold": 2 } });
    c.call(me, "PATCH ORG/monitors/{id}", &[&shop], Some(change)).await.ok();
    c.call(me, "POST ORG/monitors/{id}/check", &[&shop], None).await.ok();
    c.call(me, "GET ORG/monitors/{id}", &["mon_missing"], None).await.fails(404, "not_found");
    c.call(me, "GET ORG/monitors/{id}/heartbeats", &[&shop], None).await;
    c.call(me, "GET ORG/monitors/{id}/heartbeat-tokens", &[&shop], None).await.fails(409, "conflict");
    c.call(me, "GET ORG/overview", &[], None).await.ok();
    c.call(me, "GET ORG/events?kind=monitor.down", &[], None).await.ok();
    c.call(me, "GET ORG/analytics", &[], None).await.ok();
    for dataset in ["summary", "series", "outages", "results"] {
        for format in ["csv", "json"] {
            let target = format!("GET ORG/analytics/export?dataset={dataset}&format={format}");
            c.call(me, &target, &[], None).await.ok();
        }
    }

    // Themes.
    let body =
        json!({ "name": "Night", "theme": { "mode": "dark", "colors_dark": { "accent": "#ffb000" } } });
    let theme = id(&c.call(me, "POST ORG/themes", &[], Some(body)).await.ok());
    c.call(me, "GET ORG/themes", &[], None).await.ok();
    c.call(me, "GET ORG/themes/{id}", &[&theme], None).await.ok();
    c.call(me, "PATCH ORG/themes/{id}", &[&theme], Some(json!({ "name": "Late" }))).await.ok();

    // Heartbeats.
    let body = json!({ "name": "Backup", "spec": { "type": "heartbeat", "interval_secs": 86_400, "grace_secs": 600, "cron": "0 3 * * *", "timezone": "Europe/Berlin" } });
    let made = c.call(me, "POST ORG/monitors", &[], Some(body)).await.ok();
    let backup = id(&made["monitor"]);
    let job = anyone.with_token(made["heartbeat_token"].as_str().unwrap());
    c.call(&job, "GET /heartbeat/{id}/start", &[&backup], None).await.ok();
    let report = json!({ "duration_ms": 1200, "exit_code": 0, "message": "ok", "metadata": { "files": 3 } });
    c.call(&job, "POST /heartbeat/{id}", &[&backup], Some(report)).await.ok();
    c.call(&job, "POST /heartbeat/{id}/fail", &[&backup], Some(json!({ "message": "disk full" }))).await.ok();
    c.call(&anyone, "POST /heartbeat/{id}", &[&backup], None).await.fails(401, "unauthenticated");
    c.call(me, "GET ORG/monitors/{id}/heartbeats", &[&backup], None).await.ok();
    c.call(me, "GET ORG/monitors/{id}/heartbeat-tokens", &[&backup], None).await.ok();
    let grace = json!({ "grace_secs": 60 });
    c.call(me, "POST ORG/monitors/{id}/heartbeat-tokens", &[&backup], Some(grace)).await.ok();
    c.call(me, "POST ORG/monitors/{id}/signing-secret", &[&backup], None).await.ok();
    c.call(me, "POST ORG/monitors/{id}/pause", &[&backup], None).await.ok();
    c.call(me, "POST ORG/monitors/{id}/resume", &[&backup], None).await.ok();

    // Incidents and maintenance.
    let body = json!({ "title": "Slow payments", "message": "We are looking into it.", "severity": "major", "monitor_ids": [shop] });
    let incident = id(&c.call(me, "POST ORG/incidents", &[], Some(body)).await.ok());
    c.call(me, "GET ORG/incidents", &[], None).await.ok();
    c.call(me, "GET ORG/incidents/{id}", &[&incident], None).await.ok();
    c.call(me, "PATCH ORG/incidents/{id}", &[&incident], Some(json!({ "severity": "critical" }))).await.ok();
    c.call(me, "POST ORG/incidents/{id}/acknowledge", &[&incident], None).await.ok();
    let update = json!({ "status": "monitoring", "message": "A fix is in place." });
    c.call(me, "POST ORG/incidents/{id}/updates", &[&incident], Some(update)).await.ok();
    let soon = monitorly_core::now_ms() + 3_600_000;
    let body =
        json!({ "title": "Upgrade", "starts_at": soon, "ends_at": soon + 3_600_000, "monitor_ids": [shop] });
    let work = id(&c.call(me, "POST ORG/maintenance", &[], Some(body)).await.ok());
    c.call(me, "GET ORG/maintenance", &[], None).await.ok();
    c.call(me, "PATCH ORG/maintenance/{id}", &[&work], Some(json!({ "status": "cancelled" }))).await.ok();
    c.call(me, "GET ORG/maintenance/{id}", &[&work], None).await.ok();
    c.call(me, "PATCH ORG/maintenance/{id}", &[&work], Some(json!({ "title": "x" })))
        .await
        .fails(409, "conflict");

    // Notifications. The channel refuses connections, so its delivery stays visible.
    c.call(me, "GET ORG/channel-kinds", &[], None).await.ok();
    let body = json!({ "name": "Ops", "kind": "webhook", "config": { "url": "http://127.0.0.1:1/", "signing_secret": "a-long-secret" } });
    let channel = id(&c.call(me, "POST ORG/channels", &[], Some(body)).await.ok());
    c.call(me, "GET ORG/channels", &[], None).await.ok();
    c.call(me, "PATCH ORG/channels/{id}", &[&channel], Some(json!({ "name": "Operations" }))).await.ok();
    c.call(me, "POST ORG/channels/{id}/test", &[&channel], None).await.ok();
    let body = json!({ "name": "All", "config": { "scope": { "kind": "monitors", "values": [shop] }, "steps": [{ "delay_secs": 0, "channel_ids": [channel] }], "quiet_hours": { "windows": [{ "days": [6, 7], "start": "22:00", "end": "06:00" }], "timezone": "Europe/Berlin", "allow_critical": true } } });
    let rule = c.call(me, "POST ORG/rules", &[], Some(body)).await.ok();
    let config = json!({ "config": { "steps": [{ "delay_secs": 0, "channel_ids": [channel] }] } });
    c.call(me, "PATCH ORG/rules/{id}", &[&id(&rule)], Some(config)).await.ok();
    c.call(me, "GET ORG/rules", &[], None).await.ok();
    site.set(200);
    me.check_until(&shop, "up").await;
    site.set(500);
    me.check_until(&shop, "down").await;
    eventually("a delivery waits", 20, || async {
        !me.get("ORG/deliveries").await.ok()["data"].as_array().unwrap().is_empty()
    })
    .await;
    c.call(me, "GET ORG/deliveries", &[], None).await.ok();

    // Status pages.
    for template in ["classic", "minimal", "detailed"] {
        let body = json!({ "name": template, "slug": template, "template": template });
        c.call(me, "POST ORG/status-pages", &[], Some(body)).await.ok();
    }
    let pages = c.call(me, "GET ORG/status-pages", &[], None).await.ok();
    let page = id(pages["data"].as_array().unwrap().iter().find(|p| p["slug"] == "classic").unwrap());
    let show = c.call(me, "GET ORG/status-pages/{id}", &[&page], None).await.ok();
    let mut layout = show["draft"].clone();
    layout["sections"][0]["columns"][0]["blocks"].as_array_mut().unwrap().push(json!({
        "id": "extra", "type": "uptime_stats", "props": { "monitors": [shop], "periods": [7, 30] },
    }));
    let draft = json!({ "layout": &layout, "base_updated_at": show["draft_updated_at"] });
    c.call(me, "PUT ORG/status-pages/{id}/draft", &[&page], Some(draft.clone())).await.ok();
    c.call(me, "PUT ORG/status-pages/{id}/draft", &[&page], Some(draft)).await.fails(409, "conflict");
    c.call(me, "POST ORG/status-pages/{id}/preview", &[&page], Some(json!({ "layout": layout }))).await.ok();
    assert_eq!(c.call(&anyone, "GET ~/status/{slug}", &["classic"], None).await.status, 404);
    c.call(me, "POST ORG/status-pages/{id}/publish", &[&page], Some(json!({ "note": "First" }))).await.ok();
    c.call(me, "GET ORG/status-pages/{id}/versions", &[&page], None).await.ok();
    c.call(me, "GET ORG/status-pages/{id}/versions/{n}", &[&page, "1"], None).await.ok();
    c.call(me, "POST ORG/status-pages/{id}/versions/{n}/restore", &[&page, "1"], None).await.ok();
    c.call(me, "GET ORG/status-pages/{id}/subscribers", &[&page], None).await.ok();
    for path in ["", "/summary.json", "/feed.atom", "/badge.svg"] {
        c.call(&anyone, &format!("GET ~/status/{{slug}}{path}"), &["classic"], None).await.ok();
    }
    let access = json!({ "access": "password", "password": "open sesame please" });
    c.call(me, "PATCH ORG/status-pages/{id}", &[&page], Some(access)).await.ok();
    assert_eq!(c.call(&anyone, "GET ~/status/{slug}", &["classic"], None).await.status, 401);
    let image = "--limit\r\nContent-Disposition: form-data; name=\"file\"; filename=\"a.svg\"\r\n\r\n\
                 <svg xmlns=\"http://www.w3.org/2000/svg\" width=\"1\" height=\"1\"/>\r\n--limit--\r\n";
    let upload = me.request(Method::POST, "ORG/assets");
    let asset =
        me.send(upload.header("content-type", "multipart/form-data; boundary=limit").body(image)).await;
    c.answer("POST ORG/assets", &c.spec.doc["paths"]["/api/v1/orgs/{org}/assets"]["post"], &asset);
    c.call(me, "GET ORG/assets", &[], None).await.ok();
    c.call(me, "POST ORG/status-pages/{id}/unpublish", &[&page], None).await.ok();

    // Everything else.
    let agent =
        c.call(me, "POST ORG/agents", &[], Some(json!({ "name": "Paris", "location": "Paris" }))).await.ok();
    let agent = id(&agent["agent"]);
    c.call(me, "PATCH ORG/agents/{id}", &[&agent], Some(json!({ "location": "Paris, FR" }))).await.ok();
    c.call(me, "POST ORG/agents/{id}/token", &[&agent], None).await.ok();
    c.call(me, "GET ORG/agents/{id}/metrics", &[&agent], None).await.ok();
    c.call(me, "GET ORG/agents", &[], None).await.ok();
    let secret = json!({ "name": "SHOP_KEY", "value": "hidden" });
    let secret = id(&c.call(me, "POST ORG/secrets", &[], Some(secret)).await.ok());
    c.call(me, "PATCH ORG/secrets/{id}", &[&secret], Some(json!({ "description": "Shop" }))).await.ok();
    c.call(me, "POST ORG/secrets/{id}/reveal", &[&secret], Some(json!({ "password": PASSWORD }))).await.ok();
    c.call(me, "GET ORG/secrets", &[], None).await.ok();
    c.call(me, "GET ORG/providers", &[], None).await.ok();
    let hook =
        json!({ "name": "Example Cloud", "website": "https://cloud.example.com", "format": "webhook" });
    let provider = c.call(me, "POST ORG/providers", &[], Some(hook)).await.ok();
    let change = json!({ "subscribed": true, "filters": ["eu"] });
    c.call(me, "PATCH ORG/providers/{id}", &[&id(&provider)], Some(change)).await.ok();
    c.call(me, "GET ORG/provider-incidents?state=active", &[], None).await.ok();
    let body = json!({ "name": "Restart", "config": {
        "trigger": { "kind": "webhook" },
        "conditions": [{ "field": "data.level", "op": "equals", "value": "high" }],
        "actions": [{ "kind": "http", "method": "POST", "url": "https://ops.example.com", "headers": [], "body": "{}" }],
    } });
    let automation = c.call(me, "POST ORG/automations", &[], Some(body)).await.ok();
    let automation = id(automation.get("automation").unwrap_or(&automation));
    c.call(me, "GET ORG/automations/{id}", &[&automation], None).await.ok();
    c.call(me, "GET ORG/automations/{id}/runs", &[&automation], None).await.ok();
    c.call(me, "GET ORG/automations", &[], None).await.ok();
    c.call(me, "GET ORG/widgets", &[], None).await.ok();
    c.call(me, "GET ORG/monitor-kinds", &[], None).await.ok();
    c.call(me, "GET /plugins", &[], None).await.ok();
    c.call(me, "GET /admin/settings", &[], None).await.ok();
    c.call(me, "PATCH /admin/settings", &[], Some(json!({ "registration": "closed" }))).await.ok();
    c.call(me, "GET /admin/users", &[], None).await.ok();
    c.call(me, "GET /admin/system", &[], None).await.ok();
    c.call(me, "GET ORG/audit-log", &[], None).await.ok();
    c.call(&anyone, "GET ~/metrics", &[], None).await.ok();
    c.call(&anyone, "GET /tls/ask?domain=unknown.example.com", &[], None).await;

    // Deleting.
    for (target, id) in [
        ("DELETE ORG/automations/{id}", &automation),
        ("DELETE ORG/secrets/{id}", &secret),
        ("DELETE ORG/agents/{id}", &agent),
        ("DELETE ORG/status-pages/{id}", &page),
        ("DELETE ORG/channels/{id}", &channel),
        ("DELETE ORG/incidents/{id}", &incident),
        ("DELETE ORG/maintenance/{id}", &work),
        ("DELETE ORG/groups/{id}", &group),
        ("DELETE ORG/themes/{id}", &theme),
        ("DELETE ORG/monitors/{id}", &shop),
    ] {
        assert_eq!(c.call(me, target, &[id], None).await.status, 204, "{target}");
    }
    let tried = c.seen.lock().unwrap().len();
    assert!(tried > 90, "only {tried} operations were tried");
    w.server.stop().await;
    c.finish();
}
