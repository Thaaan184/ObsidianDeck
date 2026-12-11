pub mod alerts;
pub mod audit;
pub mod auth;
pub mod config;
pub mod db;
pub mod error;
pub mod minecraft;
pub mod routes;
pub mod runtime;
pub mod settings;
pub mod state;
pub mod static_assets;
pub mod stealth;
pub mod system;

use axum::Router;
use axum::middleware;
use tower_http::compression::CompressionLayer;
use tower_http::limit::RequestBodyLimitLayer;
use tower_http::trace::TraceLayer;

use crate::auth::middleware::{csrf_guard, security_headers};
pub use state::AppState;

pub fn build_app(state: AppState) -> Router {
    let api = routes::api_router().route_layer(middleware::from_fn(csrf_guard));

    Router::new()
        .nest("/api/v1", api)
        .fallback(static_assets::serve_spa)
        .layer(middleware::from_fn(security_headers))
        .layer(RequestBodyLimitLayer::new(512 * 1024 * 1024))
        .layer(CompressionLayer::new())
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}
