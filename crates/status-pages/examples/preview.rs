//! Writes demo pages for every template and one page using every block.
//!
//! `cargo run -p monitorly-status-pages --example preview -- <output directory>`

use std::{collections::BTreeMap, error::Error, fs, path::PathBuf};

use chrono::{DateTime, Days};
use monitorly_core::model::MonitorStatus;
use monitorly_status_pages::{
    MessageOptions, RenderOptions, badge_svg, data::*, normalise, render, render_message_page,
    render_password_page, schema::*, templates, validate,
};
use serde_json::json;

const NOW: i64 = 1_798_034_700_000;
const HOUR: i64 = 3_600_000;

/// Deterministic noise in 0..1.
fn noise(seed: u64) -> f64 {
    let mut x = seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    (x ^ (x >> 31)) as f64 / u64::MAX as f64
}

fn monitor(
    id: &str,
    name: &str,
    status: MonitorStatus,
    base: f64,
    bad: &[(usize, i64)],
    from: usize,
) -> PublicMonitor {
    let seed = id.bytes().fold(7u64, |a, b| a.wrapping_mul(31).wrapping_add(b.into()));
    let today = DateTime::from_timestamp_millis(NOW).unwrap_or_default().date_naive();
    let days: Vec<DayUptime> = (0..365)
        .map(|i| {
            let ago = 364 - i;
            let down = bad.iter().find(|(d, _)| *d == ago).map_or(0, |(_, m)| m * 60_000);
            DayUptime {
                date: today.checked_sub_days(Days::new(ago as u64)).unwrap_or(today).to_string(),
                uptime_pct: (ago < from).then(|| 100.0 - down as f64 / 864_000.0),
                downtime_ms: down,
            }
        })
        .collect();
    let uptime = [1u16, 7, 30, 90, 365]
        .into_iter()
        .map(|p| {
            let known: Vec<f64> = days[365 - usize::from(p)..].iter().filter_map(|d| d.uptime_pct).collect();
            (p, Some(known.iter().sum::<f64>() / known.len().max(1) as f64))
        })
        .collect();
    let latency = (0..720 * 2)
        .map(|i| {
            let at = NOW - (720 * 2 - i) * HOUR / 2;
            let hour = (at / HOUR % 24) as f64;
            let swing = ((hour - 14.0) / 24.0 * std::f64::consts::TAU).cos() * 0.18;
            let spike = if noise(seed ^ i as u64 ^ 99) > 0.97 { 0.7 } else { 0.0 };
            let v = base * (1.0 + swing + (noise(seed ^ i as u64) - 0.5) * 0.2 + spike);
            let offline = status == MonitorStatus::Down && (720 * 2 - i) < 5;
            LatencyPoint { at, avg_ms: (!offline).then_some(v) }
        })
        .collect();
    PublicMonitor {
        id: id.into(),
        name: name.into(),
        status,
        latency_ms: (status != MonitorStatus::Down).then_some(base * 1.04),
        days,
        uptime,
        latency,
    }
}

fn update(status: &str, message: &str, at: i64) -> PublicUpdate {
    PublicUpdate { status: status.into(), message: message.into(), at }
}

fn incidents(open: bool) -> Vec<PublicIncident> {
    let mut all = vec![
        PublicIncident {
            id: "inc_3".into(),
            title: "Card payments declined for some customers".into(),
            status: "monitoring".into(),
            severity: "major".into(),
            started_at: NOW - 95 * 60_000,
            resolved_at: None,
            monitors: vec!["mon_pay".into()],
            updates: vec![
                update(
                    "monitoring",
                    "Our payment processor has rolled back the faulty release and authorisations are recovering. We are watching success rates before closing this.",
                    NOW - 12 * 60_000,
                ),
                update(
                    "identified",
                    "The processor confirmed a faulty release on its side. **Retrying a declined payment is safe**, customers are never charged twice.",
                    NOW - 58 * 60_000,
                ),
                update(
                    "investigating",
                    "Around 8% of card authorisations are being declined. Bank transfers are not affected.",
                    NOW - 90 * 60_000,
                ),
            ],
        },
        PublicIncident {
            id: "inc_2".into(),
            title: "Slow dashboard in Europe".into(),
            status: "resolved".into(),
            severity: "minor".into(),
            started_at: NOW - 5 * 24 * HOUR,
            resolved_at: Some(NOW - 5 * 24 * HOUR + 47 * 60_000),
            monitors: vec!["mon_web".into(), "mon_api".into()],
            updates: vec![
                update(
                    "resolved",
                    "Response times have been back to normal for 30 minutes.",
                    NOW - 5 * 24 * HOUR + 47 * 60_000,
                ),
                update(
                    "identified",
                    "A cache node in Frankfurt ran out of memory. Traffic now goes to its neighbours.",
                    NOW - 5 * 24 * HOUR + 16 * 60_000,
                ),
            ],
        },
        PublicIncident {
            id: "inc_1".into(),
            title: "Email notifications delayed".into(),
            status: "resolved".into(),
            severity: "major".into(),
            started_at: NOW - 11 * 24 * HOUR,
            resolved_at: Some(NOW - 11 * 24 * HOUR + 133 * 60_000),
            monitors: vec!["mon_mail".into()],
            updates: vec![
                update(
                    "resolved",
                    "All queued messages were delivered by 15:40. Nothing was lost.",
                    NOW - 11 * 24 * HOUR + 133 * 60_000,
                ),
                update(
                    "investigating",
                    "Outgoing email is queued and arrives up to an hour late.",
                    NOW - 11 * 24 * HOUR,
                ),
            ],
        },
    ];
    if !open {
        all.remove(0);
    }
    all
}

fn data(problem: Option<MonitorStatus>) -> PageData {
    let monitors = [
        monitor("mon_web", "Website", MonitorStatus::Up, 84.0, &[(5, 22), (47, 9)], 365),
        monitor("mon_api", "Public API", MonitorStatus::Up, 132.0, &[(5, 47), (31, 4), (72, 190)], 365),
        monitor(
            "mon_pay",
            "Payments",
            problem.unwrap_or(MonitorStatus::Up),
            215.0,
            &[(0, if problem.is_some() { 95 } else { 0 }), (58, 31)],
            365,
        ),
        monitor("mon_mail", "Email delivery", MonitorStatus::Up, 48.0, &[(11, 133)], 365),
        monitor("mon_cdn", "Asset CDN", MonitorStatus::Up, 19.0, &[], 26),
    ];
    PageData {
        generated_at: NOW,
        monitors: monitors.into_iter().map(|m| (m.id.clone(), m)).collect(),
        incidents: incidents(problem.is_some()),
        maintenance: vec![PublicMaintenance {
            id: "mnt_1".into(),
            title: "Database upgrade".into(),
            description:
                "We move to a newer database version. Expect up to five minutes of read-only access.".into(),
            status: "scheduled".into(),
            starts_at: NOW + 4 * 24 * HOUR + 9 * HOUR,
            ends_at: NOW + 4 * 24 * HOUR + 11 * HOUR,
            monitors: vec!["mon_api".into(), "mon_web".into()],
        }],
        announcements: vec![
            PublicAnnouncement {
                provider_id: "hetzner".into(),
                provider: "Hetzner".into(),
                kind: "maintenance".into(),
                title: "Router maintenance in FSN1-DC14".into(),
                state: "scheduled".into(),
                url: Some("https://status.hetzner.com".into()),
                starts_at: NOW + 30 * HOUR,
                ends_at: Some(NOW + 32 * HOUR),
            },
            PublicAnnouncement {
                provider_id: "ovhcloud".into(),
                provider: "OVHcloud".into(),
                kind: "incident".into(),
                title: "Increased latency towards Warsaw".into(),
                state: "active".into(),
                url: None,
                starts_at: NOW - 3 * HOUR,
                ends_at: None,
            },
        ],
        plugin_blocks: BTreeMap::from([(
            "plug".to_owned(),
            json!({"nodes": [
                {"type": "group", "title": "Build queue", "direction": "row", "children": [
                    {"type": "stat", "label": "Waiting jobs", "value": "12", "tone": "degraded", "detail": "usually 3"},
                    {"type": "stat", "label": "Median wait", "value": "48", "unit": "s"}]},
                {"type": "progress", "label": "Runners in use", "value": 70.8, "detail": "34 of 48"},
                {"type": "sparkline", "label": "Jobs per minute", "points": [3, 5, 4, 8, null, 9, 7, 11, 12, 6, 5, 9]},
                {"type": "list", "items": [
                    {"text": "Linux", "detail": "18 s"},
                    {"text": "macOS", "detail": "2 min", "url": "https://example.com"}]},
                {"type": "table", "columns": ["Pool", "Region", "State"], "rows": [
                    [{"text": "large"}, {"text": "eu-central"}, {"text": "ready", "tone": "up"}],
                    [{"text": "small"}, {"text": "us-east"}, {"text": "scaling", "tone": "degraded"}]]},
                {"type": "badge", "text": "Autoscaling on", "tone": "up"},
                {"type": "text", "text": "Figures refresh every minute."}
            ]}),
        )]),
    }
}

fn refs() -> Vec<MonitorRef> {
    [
        ("mon_web", ""),
        ("mon_api", "REST and webhook endpoints"),
        ("mon_pay", ""),
        ("mon_mail", ""),
        ("mon_cdn", ""),
    ]
    .map(|(id, d)| MonitorRef { id: id.into(), label: String::new(), description: d.into() })
    .to_vec()
}

fn showcase() -> monitorly_core::Result<Layout> {
    let block = |id: &str, kind: &str, props: serde_json::Value, style: serde_json::Value| json!({"id": id, "type": kind, "props": props, "style": style});
    let monitors = json!(refs());
    let card = json!({"frame": "surface"});
    let social =
        ["github", "mastodon", "bluesky", "linkedin", "x", "discord", "telegram", "youtube", "website"]
            .map(|n| json!({"network": n, "url": "https://example.com"}));
    normalise(json!({
        "version": 1,
        "theme": {"mode": "auto", "font_body": "humanist", "font_heading": "humanist", "radius": 14, "width": 1040, "surface_style": "raised",
            "colors": {"background": "#f3f1ec", "surface": "#ffffff", "text": "#1d2430", "muted": "#5d6470", "border": "#dcd8cf", "accent": "#0b6e6e", "up": "#23855b", "degraded": "#c98a1b", "down": "#bf3b3b", "maintenance": "#5a6fa8"}},
        "settings": {"title": "Kaffeehaus Technik", "language": "de", "timezone": "Europe/Berlin", "description": "Betriebsstatus"},
        "sections": [
            {"id": "top", "style": {"width": "full", "background": {"kind": "gradient", "from": "#0b4f55", "to": "#123a5a", "angle": 100}, "padding_y": 36, "margin_bottom": 32},
             "columns": [{"id": "c1", "span": 12, "blocks": [
                block("h", "header", json!({"title": "Kaffeehaus Technik", "show_subscribe": true, "links": [{"label": "Startseite", "url": "https://example.com"}, {"label": "Hilfe", "url": "https://example.com/hilfe"}]}), json!({"margin_bottom": 32})),
                block("o", "overall_status", json!({"variant": "text"}), json!({"margin_bottom": 0}))]}]},
            {"id": "a", "columns": [{"id": "c2", "span": 12, "blocks": [
                block("ai", "active_incidents", json!({"title": "Aktuelle Störungen", "show_empty": true}), json!({})),
                block("ml", "monitor_list", json!({"title": "Kompakte Liste", "monitors": monitors, "density": "compact", "show_latency": true}), card.clone()),
                block("sg", "service_groups", json!({"groups": [
                    {"name": "Kundenbereich", "monitors": [{"id": "mon_web"}, {"id": "mon_api", "label": "Schnittstelle"}]},
                    {"name": "Im Hintergrund", "collapsed": true, "monitors": [{"id": "mon_mail"}, {"id": "mon_cdn"}]}], "days": 365}), card.clone())]}]},
            {"id": "b", "columns": [
                {"id": "c3", "span": 7, "blocks": [
                    block("rc", "response_chart", json!({"title": "Antwortzeit", "monitors": ["mon_pay", "mon_api", "mon_web", "mon_mail"], "hours": 168, "height": 220}), card.clone())]},
                {"id": "c4", "span": 5, "blocks": [
                    block("plug", "plugin", json!({"plugin_id": "ci", "component": "queue"}), card.clone())]}]},
            {"id": "b2", "columns": [
                {"id": "c5", "span": 6, "blocks": [
                    block("us", "uptime_stats", json!({"title": "Verfügbarkeit im Vergleich", "monitors": ["mon_web", "mon_api", "mon_pay"], "periods": [7, 30, 90]}), card.clone())]},
                {"id": "c6", "span": 6, "blocks": [
                    block("u1", "uptime_stats", json!({"title": "Gesamt", "periods": [1, 30, 365]}), card.clone()),
                    block("rc1", "response_chart", json!({"title": "Webseite", "monitors": ["mon_web"], "hours": 24, "height": 110}), card.clone())]}]},
            {"id": "d", "columns": [{"id": "c7", "span": 12, "blocks": [
                block("ma", "maintenance", json!({"title": "Geplante Wartung"}), json!({"margin_bottom": 40})),
                block("pa", "provider_announcements", json!({"title": "Meldungen unserer Anbieter", "providers": ["hetzner", "ovhcloud"]}), json!({"margin_bottom": 40})),
                block("ih", "incident_history", json!({"title": "Verlauf", "days": 6, "show_empty_days": true}), json!({}))]}]},
            {"id": "e", "style": {"background": {"kind": "solid", "color": "#0b4f55"}, "padding_y": 32, "padding_x": 32}, "columns": [
                {"id": "c8", "span": 6, "blocks": [
                    block("tx", "text", json!({"markdown": "## Über diese Seite\n\nWir messen jede Minute aus **drei Regionen**. Details stehen in der [Dokumentation](https://example.com).\n\n- Messung über HTTPS\n- `GET /health` alle 60 Sekunden"}), json!({"margin_bottom": 0}))]},
                {"id": "c9", "span": 6, "blocks": [
                    block("sf", "subscribe_form", json!({"title": "Per E-Mail informieren", "description": "Eine Nachricht bei jeder neuen Störung.", "button": "Anmelden"}), json!({"margin_bottom": 0}))]}]},
            {"id": "f", "columns": [
                {"id": "ca", "span": 4, "blocks": [block("co", "contact", json!({"title": "Kontakt", "email": "hilfe@example.com", "phone": "+49 30 123456", "url": "https://example.com/hilfe", "note": "Werktags von 8 bis 18 Uhr"}), json!({}))]},
                {"id": "cb", "span": 4, "blocks": [
                    block("hd", "heading", json!({"text": "Mehr erfahren", "level": 3}), json!({"margin_bottom": 12})),
                    block("bt", "button", json!({"label": "Zum Kundenbereich", "url": "https://example.com"}), json!({"margin_bottom": 12})),
                    block("bo", "button", json!({"label": "Dokumentation", "url": "https://example.com", "variant": "outline"}), json!({}))]},
                {"id": "cc", "span": 4, "blocks": [
                    block("so", "social_links", json!({"links": social}), json!({}))]}]},
            {"id": "g", "columns": [{"id": "cd", "span": 12, "blocks": [
                block("sep", "separator", json!({"variant": "line", "spacing": 32}), json!({})),
                block("ft", "footer", json!({"text": "© 2026 Kaffeehaus Technik GmbH", "links": [{"label": "Impressum", "url": "https://example.com/i"}, {"label": "Datenschutz", "url": "https://example.com/d"}]}), json!({"margin_bottom": 0}))]}]}
        ]
    }))
}

fn main() -> Result<(), Box<dyn Error>> {
    let dir: PathBuf = std::env::args_os().nth(1).ok_or("usage: preview <output directory>")?.into();
    fs::create_dir_all(&dir)?;
    let options = |editor| RenderOptions {
        base_path: "/status/acme",
        editor,
        nonce: "preview",
        notice: None,
        subscriptions_enabled: true,
        canonical_url: None,
        indexable: true,
    };
    let write = |name: &str, html: String| fs::write(dir.join(format!("{name}.html")), html);
    for (name, title, problem) in [
        ("classic", "Northwind", None),
        ("minimal", "Fernweh", None),
        ("detailed", "Harbour Cloud", Some(MonitorStatus::Down)),
    ] {
        let layout = templates::by_name(name, title, &refs());
        validate(&layout)?;
        write(name, render(&layout, &data(problem), &options(false)))?;
    }
    let classic = templates::by_name("classic", "Northwind", &refs());
    write("classic-incident", render(&classic, &data(Some(MonitorStatus::Degraded)), &options(false)))?;
    let empty = PageData { generated_at: NOW, ..PageData::default() };
    write("editor-empty", render(&templates::by_name("detailed", "New page", &[]), &empty, &options(true)))?;
    let showcase = showcase()?;
    validate(&showcase)?;
    write("showcase", render(&showcase, &data(Some(MonitorStatus::Degraded)), &options(false)))?;
    let theme = Theme::default();
    write(
        "password",
        render_password_page(
            "Northwind",
            &theme,
            "/status/acme",
            Some("That password is not correct."),
            "preview",
        ),
    )?;
    let message = MessageOptions {
        nonce: "preview",
        language: "en",
        action: Some(("Back to status page", "/status/acme")),
    };
    write(
        "message",
        render_message_page(
            "Northwind",
            &theme,
            "You are unsubscribed",
            "We no longer send updates to this address.",
            &message,
        ),
    )?;
    fs::write(dir.join("badge.svg"), badge_svg("Northwind", MonitorStatus::Up))?;
    println!("{}", dir.display());
    Ok(())
}
