//! The emails Monitorly sends. Each function returns the subject, a plain-text version and an HTML
//! version. All values are escaped; addresses that are not web links are left out.
//!
//! The markup is table-based with inline styles because mail clients support little else. Dark mode
//! is a set of overrides that clients without support simply ignore.

use monitorly_core::Millis;

use crate::{
    Message,
    text::{self, Tone, escape_html as esc, link, one_line, time},
};

/// Subject, plain text and HTML.
pub type Rendered = (String, String, String);

/// One email, independent of its format.
#[derive(Default)]
struct Email<'a> {
    /// Name at the top: the instance or the status page.
    sender: &'a str,
    subject: String,
    status: Option<(Tone, String)>,
    heading: String,
    paragraphs: Vec<String>,
    facts: Vec<(&'a str, String)>,
    list: Option<(&'a str, Vec<String>)>,
    button: Option<(&'a str, String)>,
    /// Repeat the button's address as text, for mails people must be able to act on.
    show_address: bool,
    footer: Vec<String>,
    footer_link: Option<(&'a str, String)>,
}

/// An alert as sent by `email` channels.
pub fn alert(m: &Message) -> Rendered {
    let e = &m.event;
    let mut paragraphs = paragraphs(&e.message);
    if m.reminder {
        paragraphs.push("This problem was reported before and still persists.".into());
    }
    let heading = text::headline(m);
    let more = m.grouped.len();
    let subject = if more > 0 { format!("{heading} (and {more} more)") } else { heading.clone() };
    let grouped = text::grouped(m);
    Email {
        sender: &m.instance_name,
        subject,
        status: Some((Tone::of(e), text::label(e.kind).to_owned())),
        heading,
        paragraphs,
        facts: text::facts(m).into_iter().filter(|(n, _)| *n != "Status").collect(),
        list: (!grouped.is_empty()).then_some(("Also in this alert", grouped)),
        button: link(e.url.as_deref()).map(|u| ("Open details", u)),
        footer: vec![
            "You receive this email because a notification rule sends alerts to this address.".into(),
        ],
        ..Email::default()
    }
    .render()
}

pub fn verify_address(instance_name: &str, url: &str) -> Rendered {
    Email {
        sender: instance_name,
        subject: format!("Confirm your email address for {instance_name}"),
        heading: "Confirm your email address".into(),
        paragraphs: vec![format!(
            "Confirm that this address belongs to you to finish setting up your account on {instance_name}."
        )],
        button: link(Some(url)).map(|u| ("Confirm address", u)),
        show_address: true,
        footer: vec!["If you did not create an account, you can ignore this email.".into()],
        ..Email::default()
    }
    .render()
}

/// `valid_for` completes the sentence "This link works for ...", e.g. `1 hour`.
pub fn password_reset(instance_name: &str, url: &str, valid_for: &str) -> Rendered {
    Email {
        sender: instance_name,
        subject: format!("Reset your {instance_name} password"),
        heading: "Reset your password".into(),
        paragraphs: vec![
            format!("Somebody asked to reset the password of your account on {instance_name}."),
            format!("This link works once and for {valid_for}."),
        ],
        button: link(Some(url)).map(|u| ("Choose a new password", u)),
        show_address: true,
        footer: vec!["If this was not you, ignore this email. Your password stays the same.".into()],
        ..Email::default()
    }
    .render()
}

pub fn organisation_invitation(
    instance_name: &str,
    organisation: &str,
    invited_by: &str,
    role: &str,
    url: &str,
    expires_at: Millis,
) -> Rendered {
    Email {
        sender: instance_name,
        subject: format!("Join {organisation} on {instance_name}"),
        heading: format!("Join {organisation}"),
        paragraphs: vec![format!("{invited_by} invited you to {organisation} on {instance_name}.")],
        facts: vec![("Role", role.to_owned()), ("Valid until", time(expires_at))],
        button: link(Some(url)).map(|u| ("Accept invitation", u)),
        show_address: true,
        footer: vec!["If you do not expect this invitation, you can ignore this email.".into()],
        ..Email::default()
    }
    .render()
}

pub fn subscription_confirmation(page_name: &str, url: &str) -> Rendered {
    Email {
        sender: page_name,
        subject: format!("Confirm your subscription to {page_name}"),
        heading: "Confirm your subscription".into(),
        paragraphs: vec![format!(
            "Confirm that you want to receive incident and maintenance updates from {page_name} by email."
        )],
        button: link(Some(url)).map(|u| ("Confirm subscription", u)),
        show_address: true,
        footer: vec!["If you did not ask for this, ignore this email. You will not be subscribed.".into()],
        ..Email::default()
    }
    .render()
}

/// An incident or maintenance update for the subscribers of a status page.
#[derive(Debug, Clone, Default)]
pub struct StatusUpdate<'a> {
    pub page_name: &'a str,
    pub page_url: &'a str,
    pub unsubscribe_url: &'a str,
    pub title: &'a str,
    /// `investigating`, `identified`, `monitoring`, `resolved`, `scheduled`, `in_progress`,
    /// `completed` or `cancelled`.
    pub status: &'a str,
    /// Plain text; blank lines separate paragraphs.
    pub message: &'a str,
    pub components: &'a [String],
    /// Set for maintenance.
    pub starts_at: Option<Millis>,
    pub ends_at: Option<Millis>,
    pub at: Millis,
}

/// Send it with a `List-Unsubscribe` header as well, which mail clients turn into a button.
pub fn status_update(u: &StatusUpdate<'_>) -> Rendered {
    let tone = match u.status {
        "resolved" | "completed" => Tone::Up,
        "investigating" | "identified" => Tone::Down,
        "monitoring" => Tone::Degraded,
        _ => Tone::Neutral,
    };
    let status = sentence_case(u.status);
    let mut facts = vec![];
    if !u.components.is_empty() {
        facts.push(("Affected", u.components.join(", ")));
    }
    facts.extend(u.starts_at.map(|t| ("Starts", time(t))));
    facts.extend(u.ends_at.map(|t| ("Ends", time(t))));
    facts.push(("Posted", time(u.at)));
    Email {
        sender: u.page_name,
        subject: format!("[{}] {}: {}", u.page_name, status, u.title),
        status: Some((tone, status)),
        heading: u.title.to_owned(),
        paragraphs: paragraphs(u.message),
        facts,
        button: link(Some(u.page_url)).map(|l| ("View status page", l)),
        footer: vec![format!(
            "You receive this email because you subscribed to updates from {}.",
            u.page_name
        )],
        footer_link: link(Some(u.unsubscribe_url)).map(|l| ("Unsubscribe", l)),
        ..Email::default()
    }
    .render()
}

/// Sent from the settings page to check the mail server.
pub fn test(instance_name: &str) -> Rendered {
    Email {
        sender: instance_name,
        subject: format!("Test email from {instance_name}"),
        status: Some((Tone::Up, "Working".into())),
        heading: "Email delivery works".into(),
        paragraphs: vec![format!("{instance_name} can send email through the mail server you set up.")],
        footer: vec!["This email was sent from the instance settings.".into()],
        ..Email::default()
    }
    .render()
}

fn paragraphs(s: &str) -> Vec<String> {
    let s = s.replace("\r\n", "\n");
    s.split("\n\n").map(|p| p.trim().to_owned()).filter(|p| !p.is_empty()).collect()
}

fn sentence_case(s: &str) -> String {
    let s = s.replace('_', " ");
    let mut chars = s.chars();
    chars.next().map_or_else(String::new, |c| c.to_uppercase().chain(chars).collect())
}

impl Email<'_> {
    fn render(self) -> Rendered {
        (one_line(&self.subject), self.plain(), self.html())
    }

    fn plain(&self) -> String {
        let mut parts = vec![];
        let heading = one_line(&self.heading);
        parts.push(match &self.status {
            Some((_, s)) => format!("{heading}\nStatus: {s}"),
            None => heading,
        });
        parts.extend(self.paragraphs.iter().cloned());
        let facts: Vec<String> = self
            .facts
            .iter()
            .filter(|(_, v)| !v.is_empty())
            .map(|(n, v)| format!("{n}: {}", one_line(v)))
            .collect();
        if !facts.is_empty() {
            parts.push(facts.join("\n"));
        }
        if let Some((title, items)) = &self.list {
            parts.push(format!(
                "{title}:\n{}",
                items.iter().map(|i| format!("- {i}")).collect::<Vec<_>>().join("\n")
            ));
        }
        if let Some((label, url)) = &self.button {
            parts.push(format!("{label}:\n{url}"));
        }
        // "-- " starts a signature, which mail clients set apart.
        let mut footer = format!("-- \n{}", one_line(self.sender));
        for f in &self.footer {
            footer.push_str(&format!("\n{f}"));
        }
        if let Some((label, url)) = &self.footer_link {
            footer.push_str(&format!("\n{label}: {url}"));
        }
        parts.push(footer);
        parts.join("\n\n") + "\n"
    }

    fn html(&self) -> String {
        const FONT: &str =
            "font-family:'Hanken Grotesk',-apple-system,'Segoe UI',Roboto,Helvetica,Arial,sans-serif";
        let mut main = String::new();
        if let Some((tone, label)) = &self.status {
            let c = tone.css();
            main.push_str(&format!(
                r#"<p style="margin:0 0 12px;font-size:14px;line-height:20px;font-weight:600;color:{c}" class="{}"><span style="display:inline-block;width:10px;height:10px;border-radius:5px;background-color:{c};margin-right:8px" class="{}-dot"></span>{}</p>"#,
                class(*tone), class(*tone), esc(label),
            ));
        }
        main.push_str(&format!(
            r#"<h1 class="ink" style="margin:0 0 16px;font-size:22px;line-height:29px;font-weight:700;color:#131722;word-break:break-word">{}</h1>"#,
            esc(&one_line(&self.heading)),
        ));
        for p in &self.paragraphs {
            main.push_str(&format!(
                r#"<p class="body" style="margin:0 0 16px;font-size:15px;line-height:23px;color:#4a5265;word-break:break-word">{}</p>"#,
                esc(p).replace('\n', "<br>"),
            ));
        }
        let facts: Vec<_> = self.facts.iter().filter(|(_, v)| !v.is_empty()).collect();
        if !facts.is_empty() {
            main.push_str(r#"<table role="presentation" width="100%" cellpadding="0" cellspacing="0" border="0" style="margin:8px 0 20px;border-collapse:collapse">"#);
            for (n, v) in facts {
                main.push_str(&format!(
                    r#"<tr><td class="line muted" width="110" valign="top" style="width:110px;padding:9px 12px 9px 0;border-top:1px solid #dde1e9;font-size:14px;line-height:20px;color:#687084">{}</td><td class="line ink" valign="top" style="padding:9px 0;border-top:1px solid #dde1e9;font-size:14px;line-height:20px;color:#131722;word-break:break-word">{}</td></tr>"#,
                    esc(n), esc(&one_line(v)),
                ));
            }
            main.push_str("</table>");
        }
        if let Some((title, items)) = &self.list {
            main.push_str(&format!(
                r#"<p class="ink" style="margin:0 0 6px;font-size:14px;line-height:20px;font-weight:600;color:#131722">{}</p><ul class="body" style="margin:0 0 20px;padding:0 0 0 20px;font-size:14px;line-height:22px;color:#4a5265">"#,
                esc(title),
            ));
            for i in items {
                main.push_str(&format!("<li>{}</li>", esc(i)));
            }
            main.push_str("</ul>");
        }
        if let Some((label, url)) = &self.button {
            let url = esc(url);
            main.push_str(&format!(
                r##"<table role="presentation" cellpadding="0" cellspacing="0" border="0" style="margin:8px 0 4px"><tr><td class="button" bgcolor="#2f4de0" style="background-color:#2f4de0;border-radius:6px"><a href="{url}" class="button-text" style="display:inline-block;padding:10px 18px;font-size:15px;line-height:20px;font-weight:600;color:#ffffff;text-decoration:none">{}</a></td></tr></table>"##,
                esc(label),
            ));
            if self.show_address {
                main.push_str(&format!(
                    r#"<p class="muted" style="margin:16px 0 0;font-size:13px;line-height:19px;color:#687084">If the button does not work, open this address:<br><a href="{url}" class="link" style="color:#2a45cc;word-break:break-all">{url}</a></p>"#,
                ));
            }
        }
        let mut footer = self.footer.iter().map(|f| esc(f)).collect::<Vec<_>>().join("<br>");
        if let Some((label, url)) = &self.footer_link {
            footer.push_str(&format!(
                r#"<br><a href="{}" class="muted" style="color:#687084;text-decoration:underline">{}</a>"#,
                esc(url),
                esc(label),
            ));
        }
        // Shown by mail clients next to the subject.
        let preview =
            self.paragraphs.first().map(|p| esc(&text::truncate(&one_line(p), 140))).unwrap_or_default();
        format!(
            r##"<!DOCTYPE html>
<html lang="en" xmlns="http://www.w3.org/1999/xhtml">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<meta name="color-scheme" content="light dark">
<meta name="supported-color-schemes" content="light dark">
<title>{title}</title>
<style>
:root {{ color-scheme: light dark; supported-color-schemes: light dark; }}
@media (max-width: 620px) {{ .card {{ padding: 24px 20px !important; }} }}
@media (prefers-color-scheme: dark) {{
  .page {{ background-color: #0e1118 !important; }}
  .card {{ background-color: #161a24 !important; border-color: #283042 !important; }}
  .line {{ border-color: #283042 !important; }}
  .ink {{ color: #e9ecf3 !important; }}
  .body {{ color: #b0b8c9 !important; }}
  .muted {{ color: #8a93a8 !important; }}
  .link {{ color: #9fb0ff !important; }}
  .button {{ background-color: #5b75ff !important; }}
  .button-text {{ color: #0b0e16 !important; }}
  .up {{ color: #3fb87f !important; }} .up-dot {{ background-color: #3fb87f !important; }}
  .degraded {{ color: #e0a63f !important; }} .degraded-dot {{ background-color: #e0a63f !important; }}
  .down {{ color: #f0746a !important; }} .down-dot {{ background-color: #f0746a !important; }}
  .neutral {{ color: #9fb0ff !important; }} .neutral-dot {{ background-color: #9fb0ff !important; }}
}}
</style>
</head>
<body class="page" style="margin:0;padding:0;background-color:#f6f7f9">
<div style="display:none;max-height:0;overflow:hidden;mso-hide:all">{preview}</div>
<table role="presentation" class="page" width="100%" cellpadding="0" cellspacing="0" border="0" bgcolor="#f6f7f9" style="background-color:#f6f7f9">
<tr><td align="center" style="padding:32px 12px">
<table role="presentation" width="100%" cellpadding="0" cellspacing="0" border="0" style="max-width:580px;{FONT}">
<tr><td class="ink" style="padding:0 4px 14px;font-size:15px;line-height:20px;font-weight:700;color:#131722;{FONT}">{sender}</td></tr>
<tr><td class="card" bgcolor="#ffffff" style="background-color:#ffffff;border:1px solid #dde1e9;border-radius:10px;padding:28px 32px;text-align:left;{FONT}">{main}</td></tr>
<tr><td class="muted" style="padding:16px 4px 0;font-size:13px;line-height:19px;color:#687084;text-align:left;{FONT}">{footer}</td></tr>
</table>
</td></tr>
</table>
</body>
</html>
"##,
            title = esc(&one_line(&self.subject)),
            sender = esc(&one_line(self.sender)),
        )
    }
}

fn class(t: Tone) -> &'static str {
    match t {
        Tone::Up => "up",
        Tone::Degraded => "degraded",
        Tone::Down => "down",
        Tone::Neutral => "neutral",
    }
}
