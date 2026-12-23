//! Automation actions that open and close GitHub issues.

use monitorly_plugin_sdk::prelude::*;
use serde::Deserialize;
use serde_json::{Value, json};

struct GitHubIssues;

#[derive(Deserialize)]
struct Settings {
    token: String,
    #[serde(default)]
    repository: String,
}

#[derive(Deserialize)]
struct Create {
    title: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    labels: Vec<String>,
    #[serde(default)]
    key: String,
    #[serde(default)]
    repository: String,
}

#[derive(Deserialize)]
struct Close {
    key: String,
    #[serde(default)]
    comment: String,
    #[serde(default)]
    repository: String,
}

struct Repo {
    api: String,
    name: String,
    token: String,
}

impl Repo {
    fn new(s: Settings, name: String) -> Result<Self> {
        let name = if name.is_empty() { s.repository } else { name };
        match name.split_once('/') {
            Some((o, r)) if !o.is_empty() && !r.is_empty() => Ok(Self {
                api: format!("https://api.github.com/repos/{}/{}/issues", url_encode(o), url_encode(r)),
                token: s.token,
                name,
            }),
            _ => Err(Error::new("Enter the repository as owner/name")),
        }
    }

    fn send(&self, method: &str, path: &str, body: Option<Value>) -> Result<Value> {
        let mut request = HttpRequest::new(method, format!("{}{path}", self.api))
            .header("accept", "application/vnd.github+json")
            .header("x-github-api-version", "2022-11-28")
            .bearer(&self.token);
        if let Some(b) = body {
            request = request.json(&b);
        }
        let r = host::http(request).map_err(|e| Error::retryable(format!("Could not reach GitHub: {e}")))?;
        match r.status {
            200..=299 => r.json(),
            401 => Err(Error::new("GitHub rejected the token")),
            403 | 404 => Err(Error::new(format!("The token has no access to issues in {}", self.name))),
            410 => Err(Error::new(format!("Issues are turned off in {}", self.name))),
            _ => Err(r.error("GitHub")),
        }
    }

    fn storage_key(&self, org: &str, key: &str) -> String {
        format!("{org}/{}/{key}", self.name.to_lowercase())
    }
}

fn result(issue: &Value, state: &str) -> Value {
    json!({ "number": issue["number"], "url": issue["html_url"], "result": state })
}

fn create(s: Settings, org: &str, input: Create) -> Result<Value> {
    let repo = Repo::new(s, input.repository)?;
    let stored = repo.storage_key(org, &input.key);
    // With a key, a problem that comes back while its issue is open becomes a comment.
    if !input.key.is_empty()
        && let Some(number) = host::kv_get(&stored).map_err(Error::new)?
    {
        let known = repo.send("GET", &format!("/{number}"), None);
        if let Ok(issue) = known
            && issue["state"] == "open"
        {
            let text = format!("**{}**\n\n{}", input.title, input.body);
            repo.send("POST", &format!("/{number}/comments"), Some(json!({ "body": text })))?;
            return Ok(result(&issue, "commented"));
        }
    }
    let body = json!({ "title": input.title, "body": input.body, "labels": input.labels });
    let issue = repo.send("POST", "", Some(body))?;
    if !input.key.is_empty() {
        // The issue exists either way; failing now would make a retry open a second one.
        if let Err(e) = host::kv_set(&stored, &issue["number"].to_string()) {
            host::warn(&format!("Could not remember the issue number: {e}"));
        }
    }
    Ok(result(&issue, "created"))
}

fn close(s: Settings, org: &str, input: Close) -> Result<Value> {
    let repo = Repo::new(s, input.repository)?;
    let stored = repo.storage_key(org, &input.key);
    let Some(number) = host::kv_get(&stored).map_err(Error::new)? else {
        return Ok(json!({ "result": "nothing to close" }));
    };
    if !input.comment.is_empty() {
        repo.send("POST", &format!("/{number}/comments"), Some(json!({ "body": input.comment })))?;
    }
    let patch = json!({ "state": "closed", "state_reason": "completed" });
    let issue = repo.send("PATCH", &format!("/{number}"), Some(patch))?;
    host::kv_delete(&stored).map_err(Error::new)?;
    Ok(result(&issue, "closed"))
}

impl Plugin for GitHubIssues {
    fn run_action(ctx: &Context, request: ActionRequest) -> Result<Value> {
        match request.action.as_str() {
            "create_issue" => create(ctx.settings()?, &request.org_id, request.input()?),
            "close_issue" => close(ctx.settings()?, &request.org_id, request.input()?),
            other => Err(Error::new(format!("Unknown action {other}"))),
        }
    }
}

export_plugin!(GitHubIssues);

#[cfg(test)]
mod tests {
    use super::*;

    const API: &str = "https://api.github.com/repos/acme/shop/issues";

    fn run(action: &str, input: Value) -> Result<Value> {
        let ctx = Context::new(json!({"token": "t", "repository": "acme/shop"}));
        GitHubIssues::run_action(&ctx, ActionRequest::new(action, input))
    }

    fn issue(state: &str) -> Value {
        json!({"number": 7, "html_url": "https://github.com/acme/shop/issues/7", "state": state})
    }

    #[test]
    fn opens_comments_and_closes() {
        let m = testing::MockHost::new()
            .respond_json("POST", API, 201, issue("open"))
            .respond_json("GET", &format!("{API}/7"), 200, issue("open"))
            .respond_json("POST", &format!("{API}/7/comments"), 201, json!({}))
            .respond_json("PATCH", &format!("{API}/7"), 200, issue("closed"))
            .install();
        let input = || json!({"title": "API down", "body": "b", "labels": ["incident"], "key": "mon_1"});
        assert_eq!(run("create_issue", input()).unwrap()["result"], "created");
        assert_eq!(m.stored("/acme/shop/mon_1").as_deref(), Some("7"));
        assert_eq!(run("create_issue", input()).unwrap()["result"], "commented");
        assert_eq!(
            run("close_issue", json!({"key": "mon_1", "comment": "Back up"})).unwrap()["result"],
            "closed"
        );
        assert_eq!(m.stored("/acme/shop/mon_1"), None);
        assert_eq!(run("close_issue", json!({"key": "mon_1"})).unwrap()["result"], "nothing to close");
        assert_eq!(run("create_issue", json!({"title": "x"})).unwrap()["number"], 7);
    }

    #[test]
    fn a_closed_issue_is_not_reused() {
        let m = testing::MockHost::new()
            .stored("/acme/shop/k", "7")
            .respond_json("GET", &format!("{API}/7"), 200, issue("closed"))
            .respond_json(
                "POST",
                API,
                201,
                json!({"number": 8, "html_url": "https://github.com/acme/shop/issues/8"}),
            )
            .install();
        assert_eq!(run("create_issue", json!({"title": "x", "key": "k"})).unwrap()["number"], 8);
        assert_eq!(m.stored("/acme/shop/k").as_deref(), Some("8"));
    }

    #[test]
    fn errors() {
        for (status, retry) in [(401, false), (404, false), (410, false), (503, true)] {
            let _m = testing::MockHost::new().respond("POST", API, status, "{}").install();
            assert_eq!(run("create_issue", json!({"title": "x"})).unwrap_err().retryable, retry, "{status}");
        }
        assert!(run("create_issue", json!({"title": "x", "repository": "shop"})).is_err());
        assert!(run("other", json!({})).is_err());
    }
}
