use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use std::sync::Arc;
use tempfile::tempdir;
use tower::ServiceExt;

use obsidiandeck_server::auth::owner::create_owner_account;
use obsidiandeck_server::config::AppConfig;
use obsidiandeck_server::db::init_pool;
use obsidiandeck_server::runtime::mock::MockRuntime;
use obsidiandeck_server::{build_app, AppState};

async fn test_app() -> (axum::Router, sqlx::SqlitePool, tempfile::TempDir) {
    let dir = tempdir().expect("tempdir");
    let config = AppConfig {
        bind_addr: "127.0.0.1:0".parse().unwrap(),
        data_dir: dir.path().to_path_buf(),
        host_data_dir: dir.path().to_path_buf(),
        docker_socket: None,
        cookie_secure: false,
        allow_mock_runtime: true,
    };
    let pool = init_pool(&config.db_path()).await.expect("db");
    let state = AppState::new(config, pool.clone(), Arc::new(MockRuntime::default()));
    (build_app(state), pool, dir)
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
async fn server_lifecycle_oom_headroom_and_subuser_rbac() {
    let (app, pool, dir) = test_app().await;

    create_owner_account(&pool, "huthaaan", None, "owner-secret-123")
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
                    json!({"username": "huthaaan", "password": "owner-secret-123"}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    let owner_cookie = extract_cookie(&res);

    // 1. Create a Paper 1.21.4 server (4096 MB JVM -> 4916 MB container headroom, Java 21)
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
                        "name": "Survival Core",
                        "software": "paper",
                        "mc_version": "1.21.4",
                        "memory_mb": 4096,
                        "port": 25565,
                        "jvm_preset": "aikar",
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
    let created = json_body(res).await;
    let server_id = created["server"]["id"].as_str().unwrap().to_string();
    assert_eq!(created["server"]["java_version"], 21);
    assert_eq!(created["server"]["container_memory_mb"], 4916);
    assert!(dir.path().join("servers").join(&server_id).join("eula.txt").exists());

    // 2. Duplicate port returns 409 Conflict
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
                        "name": "Port Conflict",
                        "software": "paper",
                        "mc_version": "1.21.4",
                        "memory_mb": 2048,
                        "port": 25565,
                        "eula_accepted": true
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::CONFLICT);

    // 3. Create Sub-User without permissions and verify 403 on power action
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
                        "username": "helper_mc",
                        "password": "helper-secret-123",
                        "role": "sub_user",
                        "global_permissions": []
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    let subuser_id = json_body(res).await["user"]["id"].as_str().unwrap().to_string();

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/login")
                .header(header::CONTENT_TYPE, "application/json")
                .header("x-requested-with", "ObsidianDeck")
                .body(Body::from(
                    json!({"username": "helper_mc", "password": "helper-secret-123"}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    let subuser_cookie = extract_cookie(&res);

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/servers/{server_id}/power"))
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::COOKIE, &subuser_cookie)
                .header("x-requested-with", "ObsidianDeck")
                .body(Body::from(json!({"action": "start"}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);

    // 4. Owner grants power.control + console.write to Sub-User, then start + command succeed
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri(format!("/api/v1/users/{subuser_id}/servers/{server_id}"))
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::COOKIE, &owner_cookie)
                .header("x-requested-with", "ObsidianDeck")
                .body(Body::from(
                    json!({"permissions": ["console.read", "console.write", "power.control"]})
                        .to_string(),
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
                .uri(format!("/api/v1/servers/{server_id}/power"))
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::COOKIE, &subuser_cookie)
                .header("x-requested-with", "ObsidianDeck")
                .body(Body::from(json!({"action": "start"}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(json_body(res).await["server"]["status"], "online");

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/servers/{server_id}/command"))
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::COOKIE, &subuser_cookie)
                .header("x-requested-with", "ObsidianDeck")
                .body(Body::from(json!({"command": "list"}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    // 5. Stop and delete server with files
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/servers/{server_id}/power"))
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::COOKIE, &owner_cookie)
                .header("x-requested-with", "ObsidianDeck")
                .body(Body::from(json!({"action": "stop"}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(json_body(res).await["server"]["status"], "stopped");

    let res = app
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!("/api/v1/servers/{server_id}?delete_files=true"))
                .header(header::COOKIE, &owner_cookie)
                .header("x-requested-with", "ObsidianDeck")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert!(!dir.path().join("servers").join(&server_id).exists());
}
