pub mod auth;
pub mod backups;
pub mod content;
pub mod crash;
pub mod files;
pub mod players;
pub mod properties;
pub mod servers;
pub mod system;
pub mod users;
pub mod world;

use axum::Router;
use crate::AppState;

pub fn api_router() -> Router<AppState> {
    Router::new()
        .nest("/auth", auth::router())
        .nest("/users", users::router())
        .nest("/servers", servers::router())
        .nest("/system", system::router())
}
