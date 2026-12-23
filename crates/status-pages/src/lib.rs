//! Status pages: layout schema, validation and server-side rendering.
//!
//! The visual editor and the published page use the same [`render`] function, so what an author
//! sees is what visitors get.

pub mod css;
pub mod data;
pub mod schema;
pub mod templates;

mod color;
mod feeds;
mod fmt;
mod html;
mod i18n;
mod markdown;
mod render;
mod validate;

pub use css::{SanitisedCss, sanitise_css};
pub use feeds::{atom_feed, badge_svg, summary_json};
pub use render::{
    MessageOptions, RenderOptions, overall_status, render, render_message_page, render_password_page,
    render_password_page_in,
};
pub use validate::{
    DataNeeds, MAX_BLOCKS, MAX_CHART_MONITORS, MAX_COLUMNS, MAX_MONITORS_PER_BLOCK, MAX_MONITORS_PER_PAGE,
    MAX_SECTIONS, check_size, data_needs, normalise, referenced_monitors, referenced_providers, validate,
    validate_theme,
};
