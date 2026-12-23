//! Writes every email as an HTML and a text file, to check the design in a browser:
//! `cargo run -p monitorly-notifications --example preview_emails -- <directory>`

use monitorly_core::event::{Event, EventKind, EventMonitor};
use monitorly_notifications::{Message, email_templates as t};

fn main() -> std::io::Result<()> {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| "email-previews".into()));
    std::fs::create_dir_all(&dir)?;
    let event = |kind, title: &str, message: &str| Event {
        message: message.into(),
        url: Some("https://monitorly.example.com/monitors/mon_1".into()),
        monitor: Some(EventMonitor {
            id: "mon_1".into(),
            name: "API gateway".into(),
            kind: "http".into(),
            target: "https://api.example.com/health".into(),
            group_id: None,
            tags: vec!["production".into(), "eu".into()],
        }),
        ..Event::new(kind, "org_1", "mon_1", title)
    };
    let alert = |event, grouped| {
        t::alert(&Message { event, grouped, reminder: false, instance_name: "Monitorly".into() })
    };
    let at = monitorly_core::now_ms();
    let components = ["API".to_owned(), "Dashboard".to_owned()];
    let update = t::StatusUpdate {
        page_name: "Example status",
        page_url: "https://status.example.com",
        unsubscribe_url: "https://status.example.com/unsubscribe?token=x",
        title: "Slow responses from the API",
        status: "identified",
        message: "We found the cause and are rolling out a fix.\n\nRequests may take up to ten seconds until then.",
        components: &components,
        at,
        ..Default::default()
    };
    let mails = [
        (
            "alert-down",
            alert(
                event(
                    EventKind::MonitorDown,
                    "API gateway is down",
                    "Expected status 200 but received 503. Confirmed from 3 of 3 locations.",
                ),
                vec![
                    event(EventKind::MonitorDown, "Checkout is down", ""),
                    event(EventKind::MonitorDegraded, "Search is slow", ""),
                ],
            ),
        ),
        (
            "alert-up",
            alert(
                event(EventKind::MonitorUp, "API gateway is up again", "It was down for 12 minutes."),
                vec![],
            ),
        ),
        ("verify", t::verify_address("Monitorly", "https://monitorly.example.com/verify?token=abc")),
        ("reset", t::password_reset("Monitorly", "https://monitorly.example.com/reset?token=abc", "1 hour")),
        (
            "invitation",
            t::organisation_invitation(
                "Monitorly",
                "Example Ltd",
                "Sam Reed",
                "Editor",
                "https://monitorly.example.com/invite?token=abc",
                at,
            ),
        ),
        (
            "subscription",
            t::subscription_confirmation("Example status", "https://status.example.com/confirm?token=abc"),
        ),
        ("status-update", t::status_update(&update)),
        ("test", t::test("Monitorly")),
    ];
    for (name, (subject, text, html)) in mails {
        std::fs::write(dir.join(format!("{name}.html")), html)?;
        std::fs::write(dir.join(format!("{name}.txt")), format!("Subject: {subject}\n\n{text}"))?;
    }
    println!("Wrote the previews to {}", dir.display());
    Ok(())
}
