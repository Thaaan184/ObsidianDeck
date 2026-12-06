use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::config::AppConfig;
use crate::auth::rate_limit::LoginRateLimiter;

#[derive(Clone)]
pub struct AppState {
    pub config: AppConfig,
    pub db: sqlx::SqlitePool,
    pub rate_limiter: Arc<LoginRateLimiter>,
    pub two_fa_challenges: Arc<Mutex<HashMap<String, PendingTwoFaChallenge>>>,
}

#[derive(Clone)]
pub struct PendingTwoFaChallenge {
    pub user_id: String,
    pub expires_at: Instant,
}

impl AppState {
    pub fn new(config: AppConfig, db: sqlx::SqlitePool) -> Self {
        Self {
            config,
            db,
            rate_limiter: Arc::new(LoginRateLimiter::new(Duration::from_secs(300), 10)),
            two_fa_challenges: Arc::new(Mutex::new(HashMap::new())),
        }
    }
}
