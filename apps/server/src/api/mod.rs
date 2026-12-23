//! HTTP routes. `docs/openapi.yaml` describes them; a test keeps both in step.

pub mod account;
pub mod admin;
pub mod agents;
pub mod automations;
pub mod heartbeats;
pub mod incidents;
pub mod monitors;
pub mod notifications;
pub mod ops;
pub mod orgs;
pub mod overview;
pub mod pages;
pub mod plugins;
pub mod providers;
pub mod public;
pub mod themes;
pub mod vault;

use axum::{
    Json, Router,
    extract::DefaultBodyLimit,
    middleware,
    routing::{delete, get, patch, post, put},
};
use serde_json::json;
use tower_http::compression::{
    CompressionLayer,
    predicate::{DefaultPredicate, NotForContentType, Predicate},
};

use crate::{
    http::{json_errors, security_headers},
    state::App,
};

fn organisation() -> Router<App> {
    Router::new()
        .route("/", get(orgs::show).patch(orgs::update).delete(orgs::delete))
        .route("/members", get(orgs::members))
        .route("/members/{user}", patch(orgs::update_member).delete(orgs::remove_member))
        .route("/invitations", get(orgs::invitations).post(orgs::invite))
        .route("/invitations/{id}", delete(orgs::revoke_invitation))
        .route("/api-tokens", get(orgs::tokens).post(orgs::create_token))
        .route("/api-tokens/{id}", delete(orgs::delete_token))
        .route("/audit-log", get(orgs::audit_log))
        .route("/monitors", get(monitors::list).post(monitors::create))
        .route("/monitors/test", post(monitors::test))
        .route("/monitors/detect-provider", post(monitors::detect_provider))
        .route("/monitors/{id}", get(monitors::show).patch(monitors::update).delete(monitors::delete))
        .route("/monitors/{id}/check", post(monitors::check_now))
        .route("/monitors/{id}/pause", post(monitors::pause))
        .route("/monitors/{id}/resume", post(monitors::resume))
        .route("/monitors/{id}/locations", get(monitors::locations))
        .route("/monitors/{id}/results", get(monitors::results))
        .route("/monitors/{id}/series", get(monitors::series))
        .route("/monitors/{id}/uptime", get(monitors::uptime))
        .route("/monitors/{id}/days", get(monitors::days))
        .route("/monitors/{id}/periods", get(monitors::periods))
        .route("/monitors/{id}/heartbeats", get(monitors::heartbeats))
        .route(
            "/monitors/{id}/heartbeat-tokens",
            get(monitors::heartbeat_tokens).post(monitors::rotate_heartbeat_token),
        )
        .route("/monitors/{id}/heartbeat-tokens/{tid}", delete(monitors::delete_heartbeat_token))
        .route("/monitors/{id}/signing-secret", post(monitors::rotate_signing_secret))
        .route("/monitors/{id}/provider-incidents", get(monitors::provider_incidents))
        .route("/groups", get(monitors::groups).post(monitors::create_group))
        .route("/groups/{id}", patch(monitors::update_group).delete(monitors::delete_group))
        .route("/overview", get(overview::overview))
        .route("/events", get(overview::events))
        .route("/analytics", get(overview::analytics))
        .route("/analytics/export", get(overview::export))
        .route("/incidents", get(incidents::list).post(incidents::create))
        .route("/incidents/{id}", get(incidents::show).patch(incidents::update).delete(incidents::delete))
        .route("/incidents/{id}/updates", post(incidents::add_update))
        .route("/incidents/{id}/acknowledge", post(incidents::acknowledge))
        .route("/maintenance", get(incidents::list_maintenance).post(incidents::create_maintenance))
        .route(
            "/maintenance/{id}",
            get(incidents::show_maintenance)
                .patch(incidents::update_maintenance)
                .delete(incidents::delete_maintenance),
        )
        .route("/channel-kinds", get(notifications::kinds))
        .route("/channels", get(notifications::channels).post(notifications::create_channel))
        .route("/channels/test", post(notifications::test_unsaved))
        .route("/channels/{id}", patch(notifications::update_channel).delete(notifications::delete_channel))
        .route("/channels/{id}/test", post(notifications::test_channel))
        .route("/rules", get(notifications::rules).post(notifications::create_rule))
        .route("/rules/{id}", patch(notifications::update_rule).delete(notifications::delete_rule))
        .route("/deliveries", get(notifications::deliveries))
        .route("/deliveries/{id}/retry", post(notifications::retry))
        .route("/status-pages", get(pages::list).post(pages::create))
        .route("/status-pages/{id}", get(pages::show).patch(pages::update).delete(pages::delete))
        .route("/status-pages/{id}/draft", put(pages::save_draft))
        .route("/status-pages/{id}/preview", post(pages::preview))
        .route("/status-pages/{id}/publish", post(pages::publish))
        .route("/status-pages/{id}/unpublish", post(pages::unpublish))
        .route("/status-pages/{id}/versions", get(pages::versions))
        .route("/status-pages/{id}/versions/{n}", get(pages::version))
        .route("/status-pages/{id}/versions/{n}/restore", post(pages::restore))
        .route("/status-pages/{id}/verify-domain", post(pages::verify_domain))
        .route("/status-pages/{id}/subscribers", get(pages::subscribers))
        .route("/status-pages/{id}/subscribers/{sid}", delete(pages::delete_subscriber))
        .route("/themes", get(themes::list).post(themes::create))
        .route("/themes/{id}", get(themes::show).patch(themes::update).delete(themes::delete))
        .route("/assets", get(pages::assets).post(pages::upload_asset))
        .route("/assets/{id}", delete(pages::delete_asset))
        .route("/agents", get(agents::list).post(agents::create))
        .route("/agents/{id}", patch(agents::update).delete(agents::delete))
        .route("/agents/{id}/token", post(agents::rotate_token))
        .route("/agents/{id}/metrics", get(agents::metrics))
        .route("/secrets", get(vault::list).post(vault::create))
        .route("/secrets/{id}", patch(vault::update).delete(vault::delete))
        .route("/secrets/{id}/reveal", post(vault::reveal))
        .route("/providers", get(providers::list).post(providers::create))
        .route("/providers/test", post(providers::test))
        .route("/providers/{id}", patch(providers::update).delete(providers::delete))
        .route("/provider-incidents", get(providers::incidents))
        .route("/automations", get(automations::list).post(automations::create))
        .route(
            "/automations/{id}",
            get(automations::show).patch(automations::update).delete(automations::delete),
        )
        .route("/automations/{id}/run", post(automations::run))
        .route("/automations/{id}/runs", get(automations::runs))
        .route("/widgets", get(plugins::widgets))
        .route("/monitor-kinds", get(plugins::monitor_kinds))
        .route("/plugins/{plugin}/sources/{source}", post(plugins::data_source))
}

fn v1() -> Router<App> {
    Router::new()
        // Tells a dashboard that polls after the wizard that the setup is over.
        .route("/setup", get(|| async { Json(json!({ "needed": false, "database_configured": true, "defaults": { "public_url": "", "database_url": "" } })) }))
        .route("/auth/config", get(account::config))
        .route("/auth/register", post(account::register))
        .route("/auth/login", post(account::login))
        .route("/auth/logout", post(account::logout))
        .route("/auth/forgot", post(account::forgot))
        .route("/auth/reset", post(account::reset))
        .route("/auth/verify-email", post(account::verify_email))
        .route("/auth/resend-verification", post(account::resend_verification))
        .route("/me", get(account::me).patch(account::update_me))
        .route("/me/password", post(account::change_password))
        .route("/me/totp/start", post(account::totp_start))
        .route("/me/totp/confirm", post(account::totp_confirm))
        .route("/me/totp/disable", post(account::totp_disable))
        .route("/me/sessions", get(account::sessions).delete(account::end_other_sessions))
        .route("/me/sessions/{id}", delete(account::end_session))
        .route("/me/invitations/accept", post(account::accept_invitation))
        .route("/orgs", post(orgs::create))
        .nest("/orgs/{org}", organisation())
        .route("/heartbeat/{id}", get(heartbeats::success).post(heartbeats::success))
        .route("/heartbeat/{id}/start", get(heartbeats::start).post(heartbeats::start))
        .route("/heartbeat/{id}/success", get(heartbeats::success).post(heartbeats::success))
        .route("/heartbeat/{id}/fail", get(heartbeats::fail).post(heartbeats::fail))
        .route("/agent/connect", get(agents::connect))
        .route("/provider-hooks/{token}", post(providers::hook))
        .route("/hooks/{token}", post(automations::hook))
        .route("/plugins", get(plugins::list))
        .route("/plugins/marketplace", get(plugins::marketplace))
        .route("/plugins/inspect", post(plugins::inspect).layer(DefaultBodyLimit::max(17 * 1024 * 1024)))
        .route("/plugins/install", post(plugins::install))
        .route("/plugins/{id}", get(plugins::show).patch(plugins::update).delete(plugins::delete))
        .route("/plugins/{id}/logs", get(plugins::logs))
        .route("/admin/settings", get(admin::settings).patch(admin::update_settings))
        .route("/admin/settings/test-email", post(admin::test_email))
        .route("/admin/users", get(admin::users))
        .route("/admin/users/{id}", patch(admin::update_user))
        .route("/admin/system", get(admin::system))
        .route("/live", get(ops::live))
        .route("/tls/ask", get(public::tls_ask))
        .fallback(admin::unknown)
        .layer(DefaultBodyLimit::max(3 * 1024 * 1024))
}

fn status_pages() -> Router<App> {
    Router::new()
        .route("/status/{slug}", get(public::page))
        .route("/status/{slug}/summary.json", get(public::summary))
        .route("/status/{slug}/feed.atom", get(public::feed))
        .route("/status/{slug}/badge.svg", get(public::badge))
        .route("/status/{slug}/subscribe", post(public::subscribe))
        .route("/status/{slug}/confirm", get(public::confirm).post(public::confirm))
        .route("/status/{slug}/unsubscribe", get(public::unsubscribe).post(public::unsubscribe_now))
        .route("/status/{slug}/unlock", post(public::unlock))
        .route("/assets/{id}", get(pages::serve_asset))
        .layer(DefaultBodyLimit::max(64 * 1024))
}

pub fn router(app: App) -> Router {
    let routes = Router::new()
        .nest("/api/v1", v1())
        .merge(status_pages())
        .route("/healthz", get(ops::healthz))
        .route("/readyz", get(ops::readyz))
        .route("/metrics", get(ops::metrics))
        .fallback(ops::dashboard)
        .with_state(app.clone());
    // The outer router lets the domain rewrite happen before a route is chosen.
    Router::new()
        .fallback_service(routes)
        .layer(middleware::from_fn_with_state(app, public::custom_domains))
        .layer(middleware::from_fn(json_errors))
        .layer(middleware::from_fn(security_headers))
        .layer(
            CompressionLayer::new()
                .compress_when(DefaultPredicate::new().and(NotForContentType::const_new("application/wasm"))),
        )
}
