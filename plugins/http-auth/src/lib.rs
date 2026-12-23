//! Lets people sign in with accounts from another system, through a small HTTP endpoint you run.

use monitorly_plugin_sdk::prelude::*;
use serde::Deserialize;
use serde_json::json;

struct HttpAuth;

#[derive(Deserialize)]
struct Settings {
    endpoint: String,
    #[serde(default)]
    shared_secret: String,
    #[serde(default)]
    allow_plain_http: bool,
}

#[derive(Deserialize)]
struct Account {
    /// Text or a number; databases have both.
    id: serde_json::Value,
    email: String,
    #[serde(default)]
    name: String,
}

impl Plugin for HttpAuth {
    fn authenticate(ctx: &Context, credentials: Credentials) -> Result<Option<Identity>> {
        let s: Settings = ctx.settings()?;
        if !s.endpoint.starts_with("https://") && !s.allow_plain_http {
            return Err(Error::new(
                "The endpoint must use https, or plain HTTP must be allowed in the settings",
            ));
        }
        // An empty password is an anonymous bind in some directories and must never reach them.
        if credentials.username.is_empty() || credentials.password.is_empty() {
            return Ok(None);
        }
        let mut request = HttpRequest::post(&s.endpoint)
            .json(&json!({ "username": credentials.username, "password": credentials.password }));
        if !s.shared_secret.is_empty() {
            request = request.bearer(&s.shared_secret);
        }
        let response = host::http(request)
            .map_err(|e| Error::retryable(format!("Could not reach the sign-in service: {e}")))?;
        match response.status {
            200 => {
                let a: Account = response.json()?;
                let external_id = match a.id {
                    serde_json::Value::String(s) if !s.is_empty() => s,
                    serde_json::Value::Number(n) => n.to_string(),
                    _ => return Err(Error::new("The sign-in service returned no account ID")),
                };
                let name = if a.name.is_empty() { credentials.username } else { a.name };
                Ok(Some(Identity { external_id, email: a.email, name }))
            }
            401 | 403 | 404 => Ok(None),
            _ => Err(response.error("The sign-in service")),
        }
    }
}

export_plugin!(HttpAuth);

#[cfg(test)]
mod tests {
    use super::*;

    const URL: &str = "https://auth.example/verify";

    fn sign_in(password: &str) -> Result<Option<Identity>> {
        let ctx = Context::new(json!({"endpoint": URL, "shared_secret": "k"}));
        HttpAuth::authenticate(&ctx, Credentials { username: "ada".into(), password: password.into() })
    }

    #[test]
    fn accepts_and_refuses() {
        let m = testing::MockHost::new()
            .respond_json("POST", URL, 200, json!({"id": 42, "email": "ada@example.com"}))
            .install();
        let id = sign_in("pw").unwrap().unwrap();
        assert_eq!((id.external_id.as_str(), id.name.as_str()), ("42", "ada"));
        assert_eq!(m.requests()[0].headers["authorization"], "Bearer k");
        assert_eq!(sign_in("").unwrap(), None);
        assert_eq!(m.requests().len(), 1, "an empty password is refused without asking");
        let _m = testing::MockHost::new().respond("POST", URL, 401, "").install();
        assert_eq!(sign_in("bad").unwrap(), None);
    }

    #[test]
    fn trouble_is_an_error_never_a_sign_in() {
        for (status, body) in
            [(500, "{}"), (200, "{}"), (302, ""), (200, r#"{"id": null, "email": "a@b.c"}"#)]
        {
            let _m = testing::MockHost::new().respond("POST", URL, status, body).install();
            assert!(sign_in("pw").is_err(), "{status} {body}");
        }
        let ctx = Context::new(json!({"endpoint": "http://auth.example/"}));
        let c = Credentials { username: "a".into(), password: "b".into() };
        assert!(HttpAuth::authenticate(&ctx, c).unwrap_err().message.contains("https"));
    }
}
