//! Sends notifications to a Matrix room.

use monitorly_plugin_sdk::prelude::*;
use serde::Deserialize;
use serde_json::json;

struct Matrix;

#[derive(Deserialize)]
struct Config {
    homeserver: String,
    room_id: String,
    access_token: String,
    #[serde(default)]
    mention_room: bool,
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn content(m: &Message, mention_room: bool) -> serde_json::Value {
    let mut plain = m.title.clone();
    let mut html = format!("<strong>{}</strong>", escape(&m.title));
    if !m.body.is_empty() {
        plain.push_str(&format!("\n{}", m.body));
        html.push_str(&format!("<br>{}", escape(&m.body).replace('\n', "<br>")));
    }
    if let Some(url) = &m.url {
        plain.push_str(&format!("\n{url}"));
        html.push_str(&format!("<br><a href=\"{}\">Open in Monitorly</a>", escape(url)));
    }
    // Mentions wake people up, so recoveries stay quiet.
    json!({
        "msgtype": "m.text",
        "body": plain,
        "format": "org.matrix.custom.html",
        "formatted_body": html,
        "m.mentions": { "room": mention_room && !m.recovery },
    })
}

impl Plugin for Matrix {
    fn notify(_: &Context, request: NotifyRequest) -> Result<()> {
        let c: Config = request.config()?;
        if !c.room_id.starts_with('!') {
            return Err(Error::new(
                "The room ID must start with \"!\". Find it in the room's advanced settings.",
            ));
        }
        // Matrix drops repeated transaction IDs, so a retry never posts the message twice.
        let id = if request.message.id.is_empty() {
            host::random_bytes::<16>().iter().map(|b| format!("{b:02x}")).collect()
        } else {
            request.message.id.clone()
        };
        let url = format!(
            "{}/_matrix/client/v3/rooms/{}/send/m.room.message/{}",
            c.homeserver.trim_end_matches('/'),
            url_encode(&c.room_id),
            url_encode(&id)
        );
        let response = host::http(
            HttpRequest::new("PUT", url)
                .bearer(&c.access_token)
                .json(&content(&request.message, c.mention_room)),
        )
        .map_err(|e| Error::retryable(format!("Could not reach the homeserver: {e}")))?;
        if response.is_success() {
            return Ok(());
        }
        let code = response
            .json::<serde_json::Value>()
            .ok()
            .and_then(|v| v["errcode"].as_str().map(str::to_owned))
            .unwrap_or_default();
        Err(match code.as_str() {
            "M_UNKNOWN_TOKEN" | "M_MISSING_TOKEN" => Error::new("The homeserver rejected the access token"),
            "M_FORBIDDEN" => Error::new("The account may not post in this room. Invite it and join first."),
            _ => response.error("The homeserver"),
        })
    }
}

export_plugin!(Matrix);

#[cfg(test)]
mod tests {
    use super::*;

    const URL: &str =
        "https://matrix.example/_matrix/client/v3/rooms/%21room%3Amatrix.example/send/m.room.message/";

    fn send(message: Message) -> Result<()> {
        let config = json!({"homeserver": "https://matrix.example/", "room_id": "!room:matrix.example",
            "access_token": "tok", "mention_room": true});
        Matrix::notify(&Context::default(), NotifyRequest::new(config, message))
    }

    fn message() -> Message {
        Message {
            title: "API <down>".into(),
            body: "Timed out".into(),
            id: "dlv_1".into(),
            ..Default::default()
        }
    }

    #[test]
    fn posts_with_a_stable_transaction_id_and_escaped_html() {
        let mock = testing::MockHost::new().respond("PUT", URL, 200, r#"{"event_id":"$1"}"#).install();
        send(message()).unwrap();
        send(Message { recovery: true, ..message() }).unwrap();
        let sent = mock.requests();
        assert_eq!(
            (&sent[0].url, sent[0].headers["authorization"].as_str()),
            (&format!("{URL}dlv_1"), "Bearer tok")
        );
        let body =
            |i: usize| serde_json::from_str::<serde_json::Value>(sent[i].body.as_ref().unwrap()).unwrap();
        assert_eq!(body(0)["formatted_body"], "<strong>API &lt;down&gt;</strong><br>Timed out");
        assert_eq!(
            (&body(0)["m.mentions"]["room"], &body(1)["m.mentions"]["room"]),
            (&json!(true), &json!(false))
        );
    }

    #[test]
    fn explains_failures() {
        for (status, body, text, retry) in [
            (401, r#"{"errcode":"M_UNKNOWN_TOKEN"}"#, "access token", false),
            (403, r#"{"errcode":"M_FORBIDDEN"}"#, "may not post", false),
            (429, r#"{"errcode":"M_LIMIT_EXCEEDED"}"#, "status 429", true),
            (502, "<html>", "status 502", true),
        ] {
            let _m = testing::MockHost::new().respond("PUT", URL, status, body).install();
            let e = send(message()).unwrap_err();
            assert!(e.message.contains(text) && e.retryable == retry, "{e:?}");
        }
        let request = NotifyRequest::new(
            json!({"homeserver": "https://m.example", "room_id": "#general:m.example", "access_token": "t"}),
            message(),
        );
        assert!(
            Matrix::notify(&Context::default(), request).unwrap_err().message.contains("must start with")
        );
    }
}
