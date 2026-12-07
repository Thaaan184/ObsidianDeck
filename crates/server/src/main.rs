use std::sync::Arc;
use tracing::info;
use tracing_subscriber::EnvFilter;

use obsidiandeck_server::auth::owner::create_owner_account;
use obsidiandeck_server::config::AppConfig;
use obsidiandeck_server::db::init_pool;
use obsidiandeck_server::runtime::docker::DockerRuntime;
use obsidiandeck_server::runtime::mock::MockRuntime;
use obsidiandeck_server::runtime::ContainerRuntime;
use obsidiandeck_server::{build_app, AppState};

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("sleep-proxy") {
        if let Err(err) =
            obsidiandeck_server::minecraft::sleep::run_sleep_proxy_cli(&args[2..]).await
        {
            eprintln!("Error: {err}");
            std::process::exit(1);
        }
        return;
    }
    if args.get(1).map(String::as_str) == Some("create-owner") {
        if let Err(err) = run_create_owner_cli(&args[2..]).await {
            eprintln!("Error: {err}");
            std::process::exit(1);
        }
        return;
    }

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
        Arc::new(MockRuntime::default())
    } else {
        Arc::new(DockerRuntime::connect(config.docker_socket.as_deref()))
    };

    let bind_addr = config.bind_addr;
    let state = AppState::new(config, pool, runtime);
    obsidiandeck_server::minecraft::backups::spawn_backup_scheduler(state.clone());
    obsidiandeck_server::minecraft::sleep::spawn_sleep_manager(state.clone());
    let app = build_app(state);

    let listener = tokio::net::TcpListener::bind(bind_addr)
        .await
        .expect("failed to bind TCP listener");
    info!(%bind_addr, "ObsidianDeck server listening");

    axum::serve(listener, app)
        .await
        .expect("server terminated with error");
}

async fn run_create_owner_cli(args: &[String]) -> Result<(), String> {
    let mut username = std::env::var("OBSIDIANDECK_OWNER_USERNAME").ok();
    let mut password = std::env::var("OBSIDIANDECK_OWNER_PASSWORD").ok();
    let mut email = std::env::var("OBSIDIANDECK_OWNER_EMAIL").ok();

    let mut idx = 0;
    while idx < args.len() {
        match args[idx].as_str() {
            "--username" => {
                idx += 1;
                username = Some(
                    args.get(idx)
                        .ok_or("--username requires a value")?
                        .to_string(),
                );
            }
            "--password" => {
                idx += 1;
                password = Some(
                    args.get(idx)
                        .ok_or("--password requires a value")?
                        .to_string(),
                );
            }
            "--email" => {
                idx += 1;
                email = Some(args.get(idx).ok_or("--email requires a value")?.to_string());
            }
            other => {
                return Err(format!(
                    "Unknown flag '{other}'. Usage: obsidiandeck-server create-owner --username <name> --password <pass> [--email <email>]"
                ));
            }
        }
        idx += 1;
    }

    let username = username.ok_or("Missing --username (or OBSIDIANDECK_OWNER_USERNAME)")?;
    let password = password.ok_or("Missing --password (or OBSIDIANDECK_OWNER_PASSWORD)")?;

    let config = AppConfig::from_env()?;
    let pool = init_pool(&config.db_path())
        .await
        .map_err(|err| format!("database init failed: {err}"))?;

    let user_id = create_owner_account(&pool, &username, email, &password)
        .await
        .map_err(|err| err.to_string())?;

    println!("Owner account '{username}' created (id: {user_id}).");
    Ok(())
}
