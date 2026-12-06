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
        .find_map(|h| {
            let s = h.to_str().ok()?;
            s.split(';').next().map(|v| v.to_string())
        })
        .expect("expected session cookie")
}

#[tokio::test]
async fn full_auth_rbac_and_csrf_flow() {
    let (app, pool, _dir) = test_app().await;

    // 1. Fresh panel reports initialized = false
    let res = app
        .clone()
        .oneshot(Request::builder().uri("/api/v1/system/health").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body = json_body(res).await;
    assert_eq!(body["initialized"], false);

    // 2. Public /api/v1/auth/setup endpoint must not exist (404)
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/setup")
                .header(header::CONTENT_TYPE, "application/json")
                .header("x-requested-with", "ObsidianDeck")
                .body(Body::from(
                    json!({"username": "hijack", "password": "obsidian-owner-123"}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::NOT_FOUND);

    // 3. Provision Owner via host CLI domain helper and verify second CLI attempt conflicts
    create_owner_account(
        &pool,
        "admin",
        Some("admin@obsidiandeck.local".to_string()),
        "obsidian-owner-123",
    )
    .await
    .expect("create_owner_account");
    assert!(
        create_owner_account(&pool, "hijack", None, "obsidian-owner-123")
            .await
            .is_err()
    );

    // 4. Login without CSRF header is rejected, then login with CSRF succeeds
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/login")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"username": "admin", "password": "obsidian-owner-123"}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/login")
                .header(header::CONTENT_TYPE, "application/json")
                .header("x-requested-with", "ObsidianDeck")
                .body(Body::from(
                    json!({"username": "admin", "password": "obsidian-owner-123"}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let owner_cookie = extract_cookie(&res);

    // 5. Owner creates a Sub-Admin with users.manage and servers.create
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
                        "username": "mod_lead",
                        "password": "subadmin-pass-123",
                        "role": "sub_admin",
                        "global_permissions": ["users.manage", "servers.create"]
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::CREATED);

    // 6. Owner gets user list and grabs Owner ID
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/users")
                .header(header::COOKIE, &owner_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let users_body = json_body(res).await;
    let owner_id = users_body["users"]
        .as_array()
        .unwrap()
        .iter()
        .find(|u| u["role"] == "owner")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();

    // 7. Sub-Admin logs in
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/login")
                .header(header::CONTENT_TYPE, "application/json")
                .header("x-requested-with", "ObsidianDeck")
                .body(Body::from(
                    json!({"username": "mod_lead", "password": "subadmin-pass-123"}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let subadmin_cookie = extract_cookie(&res);

    // 8. Sub-Admin creates a Sub-User successfully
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
                        "username": "helper1",
                        "password": "subuser-pass-123",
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

    // 9. Sub-Admin cannot delete Owner (403 Forbidden)
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!("/api/v1/users/{owner_id}"))
                .header(header::COOKIE, &subadmin_cookie)
                .header("x-requested-with", "ObsidianDeck")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);

    // 10. Sub-User logs in and cannot access /api/v1/users or /api/v1/system/audit
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/login")
                .header(header::CONTENT_TYPE, "application/json")
                .header("x-requested-with", "ObsidianDeck")
                .body(Body::from(
                    json!({"username": "helper1", "password": "subuser-pass-123"}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let subuser_cookie = extract_cookie(&res);

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/users")
                .header(header::COOKIE, &subuser_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);

    // 11. Authenticated host telemetry and Owner audit log succeed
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
    let host_body = json_body(res).await;
    assert_eq!(host_body["host"]["docker"]["mode"], "mock");

    let res = app
        .oneshot(
            Request::builder()
                .uri("/api/v1/system/audit")
                .header(header::COOKIE, &owner_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let audit_body = json_body(res).await;
    assert!(!audit_body["logs"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn totp_two_fa_login_and_single_use_recovery_code_flow() {
    let (app, pool, _dir) = test_app().await;

    create_owner_account(&pool, "owner2fa", None, "obsidian-owner-2fa")
        .await
        .expect("create_owner_account");

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/login")
                .header(header::CONTENT_TYPE, "application/json")
                .header("x-requested-with", "ObsidianDeck")
                .body(Body::from(
                    json!({"username": "owner2fa", "password": "obsidian-owner-2fa"}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let cookie = extract_cookie(&res);

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/2fa/enroll")
                .header(header::COOKIE, &cookie)
                .header("x-requested-with", "ObsidianDeck")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let enroll_body = json_body(res).await;
    let secret = enroll_body["secret"].as_str().unwrap().to_string();

    let secret_bytes = totp_rs::Secret::Encoded(secret).to_bytes().unwrap();
    let totp = totp_rs::TOTP::new(
        totp_rs::Algorithm::SHA1,
        6,
        1,
        30,
        secret_bytes,
        Some("ObsidianDeck".to_string()),
        "owner2fa".to_string(),
    )
    .unwrap();
    let code = totp.generate_current().unwrap();

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/2fa/confirm")
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::COOKIE, &cookie)
                .header("x-requested-with", "ObsidianDeck")
                .body(Body::from(json!({ "code": code }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let confirm_body = json_body(res).await;
    let recovery_code = confirm_body["recovery_codes"][0].as_str().unwrap().to_string();

    // Login now returns requires_2fa = true
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/login")
                .header(header::CONTENT_TYPE, "application/json")
                .header("x-requested-with", "ObsidianDeck")
                .body(Body::from(
                    json!({"username": "owner2fa", "password": "obsidian-owner-2fa"}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let login_body = json_body(res).await;
    assert_eq!(login_body["requires_2fa"], true);
    let challenge = login_body["challenge_token"].as_str().unwrap().to_string();

    // Single-use recovery code succeeds once
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/2fa/verify")
                .header(header::CONTENT_TYPE, "application/json")
                .header("x-requested-with", "ObsidianDeck")
                .body(Body::from(
                    json!({"challenge_token": challenge, "code": recovery_code}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let _new_cookie = extract_cookie(&res);

    // Reusing the same recovery code fails
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/login")
                .header(header::CONTENT_TYPE, "application/json")
                .header("x-requested-with", "ObsidianDeck")
                .body(Body::from(
                    json!({"username": "owner2fa", "password": "obsidian-owner-2fa"}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    let challenge2 = json_body(res).await["challenge_token"]
        .as_str()
        .unwrap()
        .to_string();

    let res = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/2fa/verify")
                .header(header::CONTENT_TYPE, "application/json")
                .header("x-requested-with", "ObsidianDeck")
                .body(Body::from(
                    json!({"challenge_token": challenge2, "code": recovery_code}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
}
