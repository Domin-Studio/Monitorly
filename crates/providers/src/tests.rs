use monitorly_security::NetPolicy;
use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};

use super::*;

macro_rules! fixture {
    ($name:literal) => {
        include_bytes!(concat!("../tests/fixtures/", $name)).as_slice()
    };
}

fn t(s: &str) -> Millis {
    monitorly_core::time::parse_rfc3339(s).unwrap()
}

/// Parses a fixture as the fetcher would at the time the fixtures were recorded.
fn read(provider: &str, format: &str, bytes: &[u8]) -> Vec<ProviderIncident> {
    read_at(provider, format, bytes, t("2026-12-23T02:00:00Z"))
}

fn read_at(provider: &str, format: &str, bytes: &[u8], now: Millis) -> Vec<ProviderIncident> {
    let items = parse(provider, format, &fetch::decode_for_test(bytes, ""), None).unwrap();
    let items: Vec<_> = items.iter().map(|p| p.at(now)).collect();
    for i in &items {
        assert!(i.id.len() == 36 && i.id.starts_with("pvi_"), "{}", i.id);
        assert!(matches!(i.kind.as_str(), "incident" | "maintenance"));
        assert!(matches!(i.state.as_str(), "scheduled" | "active" | "resolved"));
        assert!(matches!(i.impact.as_str(), "none" | "minor" | "major" | "critical"));
        assert!(!i.body.contains("<b>") && !i.body.contains("<p"), "{}", i.body);
        assert!(i.ends_at.is_none_or(|e| e >= i.starts_at));
    }
    items
}

fn find<'a>(items: &'a [ProviderIncident], title: &str) -> &'a ProviderIncident {
    items
        .iter()
        .find(|i| i.title.contains(title))
        .unwrap_or_else(|| panic!("{title} not in {:#?}", items.iter().map(|i| &i.title).collect::<Vec<_>>()))
}

fn has(list: &[String], v: &str) -> bool {
    list.iter().any(|x| x == v)
}

#[test]
fn ovhcloud_titles_carry_location_and_product() {
    let items = read("ovhcloud", "statuspage", fixture!("ovh-public-cloud.json"));
    let i = find(&items, "PostGIS Compatibility");
    assert_eq!((i.kind.as_str(), i.state.as_str(), i.impact.as_str()), ("incident", "active", "minor"));
    assert_eq!(i.starts_at, t("2026-03-30T12:36:18Z"));
    assert!(has(&i.regions, "GLOBAL") && has(&i.components, "Databases"), "{i:?}");
    assert!(i.body.starts_with("Please find an update of this incident below :\n\nUpdate : The incident"));
    assert_eq!(i.url.as_deref(), Some("https://stspg.io/hgbbpw5mr1nq"));

    let m = find(&items, "Managed Private Registry");
    assert_eq!((m.kind.as_str(), m.state.as_str(), m.impact.as_str()), ("maintenance", "scheduled", "none"));
    assert_eq!((m.starts_at, m.ends_at), (t("2027-01-05T08:00:00Z"), Some(t("2027-01-05T11:00:00Z"))));
    assert_eq!(m.regions, ["VA"]);
    assert!(has(&m.components, "Containers & Orchestration / Managed Private Registry / VA"), "{m:?}");
    assert_eq!(find(&items, "FreeBSD").regions[..3], ["EU", "CA", "US"]);

    let bare = read("ovhcloud", "statuspage", fixture!("ovh-bare-metal-servers.json"));
    assert!(has(&find(&bare, "R804R15").regions, "RBX8"));
    assert!(!read("ovhcloud", "statuspage", fixture!("ovh-network.json")).is_empty());
    assert!(
        read("ovhcloud", "statuspage", fixture!("ovh-web-cloud.json")).iter().all(|i| i.kind == "incident")
    );
}

#[test]
fn maintenance_follows_the_clock() {
    let state = |now: &str| {
        let items = read_at("ovhcloud", "statuspage", fixture!("ovh-public-cloud.json"), t(now));
        find(&items, "Managed Private Registry").state.clone()
    };
    assert_eq!(state("2027-01-05T07:59:00Z"), "scheduled");
    assert_eq!(state("2027-01-05T08:00:00Z"), "active");
    assert_eq!(state("2027-01-05T11:00:00Z"), "resolved");
}

#[test]
fn other_statuspage_feeds() {
    let cf = read("cloudflare", "statuspage", fixture!("cf.json"));
    let m = find(&cf, "SJC (San Jose)");
    assert_eq!((m.kind.as_str(), m.state.as_str()), ("maintenance", "scheduled"));
    assert!(has(&m.regions, "SJC"), "{m:?}");
    assert_eq!(find(&cf, "WARP").kind, "incident");

    let scw = read("scaleway", "statuspage", fixture!("scaleway.json"));
    let jobs = find(&scw, "[SERVERLESS-JOBS]");
    assert!(has(&jobs.regions, "FR-PAR") && has(&jobs.components, "SERVERLESS-JOBS"), "{jobs:?}");
    assert_eq!(jobs.starts_at, t("2026-12-18T10:34:11.101Z"));

    let linode = read("linode", "statuspage", fixture!("linode.json"));
    assert!(has(&find(&linode, "Block Storage").regions, "BR-GRU"));
    assert_eq!(linode.iter().filter(|i| i.kind == "maintenance").count(), 2);

    for quiet in [fixture!("do.json"), fixture!("github.json"), fixture!("vercel.json"), fixture!("fly.json")]
    {
        assert!(read("x", "statuspage", quiet).is_empty());
    }
}

#[test]
fn incident_io_maintenance_without_times_is_read_from_the_text() {
    let items = read("supabase", "statuspage", fixture!("supabase.json"));
    let m = find(&items, "Shared Pooler in eu-west-2");
    assert_eq!((m.kind.as_str(), m.state.as_str()), ("maintenance", "scheduled"));
    assert_eq!((m.starts_at, m.ends_at), (t("2027-01-06T13:00:00Z"), Some(t("2027-01-06T15:00:00Z"))));
    assert_eq!(m.regions, ["eu-west-2"]);
}

#[test]
fn hetzner_atom() {
    let items = read("hetzner", "atom", fixture!("hetzner.atom"));
    assert_eq!(items.len(), 6);
    let v = find(&items, "vSwitch coupling");
    assert_eq!((v.kind.as_str(), v.state.as_str()), ("incident", "active"));
    // The trailing update counter is not part of the identity.
    assert_eq!(v.external_id, "https://status.hetzner.com/24d2e841-c44b-4bc6-a51a-4df19ca67c42");
    assert_eq!(v.starts_at, t("2026-11-25T14:18:00Z"));
    assert_eq!(v.updated_at, t("2026-12-14T17:35:50Z"));
    assert_eq!(v.components, ["vSwitch"]);
    assert_eq!(
        v.url.as_deref(),
        Some("https://status.hetzner.com/incident/24d2e841-c44b-4bc6-a51a-4df19ca67c42")
    );

    let hours = find(&items, "Limited Support Hours");
    assert_eq!(
        (hours.kind.as_str(), hours.state.as_str(), hours.impact.as_str()),
        ("maintenance", "scheduled", "none")
    );
    assert_eq!(hours.ends_at, Some(t("2027-01-06T22:59:00Z")));
    assert_eq!(find(&items, "Object Storage FSN").regions, ["FSN"]);
    // Still listed, so still current, however old it is.
    assert_eq!(find(&items, "Phishing").state, "active");
}

#[test]
fn oracle_rss_reports_the_newest_status_first() {
    let items = read("oracle", "rss", fixture!("oracle.rss"));
    let i = find(&items, "GoldenGate");
    assert_eq!((i.kind.as_str(), i.state.as_str()), ("incident", "resolved"));
    assert_eq!(i.components, ["Oracle Cloud Infrastructure GoldenGate"]);
    assert_eq!((i.starts_at, i.ends_at), (t("2026-12-17T03:51:00Z"), Some(t("2026-12-17T23:30:00Z"))));
    assert!(i.external_id.starts_with("ocid1.oraclecloudincident"));
    assert!(has(&find(&items, "Virtual Cloud Network").regions, "US East (Ashburn)"));
}

#[test]
fn rss_without_states_quietens_down() {
    let items = read("aws", "rss", fixture!("aws.rss"));
    assert_eq!(items.len(), 3);
    assert!(items.iter().all(|i| i.state == "resolved" && i.ends_at.is_some()), "{items:?}");
    let early = read_at("aws", "rss", fixture!("aws.rss"), t("2026-09-16T00:00:00Z"));
    assert_eq!(early[0].state, "active");
    // PDT in the feed.
    assert_eq!(early[0].starts_at, t("2026-09-15T10:27:10Z"));
    assert!(read("azure", "rss", fixture!("azure.rss")).is_empty());
}

#[test]
fn aws_current_events_in_utf16() {
    let items = read("aws", "aws", fixture!("aws-currentevents.json"));
    assert_eq!(items.len(), 2);
    let i = find(&items, "UAE");
    assert_eq!((i.state.as_str(), i.impact.as_str()), ("active", "critical"));
    assert_eq!(i.starts_at, 1_772_369_485_000);
    assert_eq!(i.updated_at, 1_789_468_030_000);
    assert_eq!(i.regions, ["me-central-1", "UAE"]);
    assert!(has(&i.components, "Multiple services") && i.components.len() == 5, "{:?}", i.components);
    assert!(i.body.starts_with("We are providing an update"));
}

#[test]
fn google_cloud_incidents() {
    let items = read("gcp", "gcp", fixture!("gcp.json"));
    let i = find(&items, "europe-west2");
    assert_eq!((i.state.as_str(), i.impact.as_str()), ("resolved", "major"));
    assert_eq!((i.starts_at, i.ends_at), (t("2026-10-20T06:00:00Z"), Some(t("2026-10-20T12:08:00Z"))));
    assert!(has(&i.regions, "europe-west2") && has(&i.components, "AlloyDB for PostgreSQL"));
    assert_eq!(i.url.as_deref(), Some("https://status.cloud.google.com/incidents/Xs2XTHzAVC9YnafnPyzj"));
}

#[test]
fn vultr_feeds_describe_the_same_alerts() {
    let body = |b: &[u8]| parse("vultr", "vultr", std::str::from_utf8(b).unwrap(), None).unwrap();
    let both = merge(body(fixture!("vultra.json")).into_iter().chain(body(fixture!("vultr.json"))));
    let items: Vec<_> = both.iter().map(|p| p.at(t("2026-12-23T02:00:00Z"))).collect();
    let m = find(&items, "Atlanta Scheduled Maintenance");
    assert_eq!((m.kind.as_str(), m.state.as_str()), ("maintenance", "scheduled"));
    assert_eq!((m.starts_at, m.ends_at), (t("2027-01-19T05:00:00Z"), Some(t("2027-01-19T09:00:00Z"))));
    assert_eq!(m.regions, ["ATL", "Atlanta"]);
    assert_eq!(items.iter().filter(|i| i.external_id == m.external_id).count(), 1);
    let o = find(&items, "Singapore Network Outage");
    assert_eq!((o.kind.as_str(), o.state.as_str(), o.impact.as_str()), ("incident", "active", "major"));
    assert_eq!(find(&items, "Tokyo VPC").state, "resolved");
}

#[test]
fn one_bad_entry_does_not_cost_the_others() {
    let good =
        json!({ "id": "a", "name": "Good", "status": "identified", "created_at": "2026-01-01T00:00:00Z" });
    let doc = json!({ "page": {}, "incidents": [null, 4, {}, { "id": 1, "name": [] }, good, { "id": "b", "name": "No time" }] });
    let items = read("x", "statuspage", doc.to_string().as_bytes());
    assert_eq!(items.len(), 1);

    let doc = json!([{ "arn": 3 }, [], { "arn": "arn:aws:health:eu-west-1::event/x", "date": "1772369485", "status": 0 }]);
    let items = read("aws", "aws", doc.to_string().as_bytes());
    assert_eq!((items.len(), items[0].state.as_str()), (1, "resolved"));

    let rss = "<rss><channel><item><title>No date</title></item><item/><item><title>A &amp; B</title><guid>1</guid><pubDate>Tue, 15 Sep 2026 03:27:10 GMT</pubDate><description>&lt;script&gt;x&lt;/script&gt;ok</description><link>javascript:alert(1)</link></item></channel></rss>";
    let items = read("x", "rss", rss.as_bytes());
    assert_eq!((items.len(), items[0].title.as_str(), items[0].body.as_str()), (1, "A & B", "ok"));
    assert_eq!(items[0].url, None);
}

#[test]
fn unusable_documents_are_errors() {
    for (format, body) in [
        ("statuspage", "<html>"),
        ("statuspage", "{\"error\":\"x\"}"),
        ("statuspage", "[]"),
        ("aws", "{}"),
        ("gcp", "{}"),
        ("vultr", "{}"),
        ("rss", "<html><body>hi</body></html>"),
        ("atom", ""),
        ("webhook", "{}"),
        ("nonsense", "{}"),
        ("json", &"[".repeat(100_000)),
    ] {
        assert!(parse("x", format, body, None).is_err(), "{format} {}", &body[..body.len().min(20)]);
    }
}

#[test]
fn hostile_sizes_are_limited() {
    let incidents: Vec<Value> = (0..2_000)
        .map(|n| json!({ "id": n.to_string().repeat(300), "name": "x".repeat(5_000), "created_at": "2026-01-01T00:00:00Z",
            "incident_updates": [{ "body": "y".repeat(50_000) }], "components": vec![json!({ "name": "c" }); 1_000] }))
        .take(600)
        .collect();
    let items = parse("x", "statuspage", &json!({ "incidents": incidents }).to_string(), None).unwrap();
    assert_eq!(items.len(), MAX_ITEMS);
    let i = &items[0].incident;
    assert!(i.title.chars().count() <= 300 && i.body.chars().count() <= MAX_BODY && i.components.len() == 1);
    // Long identifiers stay distinct although the stored form is shortened.
    assert!(i.external_id.chars().count() <= 190);
}

#[test]
fn custom_json_with_a_mapping() {
    let mapping: JsonMapping = serde_json::from_value(json!({
        "items": "data.notices", "id": "ref", "title": "text.en", "state": "phase", "kind": "class",
        "start": "window.0", "end": "window.1", "components": "affects.label", "impact": "level",
        "state_values": { "Live": "active", "Over": "resolved" }, "kind_values": { "works": "maintenance" },
        "impact_values": { "3": "critical" },
    }))
    .unwrap();
    mapping.validate().unwrap();
    let doc = json!({ "data": { "notices": [
        { "ref": 7, "text": { "en": "Router swap" }, "phase": "live", "class": "Works", "window": [1_800_334_800, 1_800_338_400], "affects": [{ "label": "Edge" }, { "label": "Core" }] },
        { "ref": 8, "text": { "en": "Power loss" }, "phase": "over", "class": "fault", "window": ["2026-12-01 10:00", null], "level": 3 },
        { "ref": 9 },
    ] } });
    let items: Vec<_> = parse_webhook("prv_1", &doc, Some(&mapping)).unwrap();
    assert_eq!(items.len(), 2);
    let swap = find(&items, "Router");
    assert_eq!(
        (swap.kind.as_str(), swap.state.as_str(), swap.external_id.as_str()),
        ("maintenance", "active", "7")
    );
    assert_eq!(swap.ends_at, Some(1_800_338_400_000));
    assert_eq!(swap.components, ["Edge", "Core"]);
    let loss = find(&items, "Power");
    assert_eq!(
        (loss.kind.as_str(), loss.state.as_str(), loss.impact.as_str()),
        ("incident", "resolved", "critical")
    );

    let bad =
        JsonMapping { state_values: [("x".to_owned(), "broken".to_owned())].into(), ..Default::default() };
    assert!(bad.validate().is_err());
    let nowhere = JsonMapping { items: "a.b".into(), ..Default::default() };
    assert!(parse_webhook("x", &doc, Some(&nowhere)).is_err());
}

#[test]
fn webhooks() {
    // The shape Statuspage documents for subscriber webhooks.
    let hook = json!({
        "meta": { "unsubscribe": "https://x" }, "page": { "id": "p", "status_indicator": "major" },
        "incident": { "backfilled": false, "created_at": "2026-05-29T21:32:28Z", "impact": "critical", "name": "Virginia Is Down",
            "resolved_at": null, "scheduled_for": null, "scheduled_until": null, "status": "identified", "updated_at": "2026-05-29T21:35:21Z",
            "id": "lbkhbwn21v5q", "shortlink": "https://stspg.io/x",
            "incident_updates": [{ "body": "A fix is being implemented.", "created_at": "2026-05-29T21:35:21Z", "status": "identified" }] },
    });
    let empty = JsonMapping::default();
    assert_eq!(parse_webhook("prv_1", &hook, Some(&empty)).unwrap().len(), 1);
    let items = parse_webhook("prv_1", &hook, None).unwrap();
    assert_eq!((items[0].impact.as_str(), items[0].state.as_str()), ("critical", "active"));
    assert_eq!(items[0].body, "A fix is being implemented.");
    let mut later = hook.clone();
    later["incident"]["status"] = json!("resolved");
    assert_eq!(parse_webhook("prv_1", &later, None).unwrap()[0].id, items[0].id);

    let component = json!({ "page": { "id": "p" }, "component_update": {}, "component": {} });
    assert!(parse_webhook("prv_1", &component, None).unwrap().is_empty());
    let plain = json!({ "id": "1", "title": "Maintenance in rack 4", "status": "planned", "starts_at": "2099-01-01T00:00:00Z", "ends_at": "2099-01-01T02:00:00Z", "regions": "GRA, SBG" });
    let items = parse_webhook("prv_1", &plain, None).unwrap();
    assert_eq!((items[0].kind.as_str(), items[0].state.as_str()), ("maintenance", "scheduled"));
    assert_eq!(items[0].regions, ["GRA", "SBG"]);
    for bad in [json!("text"), json!(null), json!({ "hello": 1 }), json!({ "page": {}, "incident": {} })] {
        assert!(parse_webhook("prv_1", &bad, None).is_err(), "{bad}");
    }
}

fn incident(state: &str, starts: Millis, ends: Option<Millis>) -> ProviderIncident {
    let mut d = Draft::new("1", "Title", starts);
    d.ends_at = ends;
    let mut i = d.finish("x").unwrap().incident;
    i.state = state.into();
    i
}

#[test]
fn overlap_and_state_helpers() {
    let window = incident("scheduled", 100, Some(200));
    for (from, to, want) in
        [(0, 99, false), (0, 100, true), (150, 160, true), (200, 300, true), (201, 300, false)]
    {
        assert_eq!(overlaps(&window, from, to), want, "{from}..{to}");
    }
    assert!(overlaps(&incident("active", 100, None), 10_000, 20_000));
    assert!(
        overlaps(&incident("active", 100, Some(200)), 10_000, 20_000),
        "overrunning work is still under way"
    );
    assert!(!overlaps(&incident("resolved", 100, None), 101, 20_000));

    assert_eq!(next_state(&window, 99), "scheduled");
    assert_eq!(next_state(&window, 100), "active");
    assert_eq!(next_state(&window, 200), "resolved");
    assert_eq!(next_state(&incident("scheduled", 100, None), 500), "scheduled");
    let mut running = ProviderIncident { kind: "maintenance".into(), ..incident("active", 100, Some(200)) };
    assert_eq!(next_state(&running, 201), "active");
    assert_eq!(next_state(&running, 201 + DAY), "resolved");
    running.kind = "incident".into();
    assert_eq!(next_state(&running, 201 + DAY), "active");
}

#[test]
fn linked_components() {
    let mut i = incident("active", 0, None);
    let m = |terms: &[&str], i: &ProviderIncident| {
        matches(&terms.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>(), i)
    };
    assert!(m(&["title"], &i) && !m(&["gra"], &i));
    i.components = vec!["Dedicated Servers".into(), "Databases / PostgreSQL".into()];
    i.regions = vec!["GRA11".into(), "eu-west-1".into()];
    for hit in [
        &[][..],
        &["", " "],
        &["gra"],
        &["GRA11"],
        &["database"],
        &["nothing", "EU-WEST-1"],
        &["dedicated servers"],
    ] {
        assert!(m(hit, &i), "{hit:?}");
    }
    for miss in ["DE", "RA11", "SBG", "title", "west-2"] {
        assert!(!m(&[miss], &i), "{miss}");
    }
}

#[test]
fn announcements_that_disappear_are_resolved() {
    let (a, mut b) = (incident("active", 100, None), incident("active", 100, None));
    b.id = "pvi_b".into();
    let done = ProviderIncident { id: "pvi_c".into(), ..incident("resolved", 1, Some(2)) };
    let gone = resolve_missing(&[a.clone(), b, done], &[a], 500);
    assert_eq!(gone.len(), 1);
    assert_eq!(
        (gone[0].id.as_str(), gone[0].state.as_str(), gone[0].ends_at),
        ("pvi_b", "resolved", Some(500))
    );
}

#[test]
fn catalogue_is_consistent() {
    let mut ids = std::collections::HashSet::new();
    for e in catalogue() {
        assert!(ids.insert(e.id), "{}", e.id);
        assert!(FETCHED_FORMATS.contains(&e.format), "{}", e.id);
        assert!(!e.urls.is_empty() && e.urls.iter().all(|u| u.starts_with("https://")), "{}", e.id);
        assert!(
            e.domains
                .iter()
                .all(|d| d.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || ".-".contains(c)))
        );
        assert!(e.networks.iter().all(|n| *n == n.to_uppercase()));
    }
    assert!(entry("hetzner").is_some() && entry("nobody").is_none());
}

/// Serves the given responses in order and hands back the requests.
async fn serve(responses: Vec<Vec<u8>>) -> (String, tokio::task::JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/feed?token=s3cret", listener.local_addr().unwrap());
    let task = tokio::spawn(async move {
        let mut requests = vec![];
        for r in responses {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buffer = vec![0; 8192];
            let n = socket.read(&mut buffer).await.unwrap();
            requests.push(String::from_utf8_lossy(&buffer[..n]).to_lowercase());
            let _ = socket.write_all(&r).await;
            let _ = socket.shutdown().await;
        }
        requests
    });
    (url, task)
}

fn response(status: &str, headers: &str, body: &[u8]) -> Vec<u8> {
    let head =
        format!("HTTP/1.1 {status}\r\nconnection: close\r\ncontent-length: {}\r\n{headers}\r\n", body.len());
    [head.as_bytes(), body].concat()
}

#[tokio::test]
async fn conditional_requests() {
    let feed = fixture!("ovh-web-cloud.json");
    let etag = "etag: \"abc\"\r\nlast-modified: Tue, 22 Dec 2026 07:39:32 GMT\r\n";
    let (url, server) = serve(vec![
        response("200 OK", etag, feed),
        response("304 Not Modified", "", b""),
        response("200 OK", "", feed),
        response("304 Not Modified", "", b""),
    ])
    .await;
    let f = Fetcher::new(NetPolicy::permissive());
    let get = || f.fetch("ovhcloud", "statuspage", std::slice::from_ref(&url), None);
    assert_eq!(get().await.unwrap().len(), 3);
    assert!(get().await.unwrap_err().is_not_modified());
    // The same content sent again counts as unchanged too.
    assert!(get().await.unwrap_err().is_not_modified());
    f.forget();
    assert_eq!(get().await.unwrap().len(), 3);
    let requests = server.await.unwrap();
    assert!(!requests[0].contains("if-none-match"));
    assert!(
        requests[1].contains("if-none-match: \"abc\"") && requests[1].contains("if-modified-since: tue, 22")
    );
}

#[tokio::test]
async fn failures_are_explained_without_the_address() {
    let (url, _s) = serve(vec![
        response("503 Service Unavailable", "retry-after: 120\r\n", b""),
        response("200 OK", "", b"<html></html>"),
    ])
    .await;
    let f = Fetcher::new(NetPolicy::permissive());
    let get = |u: &str| {
        let urls = [u.to_owned()];
        let f = &f;
        async move { f.fetch("x", "statuspage", &urls, None).await.unwrap_err() }
    };
    let e = get(&url).await;
    assert!(matches!(&e, FetchError::Failed { retry_after: Some(d), .. } if d.as_secs() == 120), "{e:?}");
    for e in [e, get(&url).await, get(&url).await, get("ftp://x/s3cret").await, get("no url").await] {
        assert!(!e.to_string().contains("s3cret") && !e.is_not_modified(), "{e}");
    }
    assert!(f.fetch("x", "statuspage", &[], None).await.is_err());
    let strict = Fetcher::new(NetPolicy::public_only());
    let e = strict.fetch("x", "rss", &[url], None).await.unwrap_err().to_string();
    assert!(e.contains("restricted address"), "{e}");
}

#[tokio::test]
async fn one_failing_feed_of_several_is_reported_as_partial() {
    let (good, _a) = serve(vec![response("200 OK", "", fixture!("ovh-web-cloud.json"))]).await;
    let (bad, _b) = serve(vec![response("500 Oops", "", b"")]).await;
    let f = Fetcher::new(NetPolicy::permissive());
    match f.fetch("ovhcloud", "statuspage", &[good, bad], None).await {
        Err(FetchError::Partial { items, message }) => {
            assert_eq!(items.len(), 3);
            assert!(message.contains("HTTP 500"), "{message}");
        }
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn oversized_feeds_are_refused() {
    let body = vec![b' '; 9 * 1024 * 1024];
    let (url, _s) = serve(vec![response("200 OK", "", &body)]).await;
    let e = Fetcher::new(NetPolicy::permissive()).fetch("x", "json", &[url], None).await.unwrap_err();
    assert!(e.to_string().contains("larger than 8 MiB"), "{e}");
}

/// Fetches every feed from its provider: `cargo test -p monitorly-providers -- --ignored --nocapture`.
#[tokio::test]
#[ignore = "needs the internet"]
async fn every_catalogue_feed_is_readable() {
    let f = Fetcher::new(NetPolicy::public_only());
    let mut failed = vec![];
    for e in catalogue() {
        let urls: Vec<String> = e.urls.iter().map(|u| (*u).to_owned()).collect();
        match f.fetch(e.id, e.format, &urls, None).await {
            Ok(items) => {
                let count = |k: &str, s: &str| items.iter().filter(|i| i.kind == k && i.state == s).count();
                println!(
                    "{:<13} {:>3} items; incidents: {} active, {} scheduled, {} resolved; maintenance: {} active, {} scheduled, {} resolved",
                    e.id,
                    items.len(),
                    count("incident", "active"),
                    count("incident", "scheduled"),
                    count("incident", "resolved"),
                    count("maintenance", "active"),
                    count("maintenance", "scheduled"),
                    count("maintenance", "resolved"),
                );
                for i in items.iter().take(3) {
                    println!(
                        "    [{} {} {}] {} {:?}",
                        i.kind,
                        i.state,
                        i.impact,
                        text::truncate(&i.title, 80),
                        i.regions.iter().take(4).collect::<Vec<_>>()
                    );
                }
            }
            Err(err) => failed.push(format!("{}: {err}", e.id)),
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
}

#[tokio::test]
#[ignore = "needs the internet"]
async fn well_known_hosts_are_detected() {
    let p = NetPolicy::public_only();
    for (host, id) in [
        ("95.216.1.1", "hetzner"),
        ("51.75.10.10", "ovhcloud"),
        ("157.230.1.1", "digitalocean"),
        ("45.33.32.156", "linode"),
        ("52.95.110.1", "aws"),
        ("104.16.1.1", "cloudflare"),
        ("129.146.1.1", "oracle"),
        ("pages.github.com", "github"),
    ] {
        let found = detect_provider(host, &p).await;
        println!("{host}: {found:?}");
        assert_eq!(found.map(|f| f.0).as_deref(), Some(id), "{host}");
    }
}
