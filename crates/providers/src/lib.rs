//! Status feeds of hosting providers, normalised to [`ProviderIncident`].
//!
//! Provider announcements are context for a monitor's own results. Nothing here decides whether a
//! monitor is up.

mod catalogue;
mod clouds;
mod detect;
mod fetch;
mod mapping;
mod statuspage;
mod syndication;
mod text;
mod xml;

pub use catalogue::{CatalogueEntry, catalogue, entry};
pub use detect::detect_provider;
pub use fetch::{FetchError, Fetcher};
pub use mapping::{JsonMapping, parse_webhook};

use monitorly_core::{Millis, model::ProviderIncident};
use sha2::{Digest, Sha256};

/// Most announcements kept from one feed, newest first.
const MAX_ITEMS: usize = 500;
const MAX_BODY: usize = 8_000;
const MAX_NAMES: usize = 300;
const DAY: Millis = 86_400_000;

/// Formats that [`Fetcher::fetch`] understands. `webhook` feeds are pushed, see [`parse_webhook`].
pub const FETCHED_FORMATS: &[&str] = &["statuspage", "rss", "atom", "aws", "gcp", "vultr", "json"];

/// How the state of an announcement changes when no new data arrives.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Clock {
    /// Only the provider changes it.
    Fixed,
    /// It follows the announced start and end.
    Window,
    /// The feed never says when a problem is over, so it counts as over after a quiet week.
    Quiet,
}

#[derive(Debug, Clone)]
struct Parsed {
    incident: ProviderIncident,
    clock: Clock,
}

impl Parsed {
    fn at(&self, now: Millis) -> ProviderIncident {
        let mut i = self.incident.clone();
        match self.clock {
            Clock::Fixed => {}
            Clock::Window => i.state = window_state(i.starts_at, i.ends_at, now).into(),
            Clock::Quiet if now - i.updated_at > 7 * DAY => {
                i.state = "resolved".into();
                i.ends_at = i.ends_at.or(Some(i.updated_at));
            }
            Clock::Quiet => {}
        }
        i
    }
}

fn window_state(starts: Millis, ends: Option<Millis>, now: Millis) -> &'static str {
    if ends.is_some_and(|e| e <= now) {
        "resolved"
    } else if starts > now {
        "scheduled"
    } else {
        "active"
    }
}

/// What a parser found, before clean-up.
struct Draft {
    external_id: String,
    maintenance: bool,
    title: String,
    body: String,
    state: &'static str,
    impact: &'static str,
    components: Vec<String>,
    regions: Vec<String>,
    url: Option<String>,
    starts_at: Millis,
    ends_at: Option<Millis>,
    updated_at: Millis,
    clock: Clock,
}

impl Draft {
    fn new(external_id: &str, title: &str, at: Millis) -> Self {
        Self {
            external_id: external_id.to_owned(),
            maintenance: false,
            title: title.to_owned(),
            body: String::new(),
            state: "active",
            impact: "minor",
            components: vec![],
            regions: vec![],
            url: None,
            starts_at: at,
            ends_at: None,
            updated_at: at,
            clock: Clock::Fixed,
        }
    }

    /// `None` when there is no title or identifier to work with.
    fn finish(self, provider_id: &str) -> Option<Parsed> {
        let title = text::truncate(&text::html_to_text(&self.title).replace('\n', " "), 300);
        if title.is_empty() || self.external_id.trim().is_empty() {
            return None;
        }
        let external_id = text::truncate(self.external_id.trim(), 190);
        let clean = |names: Vec<String>| {
            let mut out = vec![];
            text::extend_unique(&mut out, names.into_iter().take(MAX_NAMES));
            out
        };
        let incident = ProviderIncident {
            id: incident_id(provider_id, self.external_id.trim()),
            provider_id: provider_id.to_owned(),
            external_id,
            kind: if self.maintenance { "maintenance" } else { "incident" }.into(),
            title,
            body: text::truncate(&text::html_to_text(&self.body), MAX_BODY),
            state: self.state.into(),
            impact: if self.maintenance { "none" } else { self.impact }.into(),
            components: clean(self.components),
            regions: clean(self.regions),
            url: self.url.as_deref().and_then(text::web_url),
            starts_at: self.starts_at,
            ends_at: self.ends_at.filter(|e| *e >= self.starts_at),
            updated_at: self.updated_at,
        };
        Some(Parsed { incident, clock: self.clock })
    }
}

/// The same announcement always gets the same identifier, so re-reading a feed updates it.
fn incident_id(provider_id: &str, external_id: &str) -> String {
    let digest = Sha256::digest(format!("{provider_id}\0{external_id}").as_bytes());
    format!("pvi_{}", hex::encode(&digest[..16]))
}

fn parse(
    provider_id: &str,
    format: &str,
    body: &str,
    mapping: Option<&JsonMapping>,
) -> Result<Vec<Parsed>, String> {
    let json = || serde_json::from_str(body).map_err(|e| format!("the feed is not valid JSON: {e}"));
    let drafts = match format {
        "statuspage" => statuspage::parse(provider_id, &json()?)?,
        "rss" | "atom" => syndication::parse(provider_id, body)?,
        "aws" => clouds::aws(&json()?)?,
        "gcp" => clouds::gcp(&json()?)?,
        "vultr" => clouds::vultr(&json()?)?,
        "json" => mapping::parse(&json()?, mapping)?,
        other => return Err(format!("feeds of format {other} cannot be fetched")),
    };
    Ok(merge(drafts.into_iter().filter_map(|d| d.finish(provider_id))))
}

/// Combines duplicates (several feeds of one provider may carry the same announcement), newest first.
fn merge(items: impl IntoIterator<Item = Parsed>) -> Vec<Parsed> {
    let mut out: Vec<Parsed> = vec![];
    let mut seen = std::collections::HashMap::new();
    for mut item in items {
        match seen.entry(item.incident.id.clone()) {
            std::collections::hash_map::Entry::Vacant(e) => {
                e.insert(out.len());
                out.push(item);
            }
            std::collections::hash_map::Entry::Occupied(e) => {
                let kept = &mut out[*e.get()];
                if item.incident.updated_at > kept.incident.updated_at {
                    std::mem::swap(kept, &mut item);
                }
                text::extend_unique(&mut kept.incident.components, item.incident.components);
                text::extend_unique(&mut kept.incident.regions, item.incident.regions);
            }
        }
    }
    out.sort_by_key(|p| std::cmp::Reverse(p.incident.updated_at));
    out.truncate(MAX_ITEMS);
    out
}

/// The state of a stored announcement at `now`, for announcements that are not re-read often.
///
/// Scheduled work starts and ends on time. Work the provider reported as in progress may overrun, so
/// it counts as over only a day after its announced end.
pub fn next_state(incident: &ProviderIncident, now: Millis) -> &'static str {
    match incident.state.as_str() {
        "resolved" => "resolved",
        // Without an end, a start in the past only says when the work was announced.
        "scheduled" if incident.ends_at.is_none() && incident.starts_at <= incident.updated_at => "scheduled",
        "scheduled" => window_state(incident.starts_at, incident.ends_at, now),
        _ if incident.kind == "maintenance" && incident.ends_at.is_some_and(|e| e + DAY <= now) => "resolved",
        _ => "active",
    }
}

/// Whether the announcement covers any part of `from..=to`. An open-ended one lasts until it is
/// resolved, at the latest until its last update.
pub fn overlaps(incident: &ProviderIncident, from: Millis, to: Millis) -> bool {
    let end = match (incident.ends_at, incident.state.as_str()) {
        // Unresolved problems have not ended, whatever was announced.
        (_, "active") => Millis::MAX,
        (Some(e), _) => e,
        (None, "resolved") => incident.updated_at.max(incident.starts_at),
        (None, _) => Millis::MAX,
    };
    incident.starts_at <= to && end >= from
}

/// Whether an announcement concerns the components a monitor is linked to. Terms match whole words
/// in component and region names, so `GRA` finds `GRA11` but `DE` does not find `Dedicated`.
/// An announcement that names neither is compared by its title.
pub fn matches(link_components: &[String], incident: &ProviderIncident) -> bool {
    let mut terms =
        link_components.iter().map(|t| t.trim().to_lowercase()).filter(|t| !t.is_empty()).peekable();
    if terms.peek().is_none() {
        return true;
    }
    let mut names: Vec<String> =
        incident.components.iter().chain(&incident.regions).map(|s| s.to_lowercase()).collect();
    if names.is_empty() {
        names.push(incident.title.to_lowercase());
    }
    terms.any(|t| names.iter().any(|n| contains_term(n, &t)))
}

fn contains_term(name: &str, term: &str) -> bool {
    name.match_indices(term).any(|(i, _)| {
        let before = name[..i].chars().next_back();
        let after = name[i + term.len()..].chars().next();
        // Longer terms may be the start of a word ("Database" and "Databases").
        !before.is_some_and(char::is_alphanumeric)
            && (term.chars().count() > 3 || !after.is_some_and(char::is_alphabetic))
    })
}

/// Announcements in `known` that a complete feed no longer lists, marked as resolved.
///
/// Only meaningful for [`CatalogueEntry::lists_current_only`] feeds (or [`lists_current_only`]
/// formats) after a fetch that succeeded in full: such feeds simply drop what is over.
pub fn resolve_missing(
    known: &[ProviderIncident],
    fetched: &[ProviderIncident],
    now: Millis,
) -> Vec<ProviderIncident> {
    let listed: std::collections::HashSet<&str> = fetched.iter().map(|i| i.id.as_str()).collect();
    known
        .iter()
        .filter(|i| i.state != "resolved" && !listed.contains(i.id.as_str()))
        .map(|i| ProviderIncident {
            state: "resolved".into(),
            ends_at: Some(i.ends_at.filter(|e| *e <= now).unwrap_or(now).max(i.starts_at)),
            updated_at: now,
            ..i.clone()
        })
        .collect()
}

/// Whether feeds of this format drop announcements once they are over.
pub fn lists_current_only(format: &str) -> bool {
    matches!(format, "statuspage" | "aws" | "vultr")
}

#[cfg(test)]
mod tests;
