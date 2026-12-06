use std::sync::Arc;
use tracing::info;
use tracing_subscriber::EnvFilter;

use obsidiandeck_server::config::AppConfig;
use obsidiandeck_server::db::init_pool;
use obsidiandeck_server::runtime::docker::DockerRuntime;
use obsidiandeck_server::runtime::mock::MockRuntime;
use obsidiandeck_server::runtime::ContainerRuntime;
use obsidiandeck_server::{build_app, AppState};

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("obsidiandeck_server=info,tower_http=info")),
        )
        .init();

    let config = AppConfig::from_env().expect("invalid environment configuration");
    let pool = init_pool(&config.db_path())
        .await
        .expect("failed to initialize SQLite database");

    let runtime: Arc<dyn ContainerRuntime> = if config.allow_mock_runtime {
        info!("using mock container runtime");
        Arc::new(MockRuntime)
    } else {
        Arc::new(DockerRuntime::connect(config.docker_socket.as_deref()))
    };

    let bind_addr = config.bind_addr;
    let state = AppState::new(config, pool, runtime);
    let app = build_app(state);

    let listener = tokio::net::TcpListener::bind(bind_addr)
        .await
        .expect("failed to bind TCP listener");
    info!(%bind_addr, "ObsidianDeck server listening");

    axum::serve(listener, app)
        .await
        .expect("server terminated with error");
}
