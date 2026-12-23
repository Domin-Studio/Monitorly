//! RSS and Atom. Neither has fields for state, times or locations, so these are read from the
//! conventions providers follow in titles, categories and bodies.

use monitorly_core::Millis;

use crate::{
    Clock, Draft,
    text::{
        html_to_text, is_region, mentions_maintenance, parse_time, re, regions_in, state_from_word,
        state_in_title, truncate, window_in,
    },
    xml::{self, Node},
};

re! {
    // Hetzner: <strong>In_progress</strong> <small>2026-12-14T17:35:50+00:00</small>
    DATED_STATUS = r"(?s)<strong>\s*([A-Za-z_ ]{3,30}?)\s*</strong>\s*<small>\s*([^<]{10,40}?)\s*</small>";
    // Statuspage and Oracle, newest first: <strong>Resolved</strong> - ...
    LEADING_STATUS = r"(?s)<strong>\s*([A-Za-z_ ]{3,30}?)\s*:?\s*</strong>";
    // Hetzner numbers the updates of an entry: <uuid>/0, <uuid>/1, ...
    NUMBERED_ID = r"^(.*[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12})/\d+$";
    EXPLICIT_START = r"(?m)^Start: \d{4}-";
    HETZNER_SITE = r"\b(?:FSN|NBG|HEL|ASH|HIL|SIN)\d?(?:-DC\d+)?\b";
}

pub(crate) fn parse(provider_id: &str, body: &str) -> Result<Vec<Draft>, String> {
    let doc = xml::parse(body)?;
    let root = doc
        .elements()
        .find(|n| matches!(n.name.as_str(), "rss" | "feed" | "RDF"))
        .ok_or("the response is not an RSS or Atom feed")?;
    let channel = root.all("channel").next();
    // RSS 1.0 keeps its items next to the channel, RSS 2.0 inside it, Atom has entries.
    let items =
        channel.into_iter().flat_map(|c| c.all("item")).chain(root.all("item")).chain(root.all("entry"));
    Ok(items.filter_map(|n| entry(provider_id, n)).collect())
}

fn entry(provider_id: &str, n: &Node) -> Option<Draft> {
    let title = html_to_text(&n.child_text("title")?);
    let link = n.all("link").find(|l| l.attr("rel").is_none_or(|r| r == "alternate"));
    let link =
        link.and_then(|l| l.attr("href").map(str::to_owned).or_else(|| Some(l.text().trim().to_owned())));
    let time = |names: &[&str]| names.iter().find_map(|k| n.child_text(k).and_then(|t| parse_time(&t)));
    let published = time(&["pubDate", "published", "date", "updated"])?;
    let updated = time(&["updated", "pubDate", "date", "published"]).unwrap_or(published);

    let id = n
        .child_text("guid")
        .or_else(|| n.child_text("id"))
        .or_else(|| link.clone().filter(|l| !l.is_empty()));
    let id = id.unwrap_or_else(|| format!("{published} {title}"));
    let id = NUMBERED_ID.captures(&id).map_or(id.clone(), |c| c[1].to_owned());

    let html = ["encoded", "content", "description", "summary"]
        .iter()
        .find_map(|k| n.all(k).next().map(Node::html).filter(|h| !h.trim().is_empty()))
        .unwrap_or_default();
    let plain = html_to_text(&html);
    let categories: Vec<String> = n
        .all("category")
        .filter_map(|c| c.attr("term").map(str::to_owned).or_else(|| Some(c.text())))
        .map(|c| c.trim().to_owned())
        .filter(|c| !c.is_empty())
        .collect();

    let mut d = Draft::new(&id, &title, published);
    d.updated_at = updated.max(latest_status(&html).map_or(updated, |(at, _)| at));
    let (start, end) = window_in(&plain, published);
    let explicit = EXPLICIT_START.is_match(&plain);
    d.starts_at = start.unwrap_or(published);
    d.ends_at = end;
    // A period announced before it begins is planned, whatever it is called.
    d.maintenance = mentions_maintenance(&title)
        || categories.iter().any(|c| mentions_maintenance(c))
        || mentions_maintenance(&truncate(&plain, 60))
        || (explicit && end.is_some() && d.starts_at > updated);
    if categories
        .iter()
        .any(|c| matches!(c.to_ascii_lowercase().as_str(), "general" | "support" | "announcement"))
    {
        d.impact = "none";
    }

    let word = state_in_title(&title)
        .or_else(|| latest_status(&html).map(|(_, s)| s))
        .or_else(|| LEADING_STATUS.captures(&html).and_then(|c| state_from_word(&c[1])));
    match word {
        Some("resolved") => {
            d.state = "resolved";
            d.ends_at = end.or(Some(d.updated_at));
        }
        // An "in progress" report outranks the announced times.
        Some("active") if d.maintenance && start.is_some() => {
            d.clock = if end.is_some() && d.starts_at > updated { Clock::Window } else { Clock::Fixed };
        }
        Some("active") => {}
        _ if start.is_some() && (d.maintenance || explicit) => d.clock = Clock::Window,
        Some("scheduled") => d.state = "scheduled",
        _ => d.clock = Clock::Quiet,
    }

    if provider_id == "hetzner" {
        let sites = |s: &str| HETZNER_SITE.find_iter(s).map(|m| m.as_str().to_owned()).collect::<Vec<_>>();
        d.regions = sites(&title);
        if d.regions.is_empty() {
            d.regions = sites(&plain);
        }
    }
    d.regions.extend(regions_in(&title));
    if provider_id == "oracle" {
        // "Service | Region | Reference"
        let parts: Vec<&str> = title.split(" | ").collect();
        if let [service, region, _reference] = parts[..] {
            d.components.push(service.to_owned());
            d.regions.push(region.to_owned());
        }
    }
    let (regions, components): (Vec<_>, Vec<_>) = categories.into_iter().partition(|c| is_region(c));
    d.regions.extend(regions);
    d.components.extend(components);
    d.body = html;
    d.url = link;
    Some(d)
}

/// The most recent update that carries its own time and a known status.
fn latest_status(html: &str) -> Option<(Millis, &'static str)> {
    DATED_STATUS
        .captures_iter(html)
        .filter_map(|c| Some((parse_time(&c[2])?, state_from_word(&c[1])?)))
        .max_by_key(|(at, _)| *at)
}
