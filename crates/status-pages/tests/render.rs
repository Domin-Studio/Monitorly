//! Structure of the rendered page.

mod common;

use std::time::Instant;

use common::{NOW, full_layout, options};
use monitorly_core::model::MonitorStatus;
use monitorly_status_pages::{
    RenderOptions, atom_feed, badge_svg, data::*, normalise, overall_status, render, render_password_page,
    render_password_page_in, schema::*, summary_json, templates, validate,
};
use serde_json::json;

fn monitor(id: &str, status: MonitorStatus) -> PublicMonitor {
    let start = chrono::NaiveDate::from_ymd_opt(2026, 9, 25).unwrap();
    PublicMonitor {
        id: id.into(),
        name: format!("Service {id}"),
        status,
        latency_ms: Some(42.0),
        days: (0..90)
            .map(|i| DayUptime {
                date: (start + chrono::Days::new(i)).to_string(),
                uptime_pct: (i > 9).then_some(if i == 50 { 98.0 } else { 100.0 }),
                downtime_ms: if i == 50 { 1_728_000 } else { 0 },
            })
            .collect(),
        uptime: [(1, Some(100.0)), (7, Some(100.0)), (30, Some(99.93)), (90, Some(99.978))].into(),
        latency: (0..48)
            .map(|i| LatencyPoint { at: NOW - (48 - i) * 1_800_000, avg_ms: Some(40.0) })
            .collect(),
    }
}

fn refs(ids: &[&str]) -> Vec<MonitorRef> {
    ids.iter()
        .map(|id| MonitorRef { id: (*id).into(), label: String::new(), description: String::new() })
        .collect()
}

fn page(monitors: &[(&str, MonitorStatus)]) -> (Layout, PageData) {
    let ids: Vec<_> = monitors.iter().map(|(id, _)| *id).collect();
    let data = PageData {
        generated_at: NOW,
        monitors: monitors.iter().map(|(id, s)| ((*id).to_owned(), monitor(id, *s))).collect(),
        ..PageData::default()
    };
    (templates::by_name("classic", "Acme", &refs(&ids)), data)
}

fn body(html: &str) -> &str {
    &html[html.find("<body>").unwrap()..]
}

#[test]
fn templates_are_valid_and_render() {
    let (_, data) = page(&[("a", MonitorStatus::Up)]);
    let ids: Vec<String> = (0..300).map(|i| format!("m{i}")).collect();
    let many = refs(&ids.iter().map(String::as_str).collect::<Vec<_>>());
    for name in templates::NAMES.into_iter().chain(["unknown"]) {
        for monitors in [refs(&[]), refs(&["a"]), many.clone()] {
            let layout = templates::by_name(name, "Acme", &monitors);
            validate(&layout).unwrap();
            // Storing and loading a template changes nothing.
            assert_eq!(normalise(serde_json::to_value(&layout).unwrap()).unwrap(), layout);
            let html = render(&layout, &data, &options(false));
            assert_eq!(body(&html).matches("<h1").count(), 1, "{name}");
            assert!(html.contains("<main id=\"content\">"));
        }
    }
}

#[test]
fn overall_status_prefers_the_most_serious_state() {
    use MonitorStatus::*;
    let status = |s: &[MonitorStatus]| {
        let named: Vec<_> = ["a", "b", "c"].into_iter().zip(s.iter().copied()).collect();
        let (layout, data) = page(&named);
        overall_status(&layout, &data)
    };
    assert_eq!(status(&[]), Up);
    assert_eq!(status(&[Up, Paused, Pending]), Up);
    assert_eq!(status(&[Pending, Paused]), Pending);
    assert_eq!(status(&[Up, Maintenance]), Maintenance);
    assert_eq!(status(&[Maintenance, Degraded]), Degraded);
    assert_eq!(status(&[Up, Down, Degraded]), Down);

    let (layout, mut data) = page(&[("a", Up)]);
    data.monitors.insert("private".into(), monitor("private", Down));
    assert_eq!(overall_status(&layout, &data), Up, "monitors the page does not show are ignored");
    data.incidents = common::data().incidents;
    assert_eq!(overall_status(&layout, &data), Degraded, "an open incident contradicts all clear");
}

#[test]
fn uptime_bars_describe_each_day() {
    let (layout, data) = page(&[("a", MonitorStatus::Up)]);
    let html = render(&layout, &data, &options(false));
    let bars = &html[html.find("<div class=\"bars").unwrap()..];
    let bars = &bars[..bars.find("</div>").unwrap()];
    assert_eq!(bars.matches("<i").count(), 90);
    assert_eq!(bars.matches("class=\"n\"").count(), 10);
    assert!(bars.contains("<i class=\"g\" title=\"14 Nov: 98%, down for 28 min\">"), "{bars}");
    assert!(bars.contains("title=\"23 Dec: no downtime\""));
    assert!(
        bars.contains(
            "role=\"img\" aria-label=\"Uptime – Last 90 days: 99.97%; 14 Nov: 98%, down for 28 min\""
        )
    );
}

#[test]
fn long_ranges_are_grouped_and_short_histories_padded() {
    let (mut layout, data) = page(&[("a", MonitorStatus::Up)]);
    for (days, bars) in [(365u16, 73), (30, 30), (91, 46)] {
        for block in layout.sections.iter_mut().flat_map(|s| &mut s.columns).flat_map(|c| &mut c.blocks) {
            if let BlockKind::MonitorList { days: d, .. } = &mut block.kind {
                *d = days;
            }
        }
        let html = render(&layout, &data, &options(false));
        let strip = html.split("<div class=\"bars").nth(1).unwrap().split("</div>").next().unwrap();
        assert_eq!(strip.matches("<i").count(), bars, "{days} days");
        assert!(html.contains(&format!("{days} days ago")));
    }
}

#[test]
fn empty_blocks_vanish_when_published_and_explain_themselves_in_the_editor() {
    let layout = templates::by_name("detailed", "New", &[]);
    let data = PageData { generated_at: NOW, ..PageData::default() };
    let published = render(&layout, &data, &options(false));
    assert!(!body(&published).contains("block-monitor_list") && !published.contains("data-block"));
    let editor = render(&layout, &data, &options(true));
    for part in ["Choose monitors to list here", "data-section=\"s", "data-column=\"c", "data-block=\"b"] {
        assert!(editor.contains(part), "{part}");
    }
}

#[test]
fn editor_output_is_inert() {
    let html = render(&common::layout(), &common::data(), &options(true));
    let html = body(&html);
    assert!(!html.contains("<script") && !html.contains("action=") && !html.contains("type=\"submit\""));
    let links: Vec<_> =
        html.split("<a").skip(1).filter(|a| a.split('>').next().unwrap().contains("href")).collect();
    assert_eq!(links.len(), 1, "only the skip link remains: {links:?}");
}

#[test]
fn published_page_is_self_contained() {
    let html = render(&common::layout(), &common::data(), &options(false));
    assert!(
        html.contains("action=\"/status/acme/subscribe\"")
            && html.contains("href=\"/status/acme/feed.atom\"")
    );
    assert!(html.contains("<style nonce=\"n0nce\">") && html.contains("<script nonce=\"n0nce\">"));
    assert!(!html.contains(" style=\""), "inline styles would need unsafe-inline");
    assert!(html.contains("content=\"https://status.example.com/assets/ast_social\""));
    assert!(html.contains("<link rel=\"canonical\" href=\"https://status.example.com/\">"));
    assert!(html.contains(".page .title{color:red;}"));
    assert!(!html.contains("@import") && !html.contains("url(http"));

    let hidden =
        RenderOptions { indexable: false, subscriptions_enabled: false, base_path: "", ..options(false) };
    let html = render(&common::layout(), &common::data(), &hidden);
    assert!(html.contains("noindex") && !html.contains("<form") && html.contains("href=\"/feed.atom\""));
}

#[test]
fn incidents_appear_once() {
    let html = render(&common::layout(), &common::data(), &options(false));
    assert_eq!(html.matches("id=\"incident-inc_1\"").count(), 1);
    assert_eq!(html.matches("id=\"incident-inc_2\"").count(), 1);
    assert!(html.contains("Affects Website, Legacy system"), "labels replace IDs");
    assert!(html.contains("Lasted 4 h") && html.contains("Earlier updates (1)"));
    assert!(html.contains("<li><h3 class=\"day\"><time datetime=\"2026-12-22\">"));
}

#[test]
fn unknown_monitor_ids_are_not_published() {
    let (layout, mut data) = page(&[("a", MonitorStatus::Up)]);
    let mut incidents = common::data().incidents;
    incidents[0].monitors = vec!["mon_0192secret".into()];
    data.incidents = incidents;
    let html = render(&layout, &data, &options(false));
    assert!(!html.contains("mon_0192secret"));
}

#[test]
fn page_language_covers_labels_dates_and_numbers() {
    let (mut layout, data) = page(&[("a", MonitorStatus::Up)]);
    for (lang, all_up, today) in [
        ("de", "Alle Systeme funktionieren", "Heute"),
        ("fr", "Tous les systèmes sont opérationnels", "Aujourd’hui"),
        ("es", "Todos los sistemas funcionan", "Hoy"),
        ("pl", "Wszystkie systemy działają", "Dzisiaj"),
        ("nl", "Alle systemen werken", "Vandaag"),
        ("pt-BR", "Todos os sistemas estão operacionais", "Hoje"),
        ("it", "Tutti i sistemi sono operativi", "Oggi"),
        ("tlh", "All systems operational", "Today"),
    ] {
        layout.settings.language = lang.into();
        let html = render(&layout, &data, &options(false));
        assert!(html.contains(&format!("<html lang=\"{lang}\">")));
        assert!(html.contains(all_up) && html.contains(today), "{lang}");
        assert_eq!(html.contains("99,97%"), lang != "tlh", "{lang}");
    }
}

#[test]
fn styles_apply_to_sections_and_blocks() {
    let html = render(&common::layout(), &common::data(), &options(false));
    for part in [
        "class=\"section s-s1 w-full\"",
        "framed f-surface a-center hide-mobile",
        ".s-s1{background:linear-gradient(90deg,#102030,#203040);",
        ".span-8{grid-column:span 8}",
        ".b-image .pic{width:50%}",
        ".b-chart .plot,.b-chart .chart-y{height:200px}",
        "body::before{content:\"\";position:fixed;inset:0;z-index:-1;background:linear-gradient(#ffffffcc,#ffffffcc),url(\"/assets/ast_bg\")",
        "surface-raised",
    ] {
        assert!(html.contains(part), "{part}");
    }
}

#[test]
fn normalise_repairs_what_it_can() {
    let layout = normalise(json!({
        "theme": {"mode": "sepia", "font_size": 90, "width": 10, "colors": {"text": "red"}},
        "settings": {"timezone": "Mars/Base"},
        "sections": [
            {"columns": [{"blocks": [{"type": "heading", "props": {"text": "x", "level": 9}}]}, {}]},
            {"id": "s1", "columns": [{"id": "s1", "span": 40, "blocks": []}]},
        ],
        "future": true,
    }))
    .unwrap();
    assert_eq!(layout.version, SCHEMA_VERSION);
    assert_eq!((layout.theme.mode.as_str(), layout.theme.font_size, layout.theme.width), ("auto", 20, 640));
    assert_eq!(layout.theme.colors.text, Palette::light().text);
    assert_eq!(layout.settings.timezone, "");
    assert_eq!(layout.sections[0].columns[1].span, 6);
    assert!(matches!(layout.sections[0].columns[0].blocks[0].kind, BlockKind::Heading { level: 4, .. }));
    validate(&layout).unwrap();
}

#[test]
fn normalise_reports_where_parsing_failed() {
    for (doc, field) in [
        (json!([]), "layout"),
        (json!({"sections": 3}), "sections"),
        (
            json!({"sections": [{"columns": [{"blocks": [{"type": "hologram", "props": {}}]}]}]}),
            "sections[0].columns[0].blocks[0]",
        ),
    ] {
        match normalise(doc) {
            Err(monitorly_core::Error::Validation { fields, .. }) => {
                assert!(fields.keys().any(|k| k.starts_with(field)), "{field}: {fields:?}");
            }
            other => panic!("{other:?}"),
        }
    }
}

#[test]
fn validate_enforces_limits() {
    let base = full_layout();
    validate(&normalise(base.clone()).unwrap()).unwrap();
    let rejects = |path: &str, value: serde_json::Value, field: &str| {
        let mut doc = base.clone();
        *doc.pointer_mut(path).unwrap_or_else(|| panic!("{path}")) = value;
        let layout: Layout = serde_json::from_value(doc).unwrap();
        match validate(&layout) {
            Err(monitorly_core::Error::Validation { fields, .. }) => {
                assert!(fields.contains_key(field), "{path}: expected {field} in {fields:?}");
            }
            other => panic!("{path}: {other:?}"),
        }
    };
    let section = base["sections"][2].clone();
    rejects("/sections", json!(vec![section.clone(); 61]), "sections");
    rejects("/sections/2/id", json!("s1"), "sections[2].id");
    rejects("/sections/2/id", json!("a b"), "sections[2].id");
    rejects("/sections/2/id", json!("x".repeat(65)), "sections[2].id");
    rejects("/sections/2/columns", json!([]), "sections[2].columns");
    rejects("/sections/1/columns/0/span", json!(9), "sections[1].columns");
    rejects("/sections/1/columns/0/span", json!(0), "sections[1].columns[0].span");
    let block = section["columns"][0]["blocks"][0].clone();
    rejects("/sections/2/columns/0/blocks", json!(vec![block; 301]), "sections");
    rejects("/theme/colors/accent", json!("blue"), "theme.colors.accent");
    rejects("/theme/mode", json!("sepia"), "theme.mode");
    rejects("/theme/background/url", json!("https://example.com/x.png"), "theme.background.url");
    rejects("/settings/title", json!("x".repeat(201)), "settings.title");
    rejects("/settings/custom_css", json!("x".repeat(70_000)), "settings.custom_css");
    rejects("/settings/timezone", json!("Mars/Base"), "settings.timezone");
    rejects("/settings/language", json!("en\""), "settings.language");
    let side = "/sections/1/columns/1/blocks";
    rejects(
        &format!("{side}/2/props/link"),
        json!("javascript:alert(1)"),
        "sections[1].columns[1].blocks[2].props.link",
    );
    rejects(&format!("{side}/3/props/url"), json!("//x"), "sections[1].columns[1].blocks[3].props.url");
    rejects(
        &format!("{side}/5/props/email"),
        json!("nobody"),
        "sections[1].columns[1].blocks[5].props.email",
    );
    rejects(
        &format!("{side}/6/props/links/0/network"),
        json!("myspace"),
        "sections[1].columns[1].blocks[6].props.links[0].network",
    );
}

#[test]
fn feed_and_summary_describe_public_state() {
    let (layout, data) = (common::layout(), common::data());
    let feed = atom_feed(&layout, &data, "https://status.example.com/");
    assert_eq!(feed.matches("<entry>").count(), 4);
    assert!(feed.contains("<link href=\"https://status.example.com/#incident-inc_1\"/>"));
    assert!(feed.contains("href=\"https://status.example.com/feed.atom\""));

    let mut extra = data.clone();
    extra.monitors.insert("private".into(), monitor("private", MonitorStatus::Down));
    let summary = summary_json(&layout, &extra, Some("https://status.example.com"));
    assert_eq!(summary["status"]["indicator"], "degraded");
    assert_eq!(summary["monitors"].as_array().unwrap().len(), 2);
    assert_eq!(summary["monitors"][0]["name"], "Website");

    let badge = badge_svg("A & B", MonitorStatus::Up);
    assert!(badge.contains("A &amp; B: operational") && badge.starts_with("<svg xmlns"));
}

#[test]
fn password_page_posts_to_unlock() {
    let html = render_password_page("Acme", &Theme::default(), "/status/acme", None, "n");
    assert!(html.contains("action=\"/status/acme/unlock\"") && !html.contains("role=\"alert\""));
    let html = render_password_page_in("Acme", &Theme::default(), "", Some("Nope"), "n", "de");
    assert!(html.contains("action=\"/unlock\"") && html.contains("Diese Seite ist geschützt"));
    assert!(html.contains("role=\"alert\"") && html.contains("aria-invalid"));
}

/// 300 monitors with 90 days each. Debug builds get a generous allowance; the 50 ms budget is
/// checked in release, where it matters.
#[test]
fn large_pages_render_quickly() {
    let ids: Vec<String> = (0..300).map(|i| format!("m{i}")).collect();
    let named: Vec<_> = ids.iter().map(|id| (id.as_str(), MonitorStatus::Up)).collect();
    let (layout, data) = page(&named);
    render(&layout, &data, &options(false));
    let best = (0..5)
        .map(|_| {
            let start = Instant::now();
            let html = render(&layout, &data, &options(false));
            assert_eq!(html.matches("<li class=\"mon\">").count(), 300);
            start.elapsed()
        })
        .min()
        .unwrap();
    println!("300 monitors: {best:?}");
    assert!(best.as_millis() < if cfg!(debug_assertions) { 2000 } else { 50 }, "{best:?}");
}
