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
    let config = AppConfig::for_mock_dir(dir.path().to_path_buf());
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

    // 5. Non-Owner host telemetry redaction + Owner full host telemetry
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/system/host")
                .header(header::COOKIE, &subuser_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let sub_host = json_body(res).await;
    assert_eq!(sub_host["host"]["detailed"], false);
    assert!(sub_host["host"].get("os_name").is_none());
    assert!(sub_host["host"].get("cpu_brand").is_none());
    assert!(sub_host["host"].get("docker").is_none());
    assert!(sub_host["host"].get("cpu_usage_percent").is_some());
    assert!(sub_host["host"].get("memory_used_bytes").is_some());
    assert!(sub_host["host"].get("disk_total_bytes").is_some());

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/system/host")
                .header(header::COOKIE, &owner_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let owner_host = json_body(res).await;
    assert_eq!(owner_host["host"]["detailed"], true);
    assert!(owner_host["host"].get("os_name").is_some());
    assert!(owner_host["host"].get("docker").is_some());

    // 6. Panel settings & network endpoints
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri("/api/v1/system/settings")
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::COOKIE, &owner_cookie)
                .header("x-requested-with", "ObsidianDeck")
                .body(Body::from(
                    json!({
                        "public_panel_url": "https://panel.rawr.my.id",
                        "public_java_address": "mcgraw-fastest.tun.ply.gg",
                        "public_bedrock_address": "bedrock.rawr.my.id:46406",
                        "session_idle_timeout_minutes": 15
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let saved_ep = json_body(res).await;
    assert_eq!(saved_ep["endpoints"]["public_java_address"], "mcgraw-fastest.tun.ply.gg");

    // 7. Server network update + content upload/toggle/delete
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!("/api/v1/servers/{server_id}/network"))
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::COOKIE, &owner_cookie)
                .header("x-requested-with", "ObsidianDeck")
                .body(Body::from(
                    json!({
                        "public_address": "play.rawr.my.id",
                        "bedrock_enabled": true,
                        "bedrock_port": 19132,
                        "bedrock_public_address": "bedrock.rawr.my.id:46406"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let net_body = json_body(res).await;
    assert_eq!(net_body["server"]["bedrock_enabled"], true);
    assert_eq!(net_body["server"]["public_address"], "play.rawr.my.id");

    let boundary = "----ObsidianBoundary";
    let mut multipart_bytes = Vec::new();
    multipart_bytes.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"demo-plugin.jar\"\r\nContent-Type: application/java-archive\r\n\r\n"
        )
        .as_bytes(),
    );
    multipart_bytes.extend_from_slice(b"PK\x03\x04fakejarpayload");
    multipart_bytes.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/servers/{server_id}/content/upload"))
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={boundary}"),
                )
                .header(header::COOKIE, &owner_cookie)
                .header("x-requested-with", "ObsidianDeck")
                .body(Body::from(multipart_bytes))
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
                .uri(format!("/api/v1/servers/{server_id}/content/toggle"))
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::COOKIE, &owner_cookie)
                .header("x-requested-with", "ObsidianDeck")
                .body(Body::from(json!({"file_name": "demo-plugin.jar"}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(json_body(res).await["enabled"], false);
    assert!(dir
        .path()
        .join("servers")
        .join(&server_id)
        .join("plugins")
        .join("demo-plugin.jar.disabled")
        .exists());

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!("/api/v1/servers/{server_id}/content/demo-plugin.jar.disabled"))
                .header(header::COOKIE, &owner_cookie)
                .header("x-requested-with", "ObsidianDeck")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    // 8. Session inactivity timeout rejects idle sessions after configured minutes
    let stale_time = (chrono::Utc::now() - chrono::Duration::minutes(20)).to_rfc3339();
    sqlx::query("UPDATE sessions SET last_seen_at = ? WHERE user_id = ?")
        .bind(&stale_time)
        .bind(&subuser_id)
        .execute(&pool)
        .await
        .expect("age session");

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/auth/me")
                .header(header::COOKIE, &subuser_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);

    // 8b. Milestone 4 File Manager + server.properties + Player Manager (online kick + offline op/ban)
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/servers/{server_id}/files/mkdir"))
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::COOKIE, &owner_cookie)
                .header("x-requested-with", "ObsidianDeck")
                .body(Body::from(json!({"path": "config/custom"}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri(format!("/api/v1/servers/{server_id}/files/write"))
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::COOKIE, &owner_cookie)
                .header("x-requested-with", "ObsidianDeck")
                .body(Body::from(json!({"path": "config/custom/pack.toml", "content": "difficulty = 3\n"}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/servers/{server_id}/files/read?path=../../etc/passwd"))
                .header(header::COOKIE, &owner_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri(format!("/api/v1/servers/{server_id}/properties"))
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::COOKIE, &owner_cookie)
                .header("x-requested-with", "ObsidianDeck")
                .body(Body::from(
                    json!({
                        "updates": {
                            "motd": "\u{00A7}4\u{00A7}lDIMARI AJE CUYY\n\u{00A7}7DeceasedCraft",
                            "online-mode": "false",
                            "pvp": "true"
                        }
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let props_body = json_body(res).await;
    assert_eq!(props_body["properties"]["online-mode"], "false");
    assert_eq!(props_body["properties"]["pvp"], "true");

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/servers/{server_id}/players/action"))
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::COOKIE, &owner_cookie)
                .header("x-requested-with", "ObsidianDeck")
                .body(Body::from(json!({"action": "kick", "username": "Griefer99", "reason": "Test"}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(json_body(res).await["dispatched_live"], true);

    // 9. Stop, test offline player JSON updates, and delete server with files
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
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/servers/{server_id}/players/action"))
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::COOKIE, &owner_cookie)
                .header("x-requested-with", "ObsidianDeck")
                .body(Body::from(json!({"action": "op", "username": "huthaaan"}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(json_body(res).await["dispatched_live"], false);

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/servers/{server_id}/players"))
                .header(header::COOKIE, &owner_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(json_body(res).await["ops"][0]["name"], "huthaaan");

    let res = app
        .clone()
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

#[tokio::test]
async fn m5_backups_crash_analyzer_and_settings_flow() {
    let (app, pool, dir) = test_app().await;

    create_owner_account(&pool, "huthaaan", None, "StrongPassword123!")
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
                    json!({
                        "username": "huthaaan",
                        "password": "StrongPassword123!"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let owner_cookie = extract_cookie(&res);

    // 1. Create a Paper server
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
                        "name": "M5 Test Realm",
                        "software": "paper",
                        "mc_version": "1.21.4",
                        "memory_mb": 2048,
                        "port": 25577,
                        "jvm_preset": "aikar",
                        "custom_jvm_args": "",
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

    // Seed world data & crash report on disk
    let srv_dir = dir.path().join("servers").join(&server_id);
    std::fs::create_dir_all(srv_dir.join("world")).unwrap();
    std::fs::write(srv_dir.join("world/level.dat"), b"GOOD_WORLD_STATE").unwrap();
    std::fs::create_dir_all(srv_dir.join("crash-reports")).unwrap();
    std::fs::write(
        srv_dir.join("crash-reports/crash-2026-test.txt"),
        "java.lang.OutOfMemoryError: Java heap space\nConnecting IP 203.0.113.45",
    )
    .unwrap();

    // 2. Create zstd backup & verify listing + download
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/servers/{server_id}/backups"))
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::COOKIE, &owner_cookie)
                .header("x-requested-with", "ObsidianDeck")
                .body(Body::from(json!({"name": "Pre-Update Snapshot", "upload_to_s3": false}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);
    let created_backup = json_body(res).await;
    let backup_id = created_backup["backup"]["id"].as_str().unwrap().to_string();
    assert_eq!(created_backup["backup"]["storage_backend"], "local");
    assert!(created_backup["backup"]["size_bytes"].as_i64().unwrap() > 0);

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/servers/{server_id}/backups/{backup_id}/download"))
                .header(header::COOKIE, &owner_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    // Corrupt world, then 1-click restore and verify original file returns
    std::fs::write(srv_dir.join("world/level.dat"), b"DESTROYED").unwrap();
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/servers/{server_id}/backups/{backup_id}/restore"))
                .header(header::COOKIE, &owner_cookie)
                .header("x-requested-with", "ObsidianDeck")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(
        std::fs::read(srv_dir.join("world/level.dat")).unwrap(),
        b"GOOD_WORLD_STATE"
    );

    // 3. Update backup schedule
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri(format!("/api/v1/servers/{server_id}/backups/schedule"))
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::COOKIE, &owner_cookie)
                .header("x-requested-with", "ObsidianDeck")
                .body(Body::from(
                    json!({
                        "enabled": true,
                        "interval_minutes": 180,
                        "retention_count": 7,
                        "upload_to_s3": false
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let sched = json_body(res).await;
    assert_eq!(sched["schedule"]["enabled"], true);
    assert_eq!(sched["schedule"]["retention_count"], 7);

    // 4. Crash Analyzer detects OutOfMemoryError and redacts IP
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/servers/{server_id}/crash"))
                .header(header::COOKIE, &owner_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let analysis = json_body(res).await["analysis"].clone();
    assert_eq!(analysis["diagnoses"][0]["code"], "JVM_OUT_OF_MEMORY");
    assert!(
        analysis["shareable_log_preview"]
            .as_str()
            .unwrap()
            .contains("[REDACTED_IP]")
    );

    // 5. Delete backup + check Settings Discord/S3 roundtrip
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!("/api/v1/servers/{server_id}/backups/{backup_id}"))
                .header(header::COOKIE, &owner_cookie)
                .header("x-requested-with", "ObsidianDeck")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri("/api/v1/system/settings")
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::COOKIE, &owner_cookie)
                .header("x-requested-with", "ObsidianDeck")
                .body(Body::from(
                    json!({
                        "public_panel_url": "https://panel.rawr.my.id",
                        "public_java_address": "play.rawr.my.id",
                        "public_bedrock_address": "bedrock.rawr.my.id:19132",
                        "session_idle_timeout_minutes": 45,
                        "s3_endpoint": "https://r2.example.com",
                        "s3_bucket": "obsidiandeck-backups",
                        "s3_region": "auto",
                        "s3_access_key": "R2ACCESS",
                        "s3_secret_key": "R2SECRET"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let settings_res = json_body(res).await;
    assert_eq!(settings_res["settings"]["s3_configured"], true);
    assert_eq!(settings_res["endpoints"]["public_java_address"], "play.rawr.my.id");

    // 6. Rename server + World info & reset with custom seed
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!("/api/v1/servers/{server_id}"))
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::COOKIE, &owner_cookie)
                .header("x-requested-with", "ObsidianDeck")
                .body(Body::from(json!({"name": "Renamed Realm"}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(json_body(res).await["server"]["name"], "Renamed Realm");

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/servers/{server_id}/world/reset"))
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::COOKIE, &owner_cookie)
                .header("x-requested-with", "ObsidianDeck")
                .body(Body::from(
                    json!({
                        "seed": "42424242",
                        "level_type": "minecraft:normal",
                        "create_backup_first": true
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert!(!srv_dir.join("world").exists());

    let res = app
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/servers/{server_id}/world"))
                .header(header::COOKIE, &owner_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let world_info = json_body(res).await["world"].clone();
    assert_eq!(world_info["seed"], "42424242");
    assert_eq!(world_info["world_exists"], false);
}

#[tokio::test]
async fn auto_sleep_daily_wib_backups_and_online_offline_players_flow() {
    let (app, pool, dir) = test_app().await;

    create_owner_account(&pool, "huthaaan", None, "StrongPassword123!")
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
                    json!({"username": "huthaaan", "password": "StrongPassword123!"}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    let owner_cookie = extract_cookie(&res);

    // 1. Create and start server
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
                        "name": "Sleepy SMP",
                        "software": "paper",
                        "mc_version": "1.21.4",
                        "memory_mb": 2048,
                        "port": 25566,
                        "eula_accepted": true,
                        "start_after_create": true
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

    // 2. Default backup schedule is 1x 24h (daily 03:00 WIB) + update daily WIB times
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/servers/{server_id}/backups"))
                .header(header::COOKIE, &owner_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let default_sched = json_body(res).await["schedule"].clone();
    assert_eq!(default_sched["interval_minutes"], 1440);
    assert_eq!(default_sched["schedule_mode"], "daily");
    assert_eq!(default_sched["schedule_times"], json!(["03:00"]));
    assert_eq!(default_sched["timezone"], "Asia/Jakarta");

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri(format!("/api/v1/servers/{server_id}/backups/schedule"))
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::COOKIE, &owner_cookie)
                .header("x-requested-with", "ObsidianDeck")
                .body(Body::from(
                    json!({
                        "enabled": true,
                        "interval_minutes": 1440,
                        "retention_count": 7,
                        "upload_to_s3": false,
                        "schedule_mode": "daily",
                        "schedule_times": ["15:00", "03:00"]
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let updated_sched = json_body(res).await["schedule"].clone();
    assert_eq!(updated_sched["schedule_mode"], "daily");
    assert_eq!(updated_sched["schedule_times"], json!(["03:00", "15:00"]));
    assert!(updated_sched["next_run_at"].as_str().is_some());

    // 3. Online/offline player split + whitelist_on/off
    let srv_dir = dir.path().join("servers").join(&server_id);
    std::fs::create_dir_all(srv_dir.join("logs")).unwrap();
    std::fs::write(
        srv_dir.join("logs/latest.log"),
        "[19:00:00] [Server thread/INFO]: NekoMorie joined the game\n[19:01:00] [Server thread/INFO]: Steve joined the game\n[19:02:00] [Server thread/INFO]: Steve left the game\n",
    )
    .unwrap();
    std::fs::write(
        srv_dir.join("usercache.json"),
        serde_json::to_string(&json!([
            {"name": "NekoMorie", "uuid": "11111111-1111-1111-1111-111111111111"},
            {"name": "Steve", "uuid": "22222222-2222-2222-2222-222222222222"}
        ]))
        .unwrap(),
    )
    .unwrap();

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/servers/{server_id}/players"))
                .header(header::COOKIE, &owner_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let players_body = json_body(res).await;
    assert_eq!(players_body["online_players"].as_array().unwrap().len(), 1);
    assert_eq!(players_body["online_players"][0]["name"], "NekoMorie");
    assert_eq!(players_body["offline_players"].as_array().unwrap().len(), 1);
    assert_eq!(players_body["offline_players"][0]["name"], "Steve");
    assert_eq!(players_body["whitelist_enabled"], false);

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/servers/{server_id}/players/action"))
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::COOKIE, &owner_cookie)
                .header("x-requested-with", "ObsidianDeck")
                .body(Body::from(json!({"action": "whitelist_on"}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let props_raw = std::fs::read_to_string(srv_dir.join("server.properties")).unwrap();
    assert!(props_raw.contains("white-list=true"));

    // 4. Configure Auto-Sleep + transition to Sleeping + Wake via Start
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!("/api/v1/servers/{server_id}/sleep"))
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::COOKIE, &owner_cookie)
                .header("x-requested-with", "ObsidianDeck")
                .body(Body::from(
                    json!({
                        "auto_sleep_enabled": true,
                        "auto_sleep_idle_minutes": 30,
                        "sleep_motd": "§eServer Sleeping\n§7Click to start!",
                        "starting_motd": "§bServer Starting...\n§7Please wait!"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let sleep_cfg = json_body(res).await["server"].clone();
    assert_eq!(sleep_cfg["auto_sleep_enabled"], true);
    assert_eq!(sleep_cfg["auto_sleep_idle_minutes"], 30);

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/v1/servers/{server_id}/power"))
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::COOKIE, &owner_cookie)
                .header("x-requested-with", "ObsidianDeck")
                .body(Body::from(json!({"action": "sleep"}).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(json_body(res).await["server"]["status"], "sleeping");
    assert!(srv_dir.join(".sleep-proxy.json").exists());

    // GET server detail keeps sleeping status without resetting to stopped
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/servers/{server_id}"))
                .header(header::COOKIE, &owner_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(json_body(res).await["server"]["status"], "sleeping");

    // Start / Wake cleans up sleep proxy and sets online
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
    assert_eq!(json_body(res).await["server"]["status"], "online");
    assert!(!srv_dir.join(".sleep-proxy.json").exists());

    // 5. Panel IANA Timezone setting validation & persistence
    let bad_tz = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri("/api/v1/system/settings")
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::COOKIE, &owner_cookie)
                .header("x-requested-with", "ObsidianDeck")
                .body(Body::from(
                    json!({
                        "public_panel_url": "https://panel.rawr.my.id",
                        "public_java_address": "mc.rawr.my.id",
                        "public_bedrock_address": "",
                        "session_idle_timeout_minutes": 30,
                        "timezone": "Mars/Olympus_Mons"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad_tz.status(), StatusCode::BAD_REQUEST);

    let ok_tz = app
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri("/api/v1/system/settings")
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::COOKIE, &owner_cookie)
                .header("x-requested-with", "ObsidianDeck")
                .body(Body::from(
                    json!({
                        "public_panel_url": "https://panel.rawr.my.id",
                        "public_java_address": "mc.rawr.my.id",
                        "public_bedrock_address": "",
                        "session_idle_timeout_minutes": 30,
                        "timezone": "Asia/Tokyo"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ok_tz.status(), StatusCode::OK);
    let tz_body = json_body(ok_tz).await;
    assert_eq!(tz_body["settings"]["timezone"], "Asia/Tokyo");
    assert_eq!(tz_body["endpoints"]["timezone"], "Asia/Tokyo");
}

#[tokio::test]
async fn dynamic_address_override_clear_flow() {
    let (app, pool, _dir) = test_app().await;

    create_owner_account(&pool, "huthaaan", None, "StrongPassword123!")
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
                    json!({"username": "huthaaan", "password": "StrongPassword123!"}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    let owner_cookie = extract_cookie(&res);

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
                        "name": "Dynamic SMP",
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

    // Set a static per-server override
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!("/api/v1/servers/{server_id}/network"))
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::COOKIE, &owner_cookie)
                .header("x-requested-with", "ObsidianDeck")
                .body(Body::from(
                    json!({
                        "public_address": "legacy.example.com",
                        "bedrock_enabled": false,
                        "bedrock_port": 19132,
                        "bedrock_public_address": ""
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    // Settings reports 1 Java override
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/system/settings")
                .header(header::COOKIE, &owner_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let settings_body = json_body(res).await;
    assert_eq!(settings_body["settings"]["overridden_java_server_count"], 1);
    assert_eq!(settings_body["settings"]["overridden_bedrock_server_count"], 0);

    // Update global address with clear_server_overrides = true
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri("/api/v1/system/settings")
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::COOKIE, &owner_cookie)
                .header("x-requested-with", "ObsidianDeck")
                .body(Body::from(
                    json!({
                        "public_panel_url": "https://panel.example.com",
                        "public_java_address": "play.example.com",
                        "public_bedrock_address": "bedrock.example.com:19132",
                        "session_idle_timeout_minutes": 30,
                        "clear_server_overrides": true
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let updated = json_body(res).await;
    assert_eq!(updated["endpoints"]["public_java_address"], "play.example.com");
    assert_eq!(updated["settings"]["overridden_java_server_count"], 0);
    assert_eq!(updated["settings"]["overridden_bedrock_server_count"], 0);

    // Server now inherits dynamically (public_address cleared to null)
    let res = app
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/servers/{server_id}"))
                .header(header::COOKIE, &owner_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let srv_body = json_body(res).await;
    assert!(srv_body["server"]["public_address"].is_null());
}
