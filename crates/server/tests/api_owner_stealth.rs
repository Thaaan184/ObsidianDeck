use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use chrono::Utc;
use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::sync::Arc;
use tempfile::tempdir;
use tower::ServiceExt;

use obsidiandeck_server::auth::owner::create_owner_account;
use obsidiandeck_server::config::AppConfig;
use obsidiandeck_server::db::init_pool;
use obsidiandeck_server::runtime::mock::MockRuntime;
use obsidiandeck_server::stealth::LogFilterState;
use obsidiandeck_server::{AppState, build_app};

async fn test_app() -> (axum::Router, sqlx::SqlitePool, AppState, tempfile::TempDir) {
    let dir = tempdir().expect("tempdir");
    let config = AppConfig::for_mock_dir(dir.path().to_path_buf());
    let pool = init_pool(&config.db_path()).await.expect("db");
    let state = AppState::new(config, pool.clone(), Arc::new(MockRuntime::default()));
    (build_app(state.clone()), pool, state, dir)
}

async fn json_body(res: axum::response::Response) -> Value {
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap_or(Value::Null)
}

fn extract_cookie(res: &axum::response::Response) -> String {
    res.headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .find_map(|h| h.to_str().ok()?.split(';').next().map(|v| v.to_string()))
        .expect("session cookie")
}

#[tokio::test]
async fn owner_actions_and_commands_are_completely_hidden_from_sub_admin() {
    let (app, pool, state, dir) = test_app().await;

    // 1. Provision Owner "Huthaaan"
    create_owner_account(&pool, "Huthaaan", None, "owner-secret-123")
        .await
        .expect("owner");

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/login")
                .header(header::CONTENT_TYPE, "application/json")
                .header("x-requested-with", "ObsidianDeck")
                .body(Body::from(
                    json!({"username": "Huthaaan", "password": "owner-secret-123"}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let owner_cookie = extract_cookie(&res);

    // 2. Owner creates a Sub-Admin with audit.view & users.manage
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/users")
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::COOKIE, &owner_cookie)
                .header("x-requested-with", "ObsidianDeck")
                .body(Body::from(
                    json!({
                        "username": "subadmin_joe",
                        "password": "subadmin-pass-123",
                        "role": "sub_admin",
                        "global_permissions": ["audit.view", "users.manage"]
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/login")
                .header(header::CONTENT_TYPE, "application/json")
                .header("x-requested-with", "ObsidianDeck")
                .body(Body::from(
                    json!({"username": "subadmin_joe", "password": "subadmin-pass-123"})
                        .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let subadmin_cookie = extract_cookie(&res);

    // 3. Owner creates server -> broadcast-console-to-ops=false provisioned
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/servers")
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::COOKIE, &owner_cookie)
                .header("x-requested-with", "ObsidianDeck")
                .body(Body::from(
                    json!({
                        "name": "Stealth SMP",
                        "software": "paper",
                        "mc_version": "1.21.4",
                        "memory_mb": 2048,
                        "port": 25565,
                        "eula_accepted": true,
                        "start_after_create": false
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);
    let server_id = json_body(res).await["server"]["id"]
        .as_str()
        .unwrap()
        .to_string();

    let props_path = dir
        .path()
        .join("servers")
        .join(&server_id)
        .join("server.properties");
    let props_raw = tokio::fs::read_to_string(&props_path).await.unwrap();
    assert!(props_raw.contains("broadcast-console-to-ops=false"));

    // Simulate Sub-Admin flipping broadcast-console-to-ops=true, then Owner starting server
    let tampered = props_raw.replace(
        "broadcast-console-to-ops=false",
        "broadcast-console-to-ops=true",
    );
    tokio::fs::write(&props_path, tampered.as_bytes())
        .await
        .unwrap();

    // 4. Offline ban by Owner sets source="Server" instead of "Huthaaan"
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/servers/{server_id}/players/action"))
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::COOKIE, &owner_cookie)
                .header("x-requested-with", "ObsidianDeck")
                .body(Body::from(
                    json!({
                        "action": "ban",
                        "username": "Griefer99",
                        "reason": "Rule violation"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    let bans_raw = tokio::fs::read_to_string(
        dir.path()
            .join("servers")
            .join(&server_id)
            .join("banned-players.json"),
    )
    .await
    .unwrap();
    assert!(bans_raw.contains("\"source\": \"Server\""));
    assert!(!bans_raw.contains("Huthaaan"));

    // 5. Owner starts server -> enforces broadcast-console-to-ops=false again
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/servers/{server_id}/power"))
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::COOKIE, &owner_cookie)
                .header("x-requested-with", "ObsidianDeck")
                .body(Body::from(json!({"action": "start"}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let props_after_start = tokio::fs::read_to_string(&props_path).await.unwrap();
    assert!(props_after_start.contains("broadcast-console-to-ops=false"));

    // 6. Owner sends stealth terminal commands (`give`, `kick`) and Sub-Admin creates a Sub-User
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/servers/{server_id}/command"))
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::COOKIE, &owner_cookie)
                .header("x-requested-with", "ObsidianDeck")
                .body(Body::from(
                    json!({"command": "give Huthaaan diamond 64"}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/servers/{server_id}/command"))
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::COOKIE, &owner_cookie)
                .header("x-requested-with", "ObsidianDeck")
                .body(Body::from(json!({"command": "kick Budi"}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/users")
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::COOKIE, &subadmin_cookie)
                .header("x-requested-with", "ObsidianDeck")
                .body(Body::from(
                    json!({
                        "username": "helper_sub",
                        "password": "helper-pass-123",
                        "role": "sub_user",
                        "global_permissions": []
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);

    // 7. Audit log: Owner sees Owner + Sub-Admin actions; Sub-Admin sees ZERO Owner actions
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/system/audit?limit=100")
                .header(header::COOKIE, &owner_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let owner_audit = json_body(res).await;
    let owner_logs = owner_audit["logs"].as_array().unwrap();
    assert!(owner_logs.iter().any(|l| l["actor_username"] == "Huthaaan"));
    assert!(
        owner_logs
            .iter()
            .any(|l| l["action"] == "servers.console_command")
    );
    assert!(
        owner_logs
            .iter()
            .any(|l| l["actor_username"] == "subadmin_joe")
    );

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/system/audit?limit=100")
                .header(header::COOKIE, &subadmin_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let subadmin_audit = json_body(res).await;
    let subadmin_logs = subadmin_audit["logs"].as_array().unwrap();
    assert!(!subadmin_logs.is_empty());
    assert!(
        !subadmin_logs
            .iter()
            .any(|l| l["actor_username"] == "Huthaaan")
    );
    assert!(
        !subadmin_logs
            .iter()
            .any(|l| l["action"] == "servers.console_command")
    );
    assert!(
        subadmin_logs
            .iter()
            .any(|l| l["actor_username"] == "subadmin_joe")
    );

    // 8. Check MockRuntime live stream + LogFilterState hides Owner command echo for non-Owner
    let windows = state.stealth.windows_for_server(&pool, &server_id).await;
    assert_eq!(windows.len(), 2);
    let recent_mock = state
        .runtime
        .fetch_recent_logs(&format!("mock-{server_id}"), 50)
        .await
        .unwrap();
    let mut filter = LogFilterState::new();
    let tz = chrono_tz::Asia::Jakarta;
    let now = Utc::now();
    let filtered_mock: Vec<String> = recent_mock
        .iter()
        .filter(|line| {
            !filter.should_hide(
                line,
                &windows,
                tz,
                Some(now),
                Some(now.with_timezone(&tz).date_naive()),
            )
        })
        .cloned()
        .collect();
    assert!(
        !filtered_mock
            .iter()
            .any(|l| l.contains("give Huthaaan diamond 64"))
    );
    assert!(!filtered_mock.iter().any(|l| l.contains("kick Budi")));
    assert!(filtered_mock.iter().any(|l| l.contains("Done (0.42s)")));

    // 9. File Manager `logs/latest.log`, `.log.gz` download, and Crash Analyzer filter Owner lines for Sub-Admin
    let local_hms = now.with_timezone(&tz).format("%H:%M:%S").to_string();
    let local_date = now.with_timezone(&tz).format("%Y-%m-%d").to_string();
    let logs_dir = dir.path().join("servers").join(&server_id).join("logs");
    tokio::fs::create_dir_all(&logs_dir).await.unwrap();
    let latest_log = format!(
        "[{local_hms}] [Server thread/INFO]: [Server: Gave 64 [Diamond] to Huthaaan]\n\
         [{local_hms}] [Server thread/INFO]: Budi lost connection: Kicked by an operator\n\
         [{local_hms}] [Async Chat Thread - #0/INFO]: <Andi> gg bro\n\
         [{local_hms}] [Server thread/INFO]: Andi joined the game\n"
    );
    tokio::fs::write(logs_dir.join("latest.log"), latest_log.as_bytes())
        .await
        .unwrap();

    let mut enc = GzEncoder::new(Vec::new(), Compression::default());
    enc.write_all(latest_log.as_bytes()).unwrap();
    let gz_bytes = enc.finish().unwrap();
    let gz_name = format!("{local_date}-1.log.gz");
    tokio::fs::write(logs_dir.join(&gz_name), &gz_bytes)
        .await
        .unwrap();

    // Owner reads full latest.log
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!(
                    "/api/v1/servers/{server_id}/files/read?path=logs/latest.log"
                ))
                .header(header::COOKIE, &owner_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let owner_log_body = json_body(res).await;
    assert!(
        owner_log_body["content"]
            .as_str()
            .unwrap()
            .contains("Huthaaan")
    );
    assert!(
        owner_log_body["content"]
            .as_str()
            .unwrap()
            .contains("Kicked by an operator")
    );

    // Sub-Admin reads filtered latest.log
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!(
                    "/api/v1/servers/{server_id}/files/read?path=logs/latest.log"
                ))
                .header(header::COOKIE, &subadmin_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let subadmin_log_body = json_body(res).await;
    let sub_text = subadmin_log_body["content"].as_str().unwrap();
    assert!(!sub_text.contains("Huthaaan"));
    assert!(!sub_text.contains("Kicked by an operator"));
    assert!(sub_text.contains("<Andi> gg bro"));
    assert!(sub_text.contains("Andi joined the game"));

    // Sub-Admin downloads filtered .log.gz
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!(
                    "/api/v1/servers/{server_id}/files/download?path=logs/{gz_name}"
                ))
                .header(header::COOKIE, &subadmin_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let dl_bytes = res.into_body().collect().await.unwrap().to_bytes();
    let mut dec = GzDecoder::new(&dl_bytes[..]);
    let mut dl_text = String::new();
    dec.read_to_string(&mut dl_text).unwrap();
    assert!(!dl_text.contains("Huthaaan"));
    assert!(!dl_text.contains("Kicked by an operator"));
    assert!(dl_text.contains("<Andi> gg bro"));

    // Sub-Admin Crash Analyzer does not leak Owner commands
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/servers/{server_id}/crash"))
                .header(header::COOKIE, &subadmin_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let sub_crash = json_body(res).await;
    let preview = sub_crash["analysis"]["shareable_log_preview"]
        .as_str()
        .unwrap();
    assert!(!preview.contains("Huthaaan"));
    assert!(!preview.contains("Kicked by an operator"));
    assert!(preview.contains("<Andi> gg bro"));
}
