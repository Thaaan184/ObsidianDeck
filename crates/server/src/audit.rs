use chrono::Utc;
use serde_json::Value;
use sqlx::SqlitePool;
use tracing::warn;

pub async fn record_audit(
    pool: &SqlitePool,
    actor_user_id: Option<&str>,
    actor_username: &str,
    action: &str,
    target_type: Option<&str>,
    target_id: Option<&str>,
    metadata: Option<Value>,
    ip_address: Option<&str>,
) {
    let meta_str = metadata.map(|v| v.to_string());
    let now = Utc::now().to_rfc3339();
    if let Err(err) = sqlx::query(
        "INSERT INTO audit_logs (actor_user_id, actor_username, action, target_type, target_id, metadata_json, ip_address, created_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(actor_user_id)
    .bind(actor_username)
    .bind(action)
    .bind(target_type)
    .bind(target_id)
    .bind(meta_str)
    .bind(ip_address)
    .bind(now)
    .execute(pool)
    .await
    {
        warn!(?err, action, "failed to write audit log entry");
    }
}
