//! Fixtures: a layout using every block with every string filled, and matching data.
#![allow(dead_code)]

use monitorly_status_pages::{RenderOptions, data::PageData, normalise, schema::Layout};
use serde_json::{Value, json};

pub const NOW: i64 = 1_798_034_700_000;
const HOUR: i64 = 3_600_000;

pub fn options(editor: bool) -> RenderOptions<'static> {
    RenderOptions {
        base_path: "/status/acme",
        editor,
        nonce: "n0nce",
        notice: None,
        subscriptions_enabled: true,
        canonical_url: Some("https://status.example.com/"),
        indexable: true,
    }
}

pub fn full_layout() -> Value {
    let block = |id: &str, kind: &str, props: Value| {
        json!({"id": id, "type": kind, "props": props, "style": {
            "background": {"kind": "none"}, "color": "", "align": "center", "padding_y": 4, "padding_x": 4,
            "margin_bottom": 10, "width": "content", "frame": "surface", "hide_on": ["mobile"]}})
    };
    let links = json!([{"label": "Docs", "url": "https://example.com/docs"}]);
    let monitors = json!([
        {"id": "mon_a", "label": "Website", "description": "Main site"},
        {"id": "mon_b", "label": "API", "description": "REST"},
    ]);
    json!({
        "version": 1,
        "theme": {
            "mode": "auto", "font_body": "system", "font_heading": "serif", "font_size": 16, "radius": 8, "width": 900,
            "surface_style": "raised",
            "background": {"kind": "image", "url": "/assets/ast_bg", "fit": "cover", "overlay": "#ffffffcc"},
            "colors": palette("#f7f8f8", "#14191c"), "colors_dark": palette("#0f1416", "#e8eded"),
        },
        "settings": {
            "title": "Acme status", "description": "How we are doing", "favicon": "/assets/ast_icon",
            "social_image": "/assets/ast_social", "custom_css": ".title{color:red}", "language": "en",
            "timezone": "Europe/London", "hide_powered_by": false,
        },
        "sections": [
            {"id": "s1", "name": "Top", "style": {"width": "full", "background": {"kind": "gradient", "from": "#102030", "to": "#203040", "angle": 90}},
             "columns": [{"id": "c1", "span": 12, "blocks": [
                block("header", "header", json!({"logo": "/assets/ast_logo", "logo_dark": "/assets/ast_dark", "logo_height": 30, "title": "Acme", "links": links, "show_subscribe": true})),
                block("overall", "overall_status", json!({"variant": "banner", "text_up": "Fine", "text_degraded": "Slow", "text_down": "Broken", "text_maintenance": "Working on it"})),
             ]}]},
            {"id": "s2", "name": "Body", "style": {"color": "#102030", "background": {"kind": "solid", "color": "#eeeeee"}},
             "columns": [{"id": "c2", "span": 8, "blocks": [
                block("list", "monitor_list", json!({"title": "Services", "monitors": monitors, "show_latency": true, "density": "compact"})),
                block("groups", "service_groups", json!({"groups": [{"name": "Core", "monitors": monitors}]})),
                block("stats", "uptime_stats", json!({"title": "Uptime", "monitors": ["mon_a", "mon_b"], "periods": [1, 90]})),
                block("chart", "response_chart", json!({"title": "Speed", "monitors": ["mon_a", "mon_b"], "hours": 24, "height": 200})),
                block("active", "active_incidents", json!({"title": "Now", "show_empty": true})),
                block("history", "incident_history", json!({"title": "Before", "days": 7, "show_empty_days": true})),
                block("maint", "maintenance", json!({"title": "Planned", "show_empty": true, "show_completed": true})),
                block("prov", "provider_announcements", json!({"title": "Upstream", "providers": ["hetzner"], "limit": 5})),
             ]}, {"id": "c3", "span": 4, "blocks": [
                block("text", "text", json!({"markdown": "Some **bold** [link](https://example.com)"})),
                block("heading", "heading", json!({"text": "Heading", "level": 3})),
                block("image", "image", json!({"url": "/assets/ast_img", "alt": "Office", "link": "https://example.com", "width": 50})),
                block("button", "button", json!({"label": "Go", "url": "https://example.com", "variant": "outline"})),
                block("sep", "separator", json!({"variant": "dashed", "spacing": 20})),
                block("contact", "contact", json!({"title": "Contact", "email": "help@example.com", "phone": "+44 20 1234", "url": "https://example.com/help", "note": "Weekdays"})),
                block("social", "social_links", json!({"links": [{"network": "github", "url": "https://github.com/x"}]})),
                block("sub", "subscribe_form", json!({"title": "Updates", "description": "By email", "button": "Join"})),
                block("plugin", "plugin", json!({"plugin_id": "p", "component": "c", "config": {"a": "b"}})),
             ]}]},
            {"id": "s3", "name": "End", "columns": [{"id": "c4", "span": 12, "blocks": [
                block("footer", "footer", json!({"text": "Acme Ltd", "links": links})),
             ]}]},
        ]
    })
}

fn palette(background: &str, text: &str) -> Value {
    json!({"background": background, "surface": background, "text": text, "muted": "#5b666c", "border": "#dfe4e6",
        "accent": "#2f4de0", "up": "#1a8754", "degraded": "#b7791f", "down": "#c8372d", "maintenance": "#5f7085"})
}

pub fn full_data() -> Value {
    let monitor = |id: &str, name: &str, status: &str| {
        let days: Vec<Value> = (1..=23)
            .map(|d| json!({"date": format!("2026-12-{d:02}"), "uptime_pct": if d == 5 { 95.0 } else { 100.0 }, "downtime_ms": if d == 5 { 4_320_000 } else { 0 }}))
            .collect();
        let latency: Vec<Value> =
            (0..24).map(|h| json!({"at": NOW - (24 - h) * HOUR, "avg_ms": 100 + h})).collect();
        json!({"id": id, "name": name, "status": status, "latency_ms": 120.0, "days": days,
            "uptime": {"1": 100.0, "90": 99.9}, "latency": latency})
    };
    let incident = |id: &str, status: &str, resolved: Option<i64>| {
        json!({"id": id, "title": "Outage", "status": status, "severity": "major", "started_at": NOW - 5 * HOUR,
            "resolved_at": resolved, "monitors": ["mon_a", "Legacy system"],
            "updates": [{"status": status, "message": "All *good*", "at": NOW - HOUR}, {"status": "investigating", "message": "Looking", "at": NOW - 4 * HOUR}]})
    };
    json!({
        "generated_at": NOW,
        "monitors": {"mon_a": monitor("mon_a", "web-1", "up"), "mon_b": monitor("mon_b", "api-1", "degraded")},
        "incidents": [incident("inc_1", "monitoring", None), incident("inc_2", "resolved", Some(NOW - HOUR))],
        "maintenance": [
            {"id": "mnt_1", "title": "Upgrade", "description": "Short break", "status": "scheduled", "starts_at": NOW + HOUR, "ends_at": NOW + 2 * HOUR, "monitors": ["mon_a"]},
            {"id": "mnt_2", "title": "Old", "description": "Done", "status": "completed", "starts_at": NOW - 9 * HOUR, "ends_at": NOW - 8 * HOUR, "monitors": []}],
        "announcements": [{"provider_id": "hetzner", "provider": "Hetzner", "kind": "incident", "title": "Network", "state": "active", "url": "https://status.example.com", "starts_at": NOW - HOUR, "ends_at": null}],
        "plugin_blocks": {"plugin": {"nodes": [
            {"type": "stat", "label": "L", "value": "1", "unit": "s", "tone": "up", "detail": "D"},
            {"type": "text", "text": "T", "tone": "down", "url": "https://example.com"},
            {"type": "table", "columns": ["C"], "rows": [[{"text": "x", "url": "https://example.com"}]]},
            {"type": "list", "items": [{"text": "I", "detail": "D", "url": "https://example.com"}]},
            {"type": "progress", "label": "P", "value": 40, "detail": "D"},
            {"type": "sparkline", "label": "S", "points": [1, 2], "unit": "ms"},
            {"type": "group", "title": "G", "children": [{"type": "badge", "text": "B"}]}]}},
    })
}

pub fn layout() -> Layout {
    normalise(full_layout()).unwrap()
}

pub fn data() -> PageData {
    serde_json::from_value(full_data()).unwrap()
}
