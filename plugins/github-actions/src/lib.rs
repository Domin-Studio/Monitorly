//! Watches the latest completed run of a GitHub Actions workflow.

use monitorly_plugin_sdk::{prelude::*, time::parse_rfc3339};
use serde::Deserialize;

struct GitHubActions;

#[derive(Deserialize)]
struct Config {
    repository: String,
    #[serde(default)]
    workflow: String,
    #[serde(default)]
    branch: String,
    #[serde(default)]
    token: String,
    /// 0 turns the age check off.
    #[serde(default)]
    max_age_hours: i64,
}

#[derive(Deserialize)]
struct Runs {
    workflow_runs: Vec<Run>,
}

#[derive(Deserialize)]
struct Run {
    name: Option<String>,
    run_number: i64,
    conclusion: Option<String>,
    html_url: String,
    updated_at: String,
}

impl Plugin for GitHubActions {
    fn check(_: &Context, request: CheckRequest) -> Result<CheckOutcome> {
        let c: Config = request.config()?;
        let Some((owner, name)) =
            c.repository.split_once('/').filter(|(o, n)| !o.is_empty() && !n.is_empty())
        else {
            return Err(Error::new("Enter the repository as owner/name"));
        };
        let mut url =
            format!("https://api.github.com/repos/{}/{}/actions", url_encode(owner), url_encode(name));
        if !c.workflow.is_empty() {
            url.push_str(&format!("/workflows/{}", url_encode(&c.workflow)));
        }
        url.push_str("/runs?status=completed&exclude_pull_requests=true&per_page=20");
        if !c.branch.is_empty() {
            url.push_str(&format!("&branch={}", url_encode(&c.branch)));
        }
        let mut http = HttpRequest::get(url)
            .header("accept", "application/vnd.github+json")
            .header("x-github-api-version", "2022-11-28")
            .timeout_ms(request.timeout_ms);
        if !c.token.is_empty() {
            http = http.bearer(&c.token);
        }
        // Trouble with the API says nothing about the workflow, so it is an error and not "down".
        let response =
            host::http(http).map_err(|e| Error::retryable(format!("Could not reach GitHub: {e}")))?;
        match response.status {
            200 => {}
            401 => return Err(Error::new("GitHub rejected the token")),
            404 => {
                return Err(Error::new(
                    "Repository or workflow not found. Private repositories need a token.",
                ));
            }
            403 | 429 if response.headers.get("x-ratelimit-remaining").is_some_and(|r| r == "0") => {
                return Err(Error::retryable(
                    "GitHub's rate limit is used up. Add a token or check less often.",
                ));
            }
            _ => return Err(response.error("GitHub")),
        }

        // Cancelled and skipped runs are deliberate and say nothing about health.
        let runs = response.json::<Runs>()?.workflow_runs;
        let Some(run) = runs.iter().find(|r| {
            !matches!(r.conclusion.as_deref(), None | Some("cancelled" | "skipped" | "neutral" | "stale"))
        }) else {
            return Ok(CheckOutcome::down(FailureKind::Missed, "No completed run found"));
        };
        let conclusion = run.conclusion.as_deref().unwrap_or_default();
        let label = format!("{} #{}", run.name.as_deref().unwrap_or("Workflow"), run.run_number);
        let age_hours = parse_rfc3339(&run.updated_at).map(|t| (host::now_ms() - t) / 3_600_000);
        let outcome = if conclusion != "success" {
            CheckOutcome::down(
                FailureKind::JobFailed,
                format!("{label} ended with {}", conclusion.replace('_', " ")),
            )
        } else {
            match age_hours {
                Some(age) if c.max_age_hours > 0 && age >= c.max_age_hours => CheckOutcome::down(
                    FailureKind::Missed,
                    format!(
                        "Last successful run was {age} hours ago; expected one every {} hours",
                        c.max_age_hours
                    ),
                ),
                _ => CheckOutcome::up(None, format!("{label} succeeded")),
            }
        };
        Ok(outcome
            .with("run_url", run.html_url.as_str())
            .with("run_number", run.run_number)
            .with("conclusion", conclusion))
    }
}

export_plugin!(GitHubActions);

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    const API: &str = "https://api.github.com/repos/acme/shop/actions";
    const NOW: i64 = 1_767_225_600_000; // 2026-01-01T00:00:00Z

    fn run(n: i64, conclusion: &str) -> Value {
        json!({"name": "Deploy", "run_number": n, "conclusion": conclusion,
            "html_url": format!("https://github.com/acme/shop/actions/runs/{n}"), "updated_at": "2025-12-31T18:00:00Z"})
    }

    fn check(config: Value, runs: Vec<Value>) -> CheckOutcome {
        let _m = testing::MockHost::new()
            .now(NOW)
            .respond_json("GET", API, 200, json!({"workflow_runs": runs}))
            .install();
        GitHubActions::check(&Context::default(), CheckRequest::new(config)).unwrap()
    }

    #[test]
    fn judges_the_latest_meaningful_run() {
        let c = || json!({"repository": "acme/shop"});
        let o = check(c(), vec![run(9, "cancelled"), run(8, "success"), run(7, "failure")]);
        assert_eq!((o.status, o.message.as_str()), (CheckStatus::Up, "Deploy #8 succeeded"));
        let o = check(c(), vec![run(9, "timed_out"), run(8, "success")]);
        assert_eq!(
            (o.failure, o.message.as_str()),
            (Some(FailureKind::JobFailed), "Deploy #9 ended with timed out")
        );
        assert_eq!(check(c(), vec![]).failure, Some(FailureKind::Missed));
        let old = json!({"repository": "acme/shop", "max_age_hours": 6});
        assert_eq!(check(old, vec![run(1, "success")]).failure, Some(FailureKind::Missed));
        let fresh = json!({"repository": "acme/shop", "max_age_hours": 7});
        assert_eq!(check(fresh, vec![run(1, "success")]).status, CheckStatus::Up);
    }

    #[test]
    fn builds_the_request() {
        let m =
            testing::MockHost::new().respond_json("GET", API, 200, json!({"workflow_runs": []})).install();
        let c =
            json!({"repository": "acme/shop", "workflow": "deploy.yml", "branch": "release/1", "token": "t"});
        GitHubActions::check(&Context::default(), CheckRequest::new(c)).unwrap();
        let r = &m.requests()[0];
        assert!(
            r.url.starts_with(&format!("{API}/workflows/deploy.yml/runs?"))
                && r.url.ends_with("&branch=release%2F1")
        );
        assert_eq!(r.headers["authorization"], "Bearer t");
    }

    #[test]
    fn api_trouble_is_an_error_not_an_outage() {
        for (status, retry) in [(401, false), (404, false), (500, true)] {
            let _m = testing::MockHost::new().respond("GET", API, status, "{}").install();
            let r = GitHubActions::check(
                &Context::default(),
                CheckRequest::new(json!({"repository": "acme/shop"})),
            );
            assert_eq!(r.unwrap_err().retryable, retry, "{status}");
        }
        assert!(
            GitHubActions::check(&Context::default(), CheckRequest::new(json!({"repository": "shop"})))
                .is_err()
        );
    }
}
