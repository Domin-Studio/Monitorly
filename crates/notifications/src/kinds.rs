//! The channel kinds, their settings and the checks made when a channel is saved.

use lettre::Address;
use monitorly_core::{
    Error, MASK, Result,
    event::{Event, EventKind},
};
use serde::Serialize;
use serde_json::{Value, json};

use crate::{Message, platforms};

#[derive(Debug, Clone, Serialize)]
pub struct ChannelKind {
    pub kind: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub fields: Vec<Field>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Field {
    pub name: &'static str,
    pub label: &'static str,
    /// `text`, `password`, `textarea`, `number`, `select`, `bool` or `list`.
    #[serde(rename = "type")]
    pub field_type: &'static str,
    pub required: bool,
    /// Stored encrypted and shown as the mask.
    pub sensitive: bool,
    pub help: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<Vec<&'static str>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default: Option<Value>,
}

impl Field {
    fn new(field_type: &'static str, name: &'static str, label: &'static str, help: &'static str) -> Self {
        Self {
            name,
            label,
            field_type,
            required: false,
            sensitive: false,
            help,
            options: None,
            default: None,
        }
    }

    fn text(name: &'static str, label: &'static str, help: &'static str) -> Self {
        Self::new("text", name, label, help)
    }

    fn secret(name: &'static str, label: &'static str, help: &'static str) -> Self {
        Self { sensitive: true, ..Self::new("password", name, label, help) }
    }

    fn select(name: &'static str, label: &'static str, help: &'static str, options: &[&'static str]) -> Self {
        let default = options.first().map(|o| json!(o));
        Self { options: Some(options.to_vec()), default, ..Self::new("select", name, label, help) }
    }

    fn required(self) -> Self {
        Self { required: true, ..self }
    }

    fn default(self, v: Value) -> Self {
        Self { default: Some(v), ..self }
    }
}

pub const METHODS: &[&str] = &["POST", "PUT", "PATCH", "GET", "DELETE"];

pub fn channel_kinds() -> Vec<ChannelKind> {
    use Field as F;
    let kind = |kind, name, description, fields| ChannelKind { kind, name, description, fields };
    vec![
        kind(
            "email",
            "Email",
            "Sends an email through the mail server set up for this instance.",
            vec![F::new("list", "to", "Recipients", "Up to 20 email addresses.").required()],
        ),
        kind(
            "discord",
            "Discord",
            "Posts to a Discord channel.",
            vec![
                F::secret("webhook_url", "Webhook URL", "In Discord: Edit channel, Integrations, Webhooks.").required(),
                F::text("mention", "Mention", "Optional. A role ID, user:ID for a person, or @here or @everyone. Not used for recoveries."),
                F::text("thread_id", "Thread ID", "Optional. Posts into this thread of the channel."),
                F::text("username", "Display name", "Optional. Replaces the name of the webhook."),
            ],
        ),
        kind(
            "slack",
            "Slack",
            "Posts to a Slack channel.",
            vec![
                F::secret("webhook_url", "Webhook URL", "In your Slack app: Incoming Webhooks, Add new webhook.").required(),
                F::text("mention", "Mention", "Optional. here, channel, a user ID (U...) or a user group ID (S...). Not used for recoveries."),
            ],
        ),
        kind(
            "teams",
            "Microsoft Teams",
            "Posts a card to a Teams channel or chat.",
            vec![
                F::secret(
                    "webhook_url",
                    "Workflow URL",
                    "In Teams: Workflows, then the template that posts to a channel when a webhook request is received.",
                )
                .required(),
            ],
        ),
        kind(
            "telegram",
            "Telegram",
            "Sends a message from a Telegram bot.",
            vec![
                F::secret("bot_token", "Bot token", "Given by @BotFather when you create the bot.").required(),
                F::text("chat_id", "Chat ID", "A number, or @name for a public channel. The bot must be a member.").required(),
                F::text("thread_id", "Topic ID", "Optional. A topic of a group with topics."),
                F::new("bool", "silent", "Deliver silently", "Recipients get no sound.").default(json!(false)),
            ],
        ),
        kind(
            "mattermost",
            "Mattermost",
            "Posts to a Mattermost channel.",
            vec![
                F::secret("webhook_url", "Webhook URL", "In Mattermost: Integrations, Incoming webhooks.").required(),
                F::text("channel", "Channel", "Optional. Overrides the channel of the webhook."),
                F::text("username", "Display name", "Optional. Needs a server that lets webhooks override names."),
            ],
        ),
        kind(
            "ntfy",
            "ntfy",
            "Pushes to phones and desktops through ntfy.",
            vec![
                F::text("server_url", "Server", "Your own server or ntfy.sh.").default(json!("https://ntfy.sh")),
                F::text("topic", "Topic", "Anyone who knows a public topic can read it, so choose a name that is hard to guess.").required(),
                F::secret("token", "Access token", "Optional. Needed for protected topics."),
            ],
        ),
        kind(
            "gotify",
            "Gotify",
            "Pushes through your own Gotify server.",
            vec![
                F::text("server_url", "Server", "For example https://gotify.example.com.").required(),
                F::secret("token", "Application token", "In Gotify: Apps, Create application.").required(),
            ],
        ),
        kind(
            "pushover",
            "Pushover",
            "Pushes to phones and desktops through Pushover.",
            vec![
                F::secret("token", "API token", "The token of an application you create at pushover.net.").required(),
                F::secret("user_key", "User or group key", "Shown on your Pushover dashboard.").required(),
                F::text("device", "Device", "Optional. Sends to this device only."),
            ],
        ),
        kind(
            "pagerduty",
            "PagerDuty",
            "Opens and resolves PagerDuty alerts.",
            vec![
                F::secret("routing_key", "Integration key", "From an Events API v2 integration of your service.").required(),
                F::select("region", "Region", "Where your PagerDuty account is hosted.", &["us", "eu"]),
            ],
        ),
        kind(
            "webhook",
            "Webhook",
            "Posts the event as JSON to your own endpoint.",
            vec![
                F::text("url", "URL", "Receives a POST request for every alert.").required(),
                F::secret(
                    "signing_secret",
                    "Signing secret",
                    "Optional. Signs each request; compare X-Monitorly-Signature with an HMAC-SHA256 of the timestamp, a dot and the body.",
                ),
                F::secret("authorization", "Authorization header", "Optional. For example Bearer followed by a token."),
            ],
        ),
        kind(
            "http",
            "Custom HTTP request",
            "Sends a request you define, for services without their own channel.",
            vec![
                F::select("method", "Method", "", METHODS),
                F::text("url", "URL", "May contain placeholders such as {{event.kind}}.").required(),
                F { sensitive: true, ..F::new("textarea", "headers", "Headers", "One per line, as Name: value.") },
                F::text("content_type", "Content type", "").default(json!("application/json")),
                F::new("textarea", "body", "Body", "Placeholders such as {{event.title}}, {{event.message}} and {{event.monitor.name}} are filled in and escaped for JSON.")
                    .default(json!("{\n  \"title\": \"{{event.title}}\",\n  \"message\": \"{{event.message}}\"\n}")),
            ],
        ),
    ]
}

/// Settings that must be stored encrypted. Empty for unknown kinds.
pub fn sensitive_fields(kind: &str) -> Vec<&'static str> {
    let kind = channel_kinds().into_iter().find(|k| k.kind == kind);
    kind.into_iter().flat_map(|k| k.fields).filter(|f| f.sensitive).map(|f| f.name).collect()
}

/// Read access to a channel's settings. Numbers are accepted where text is expected, because chat
/// identifiers are often entered as numbers.
#[derive(Clone, Copy)]
pub(crate) struct Settings<'a>(pub &'a Value);

impl Settings<'_> {
    pub fn text(&self, name: &str) -> Option<String> {
        let s = match self.0.get(name)? {
            Value::String(s) => s.trim().to_owned(),
            Value::Number(n) => n.to_string(),
            _ => return None,
        };
        (!s.is_empty()).then_some(s)
    }

    pub fn flag(&self, name: &str) -> bool {
        self.0.get(name).is_some_and(|v| v.as_bool() == Some(true) || v.as_str() == Some("true"))
    }

    /// A list, or text separated by commas, semicolons or line breaks.
    pub fn list(&self, name: &str) -> Vec<String> {
        let split = |s: &str| {
            s.split([',', ';', '\n'])
                .map(|p| p.trim().to_owned())
                .filter(|p| !p.is_empty())
                .collect::<Vec<_>>()
        };
        match self.0.get(name) {
            Some(Value::Array(a)) => a.iter().filter_map(Value::as_str).flat_map(split).collect(),
            Some(Value::String(s)) => split(s),
            _ => vec![],
        }
    }

    /// `Name: value` lines, or a list of `{ name, value }`.
    pub fn headers(&self) -> Result<Vec<(String, String)>, String> {
        match self.0.get("headers") {
            None | Some(Value::Null) => Ok(vec![]),
            Some(Value::String(s)) => s
                .lines()
                .filter(|l| !l.trim().is_empty())
                .map(|l| {
                    let (n, v) = l.split_once(':').ok_or("Write each header as Name: value")?;
                    Ok((n.trim().to_owned(), v.trim().to_owned()))
                })
                .collect(),
            Some(Value::Array(a)) => a
                .iter()
                .map(|h| {
                    match (h.get("name").and_then(Value::as_str), h.get("value").and_then(Value::as_str)) {
                        (Some(n), Some(v)) => Ok((n.trim().to_owned(), v.trim().to_owned())),
                        _ => Err("Each header needs a name and a value".to_owned()),
                    }
                })
                .collect(),
            Some(_) => Err("Write each header as Name: value".into()),
        }
    }
}

fn digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

/// Checks the settings of a channel before it is saved.
pub fn validate(kind: &str, config: &Value) -> Result<()> {
    let Some(definition) = channel_kinds().into_iter().find(|k| k.kind == kind) else {
        return Err(Error::field("kind", "This channel type does not exist"));
    };
    let Some(object) = config.as_object() else {
        return Err(Error::field("config", "The settings must be an object"));
    };
    let c = Settings(config);
    for f in &definition.fields {
        let fail = |m: String| Err(Error::field(f.name, m));
        if f.required && c.text(f.name).is_none() && c.list(f.name).is_empty() {
            return fail(format!("{} is required", f.label));
        }
        let Some(value) = object.get(f.name).filter(|v| !v.is_null()) else { continue };
        let fits = match f.field_type {
            "bool" => value.is_boolean() || matches!(value.as_str(), Some("true" | "false")),
            "list" => value.is_string() || value.as_array().is_some_and(|a| a.iter().all(Value::is_string)),
            "textarea" => value.is_string() || value.is_array(),
            _ => value.is_string() || value.is_number(),
        };
        if !fits {
            return fail(format!("{} has the wrong type", f.label));
        }
        let text = value.as_str().unwrap_or_default();
        if f.sensitive && text == MASK {
            return fail(format!("Enter the {} again", f.label.to_lowercase()));
        }
        if text.len() > if f.field_type == "textarea" { 32_768 } else { 2_048 } {
            return fail(format!("{} is too long", f.label));
        }
        if f.field_type != "textarea" && f.field_type != "list" && text.trim().contains(char::is_control) {
            return fail(format!("{} must be a single line", f.label));
        }
        if let Some(options) = &f.options
            && c.text(f.name).is_some_and(|v| !options.contains(&v.as_str()))
        {
            return fail(format!("Choose one of {}", options.join(", ")));
        }
    }
    check_details(kind, c)
}

fn check_details(kind: &str, c: Settings<'_>) -> Result<()> {
    let url = |name: &str, https: bool| -> Result<()> {
        let Some(v) = c.text(name) else { return Ok(()) };
        let ok = url::Url::parse(&v)
            .is_ok_and(|u| u.has_host() && (u.scheme() == "https" || (!https && u.scheme() == "http")));
        let expected = if https { "https://" } else { "http:// or https://" };
        if ok {
            Ok(())
        } else {
            Err(Error::field(name, format!("Enter a full address starting with {expected}")))
        }
    };
    let number = |name: &str| match c.text(name) {
        Some(v) if !digits(&v) => Err(Error::field(name, "Enter a number")),
        _ => Ok(()),
    };
    match kind {
        "email" => {
            let to = c.list("to");
            if to.len() > 20 {
                return Err(Error::field("to", "At most 20 recipients are possible"));
            }
            if let Some(bad) = to.iter().find(|a| a.parse::<Address>().is_err()) {
                return Err(Error::field("to", format!("{bad} is not an email address")));
            }
        }
        "discord" => {
            url("webhook_url", true)?;
            if !c.text("webhook_url").is_some_and(|u| u.contains("/api/webhooks/")) {
                return Err(Error::field("webhook_url", "A Discord webhook address contains /api/webhooks/"));
            }
            number("thread_id")?;
            if let Some(m) = c.text("mention")
                && platforms::discord_mention(&m).is_none()
            {
                return Err(Error::field("mention", "Enter a role ID, user:ID, @here or @everyone"));
            }
        }
        "slack" => {
            url("webhook_url", true)?;
            if let Some(m) = c.text("mention")
                && platforms::slack_mention(&m).is_none()
            {
                return Err(Error::field("mention", "Enter here, channel, a user ID or a user group ID"));
            }
        }
        "teams" => url("webhook_url", true)?,
        "mattermost" => url("webhook_url", false)?,
        "telegram" => {
            let token = c.text("bot_token").unwrap_or_default();
            let valid = token.split_once(':').is_some_and(|(id, key)| {
                digits(id)
                    && key.len() >= 20
                    && key.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
            });
            if !valid {
                return Err(Error::field("bot_token", "A bot token looks like 123456789:ABC-DEF..."));
            }
            let chat = c.text("chat_id").unwrap_or_default();
            if !digits(chat.strip_prefix('-').unwrap_or(&chat)) && !(chat.starts_with('@') && chat.len() > 1)
            {
                return Err(Error::field("chat_id", "Enter a number or @channelname"));
            }
            number("thread_id")?;
        }
        "ntfy" => {
            url("server_url", false)?;
            let topic = c.text("topic").unwrap_or_default();
            if topic.len() > 64 || !topic.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b)) {
                return Err(Error::field("topic", "Use up to 64 letters, digits, hyphens and underscores"));
            }
        }
        "gotify" => url("server_url", false)?,
        "webhook" => url("url", false)?,
        "http" => {
            // A dry run with sample data finds broken templates while the author is still here.
            let mut event = Event::new(EventKind::Test, "org", "test", "Test \"alert\"");
            event.message = "First line\nSecond line".into();
            let sample =
                Message { event, grouped: vec![], reminder: false, instance_name: "Monitorly".into() };
            platforms::custom_http(c, &sample).map_err(|(field, message)| Error::field(field, message))?;
        }
        _ => {}
    }
    Ok(())
}
