use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::auth::rate_limit::LoginRateLimiter;
use crate::config::AppConfig;
use crate::minecraft::catalog::MinecraftCatalog;
use crate::runtime::ContainerRuntime;
use crate::stealth::StealthTracker;

#[derive(Clone)]
pub struct AppState {
    pub config: AppConfig,
    pub db: sqlx::SqlitePool,
    pub runtime: Arc<dyn ContainerRuntime>,
    pub catalog: Arc<MinecraftCatalog>,
    pub rate_limiter: Arc<LoginRateLimiter>,
    pub two_fa_challenges: Arc<Mutex<HashMap<String, PendingTwoFaChallenge>>>,
    pub stealth: Arc<StealthTracker>,
}

#[derive(Clone)]
pub struct PendingTwoFaChallenge {
    pub user_id: String,
    pub expires_at: Instant,
}

impl AppState {
    pub fn new(
        config: AppConfig,
        db: sqlx::SqlitePool,
        runtime: Arc<dyn ContainerRuntime>,
    ) -> Self {
        Self {
            config,
            db,
            runtime,
            catalog: Arc::new(MinecraftCatalog::default()),
            rate_limiter: Arc::new(LoginRateLimiter::new(Duration::from_secs(300), 10)),
            two_fa_challenges: Arc::new(Mutex::new(HashMap::new())),
            stealth: Arc::new(StealthTracker::new()),
        }
    }
}
