use std::collections::{HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chrono::Utc;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tracing::{info, warn};

use crate::alerts::{notify_panel_event, AlertLevel};
use crate::error::{AppError, AppResult};
use crate::minecraft::backups::server_data_dir;
use crate::minecraft::players::{detect_online_players, parse_list_command_output};
use crate::routes::properties::parse_java_properties;
use crate::routes::servers::{start_server_container, ServerRow, SERVER_SELECT_COLS};
use crate::runtime::SleepProxyContainerSpec;
use crate::AppState;

const SLEEP_STATE_FILE_NAME: &str = ".sleep-proxy.json";
const WAKE_REQUEST_FILE_NAME: &str = ".wake-request";
const DEFAULT_PROTOCOL_VERSION: i32 = 767;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SleepProxyStateFile {
    pub server_name: String,
    pub mc_version: String,
    pub max_players: i64,
    pub state: String,
    pub sleep_motd: String,
    pub starting_motd: String,
    pub favicon: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WakeRequestFile {
    pub username: String,
    pub requested_at: String,
}

pub fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as usize;
        let b1 = chunk.get(1).copied().unwrap_or(0) as usize;
        let b2 = chunk.get(2).copied().unwrap_or(0) as usize;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[(triple >> 18) & 0x3F] as char);
        out.push(TABLE[(triple >> 12) & 0x3F] as char);
        out.push(if chunk.len() > 1 {
            TABLE[(triple >> 6) & 0x3F] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[triple & 0x3F] as char
        } else {
            '='
        });
    }
    out
}

fn load_favicon_data_uri(server_dir: &Path) -> Option<String> {
    let icon_path = server_dir.join("server-icon.png");
    let bytes = std::fs::read(&icon_path).ok()?;
    if bytes.is_empty() || bytes.len() > 256 * 1024 {
        return None;
    }
    Some(format!("data:image/png;base64,{}", encode_base64(&bytes)))
}

fn read_max_players(server_dir: &Path) -> i64 {
    let props_path = server_dir.join("server.properties");
    let Ok(raw) = std::fs::read_to_string(props_path) else {
        return 20;
    };
    parse_java_properties(&raw)
        .get("max-players")
        .and_then(|v| v.trim().parse::<i64>().ok())
        .filter(|&n| n > 0)
        .unwrap_or(20)
}

pub(crate) fn build_sleep_proxy_state(server_dir: &Path, server: &ServerRow, mode: &str) -> SleepProxyStateFile {
    SleepProxyStateFile {
        server_name: server.name.clone(),
        mc_version: server.mc_version.clone(),
        max_players: read_max_players(server_dir),
        state: mode.to_string(),
        sleep_motd: server.sleep_motd.clone(),
        starting_motd: server.starting_motd.clone(),
        favicon: load_favicon_data_uri(server_dir),
    }
}

pub async fn write_sleep_proxy_state(server_dir: &Path, state_doc: &SleepProxyStateFile) -> AppResult<()> {
    tokio::fs::create_dir_all(server_dir).await?;
    let json = serde_json::to_string_pretty(state_doc)
        .map_err(|e| AppError::Internal(format!("sleep state serialize failed: {e}")))?;
    let path = server_dir.join(SLEEP_STATE_FILE_NAME);
    let tmp = server_dir.join(".sleep-proxy.json.tmp");
    tokio::fs::write(&tmp, json.as_bytes()).await?;
    tokio::fs::rename(&tmp, &path).await?;
    Ok(())
}

pub async fn cleanup_sleep_proxy(state: &AppState, server_id: &str, proxy_cid: Option<&str>) {
    if let Some(cid) = proxy_cid
        && !cid.trim().is_empty()
    {
        let _ = state.runtime.remove_container(cid).await;
    }
    let fallback_name = format!("obsidiandeck-sleep-{}", &server_id[..8.min(server_id.len())]);
    let _ = state.runtime.remove_container(&fallback_name).await;

    let server_dir = server_data_dir(&state.config, server_id);
    let _ = tokio::fs::remove_file(server_dir.join(WAKE_REQUEST_FILE_NAME)).await;
    let _ = tokio::fs::remove_file(server_dir.join(SLEEP_STATE_FILE_NAME)).await;

    let _ = sqlx::query(
        "UPDATE servers SET sleep_proxy_container_id = NULL, updated_at = ? WHERE id = ?",
    )
    .bind(Utc::now().to_rfc3339())
    .bind(server_id)
    .execute(&state.db)
    .await;
}

async fn start_proxy_for_server(state: &AppState, server: &mut ServerRow) -> AppResult<()> {
    let server_dir = server_data_dir(&state.config, &server.id);
    let _ = tokio::fs::remove_file(server_dir.join(WAKE_REQUEST_FILE_NAME)).await;

    let state_doc = build_sleep_proxy_state(&server_dir, server, "sleeping");
    write_sleep_proxy_state(&server_dir, &state_doc).await?;

    let host_dir = state
        .config
        .host_data_dir
        .join("servers")
        .join(&server.id)
        .to_string_lossy()
        .into_owned();

    let panel_timezone = crate::settings::load_panel_settings(&state.db, &state.config)
        .await
        .timezone;

    let spec = SleepProxyContainerSpec {
        server_id: server.id.clone(),
        container_name: format!("obsidiandeck-sleep-{}", &server.id[..8.min(server.id.len())]),
        host_data_dir: host_dir,
        host_port: server.port as u16,
        timezone: panel_timezone,
    };

    let proxy_cid = state.runtime.create_and_start_sleep_proxy(&spec).await?;
    server.status = "sleeping".to_string();
    server.sleep_proxy_container_id = Some(proxy_cid.clone());

    sqlx::query(
        "UPDATE servers SET status = 'sleeping', sleep_proxy_container_id = ?, updated_at = ? WHERE id = ?",
    )
    .bind(&proxy_cid)
    .bind(Utc::now().to_rfc3339())
    .bind(&server.id)
    .execute(&state.db)
    .await?;

    Ok(())
}

pub(crate) async fn put_server_to_sleep(
    state: &AppState,
    server: &mut ServerRow,
    reason: &str,
) -> AppResult<()> {
    if matches!(server.status.as_str(), "online" | "starting")
        && let Some(ref cid) = server.container_id
    {
        let _ = state
            .runtime
            .send_command(
                cid,
                "say [ObsidianDeck] No players online - entering Sleep Mode to save RAM and freeze day count.",
            )
            .await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        state.runtime.stop_server(cid).await?;
    }

    cleanup_sleep_proxy(state, &server.id, server.sleep_proxy_container_id.as_deref()).await;
    server.sleep_proxy_container_id = None;

    start_proxy_for_server(state, server).await?;
    info!(server_id = %server.id, name = %server.name, reason = %reason, "server entered sleep mode");
    Ok(())
}

pub async fn wake_sleeping_server(
    state: &AppState,
    server_id: &str,
    triggered_by: &str,
) -> AppResult<()> {
    let select_q = format!("SELECT {SERVER_SELECT_COLS} FROM servers WHERE id = ?");
    let mut server = sqlx::query_as::<_, ServerRow>(&select_q)
        .bind(server_id)
        .fetch_optional(&state.db)
        .await?
        .ok_or_else(|| AppError::NotFound("Minecraft server not found.".to_string()))?;

    if server.status != "sleeping" {
        return Ok(());
    }

    cleanup_sleep_proxy(state, &server.id, server.sleep_proxy_container_id.as_deref()).await;
    server.sleep_proxy_container_id = None;
    server.status = "starting".to_string();
    let _ = sqlx::query("UPDATE servers SET status = 'starting', updated_at = ? WHERE id = ?")
        .bind(Utc::now().to_rfc3339())
        .bind(&server.id)
        .execute(&state.db)
        .await;

    start_server_container(state, &mut server).await?;
    info!(server_id = %server.id, name = %server.name, triggered_by = %triggered_by, "woke sleeping server");

    notify_panel_event(
        state,
        AlertLevel::Success,
        format!("Server Waking Up: {}", server.name),
        format!("Triggered by `{triggered_by}` connecting in Minecraft."),
        vec![
            ("Software", server.software.clone(), true),
            ("MC Version", server.mc_version.clone(), true),
        ],
    );

    Ok(())
}

pub fn spawn_sleep_manager(state: AppState) {
    tokio::spawn(async move {
        reconcile_sleeping_proxies(&state).await;

        let mut ticker = tokio::time::interval(Duration::from_secs(2));
        ticker.tick().await;

        let waking_servers: Arc<Mutex<HashSet<String>>> = Arc::new(Mutex::new(HashSet::new()));
        let mut idle_since: HashMap<String, Instant> = HashMap::new();
        let mut tick_count: u64 = 0;

        loop {
            ticker.tick().await;
            tick_count = tick_count.wrapping_add(1);

            check_wake_requests(&state, &waking_servers, &mut idle_since).await;

            if tick_count % 15 == 0 {
                check_idle_servers(&state, &mut idle_since).await;
            }
        }
    });
}

async fn reconcile_sleeping_proxies(state: &AppState) {
    let select_q = format!("SELECT {SERVER_SELECT_COLS} FROM servers WHERE status = 'sleeping'");
    let Ok(mut sleeping) = sqlx::query_as::<_, ServerRow>(&select_q)
        .fetch_all(&state.db)
        .await
    else {
        return;
    };

    for srv in &mut sleeping {
        let proxy_running = match srv.sleep_proxy_container_id.as_deref() {
            Some(cid) => state
                .runtime
                .inspect_server(cid)
                .await
                .map(|rt| rt.running)
                .unwrap_or(false),
            None => false,
        };
        if !proxy_running
            && let Err(err) = start_proxy_for_server(state, srv).await
        {
            warn!(server_id = %srv.id, error = %err, "failed reconciling sleep proxy on startup");
        }
    }
}

async fn check_wake_requests(
    state: &AppState,
    waking_servers: &Arc<Mutex<HashSet<String>>>,
    idle_since: &mut HashMap<String, Instant>,
) {
    let Ok(rows) = sqlx::query_as::<_, (String,)>("SELECT id FROM servers WHERE status = 'sleeping'")
        .fetch_all(&state.db)
        .await
    else {
        return;
    };

    for (server_id,) in rows {
        let wake_path = server_data_dir(&state.config, &server_id).join(WAKE_REQUEST_FILE_NAME);
        if !wake_path.exists() {
            continue;
        }
        let raw = tokio::fs::read_to_string(&wake_path).await.unwrap_or_default();
        let _ = tokio::fs::remove_file(&wake_path).await;

        let username = serde_json::from_str::<WakeRequestFile>(&raw)
            .map(|w| w.username)
            .unwrap_or_else(|_| "player".to_string());

        {
            let mut guard = waking_servers.lock().expect("waking lock");
            if !guard.insert(server_id.clone()) {
                continue;
            }
        }
        idle_since.remove(&server_id);

        let st = state.clone();
        let lock_ref = Arc::clone(waking_servers);
        let sid = server_id.clone();
        tokio::spawn(async move {
            if let Err(err) = wake_sleeping_server(&st, &sid, &username).await {
                warn!(server_id = %sid, error = %err, "failed waking sleeping server");
            }
            let mut guard = lock_ref.lock().expect("waking lock");
            guard.remove(&sid);
        });
    }
}

async fn check_idle_servers(state: &AppState, idle_since: &mut HashMap<String, Instant>) {
    let select_q = format!(
        "SELECT {SERVER_SELECT_COLS} FROM servers WHERE auto_sleep_enabled = 1 AND status = 'online'"
    );
    let Ok(mut servers) = sqlx::query_as::<_, ServerRow>(&select_q)
        .fetch_all(&state.db)
        .await
    else {
        return;
    };

    let active_ids: HashSet<String> = servers.iter().map(|s| s.id.clone()).collect();
    idle_since.retain(|id, _| active_ids.contains(id));

    for srv in &mut servers {
        let server_dir = server_data_dir(&state.config, &srv.id);
        let online_players = detect_online_players(&server_dir, true).await;
        if !online_players.is_empty() {
            idle_since.remove(&srv.id);
            continue;
        }

        let started_idle = *idle_since.entry(srv.id.clone()).or_insert_with(Instant::now);
        let threshold = Duration::from_secs((srv.auto_sleep_idle_minutes.max(5) as u64) * 60);
        if started_idle.elapsed() < threshold {
            continue;
        }

        // Safety check via live `list` command before shutting down
        if let Some(ref cid) = srv.container_id {
            let _ = state.runtime.send_command(cid, "list").await;
            tokio::time::sleep(Duration::from_millis(1500)).await;
            if let Ok(recent) = state.runtime.fetch_recent_logs(cid, 25).await
                && let Some(players) = parse_list_command_output(&recent)
                && !players.is_empty()
            {
                idle_since.remove(&srv.id);
                continue;
            }
        }

        let idle_mins = srv.auto_sleep_idle_minutes;
        match put_server_to_sleep(state, srv, "idle timeout").await {
            Ok(()) => {
                idle_since.remove(&srv.id);
                notify_panel_event(
                    state,
                    AlertLevel::Info,
                    format!("Server Entered Sleep Mode: {}", srv.name),
                    format!(
                        "No players online for {idle_mins} minutes. Container stopped; sleep proxy is listening."
                    ),
                    vec![("Port", srv.port.to_string(), true)],
                );
            }
            Err(err) => {
                warn!(server_id = %srv.id, error = %err, "auto-sleep transition failed");
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Standalone Minecraft Java Edition SLP + Login Wake Proxy CLI
// ---------------------------------------------------------------------------

pub async fn run_sleep_proxy_cli(args: &[String]) -> Result<(), String> {
    let mut listen_addr = "0.0.0.0:25565".to_string();
    let mut state_file = PathBuf::from("/data/.sleep-proxy.json");
    let mut wake_file = PathBuf::from("/data/.wake-request");

    let mut idx = 0;
    while idx < args.len() {
        match args[idx].as_str() {
            "--listen" => {
                idx += 1;
                listen_addr = args
                    .get(idx)
                    .ok_or("--listen requires an address")?
                    .to_string();
            }
            "--state-file" => {
                idx += 1;
                state_file = PathBuf::from(args.get(idx).ok_or("--state-file requires a path")?);
            }
            "--wake-file" => {
                idx += 1;
                wake_file = PathBuf::from(args.get(idx).ok_or("--wake-file requires a path")?);
            }
            other => return Err(format!("Unknown sleep-proxy flag '{other}'")),
        }
        idx += 1;
    }

    let listener = TcpListener::bind(&listen_addr)
        .await
        .map_err(|e| format!("failed to bind sleep-proxy on {listen_addr}: {e}"))?;
    eprintln!("[ObsidianDeck SleepProxy] Listening on {listen_addr}");
    run_sleep_proxy_listener(listener, state_file, wake_file)
        .await
        .map_err(|e| format!("sleep-proxy listener error: {e}"))
}

pub async fn run_sleep_proxy_listener(
    listener: TcpListener,
    state_file: PathBuf,
    wake_file: PathBuf,
) -> io::Result<()> {
    loop {
        let (stream, _) = listener.accept().await?;
        let st_path = state_file.clone();
        let wk_path = wake_file.clone();
        tokio::spawn(async move {
            let _ = handle_sleep_proxy_conn(stream, &st_path, &wk_path).await;
        });
    }
}

fn read_varint_slice(buf: &[u8]) -> Option<(i32, usize)> {
    let mut num_read = 0usize;
    let mut result = 0i32;
    for &byte in buf.iter().take(5) {
        let val = (byte & 0b0111_1111) as i32;
        result |= val << (7 * num_read);
        num_read += 1;
        if (byte & 0b1000_0000) == 0 {
            return Some((result, num_read));
        }
    }
    None
}

fn write_varint(value: i32, out: &mut Vec<u8>) {
    let mut val = value as u32;
    loop {
        if (val & !0x7F) == 0 {
            out.push(val as u8);
            return;
        }
        out.push(((val & 0x7F) | 0x80) as u8);
        val >>= 7;
    }
}

fn read_mc_string(buf: &[u8]) -> Option<(String, usize)> {
    let (len, prefix_len) = read_varint_slice(buf)?;
    if len < 0 {
        return None;
    }
    let len = len as usize;
    let end = prefix_len.checked_add(len)?;
    let slice = buf.get(prefix_len..end)?;
    let s = String::from_utf8_lossy(slice).into_owned();
    Some((s, end))
}

fn encode_mc_packet(packet_id: i32, payload: &[u8]) -> Vec<u8> {
    let mut body = Vec::with_capacity(5 + payload.len());
    write_varint(packet_id, &mut body);
    body.extend_from_slice(payload);

    let mut packet = Vec::with_capacity(5 + body.len());
    write_varint(body.len() as i32, &mut packet);
    packet.extend_from_slice(&body);
    packet
}

async fn read_varint_stream(stream: &mut TcpStream) -> io::Result<i32> {
    let mut num_read = 0usize;
    let mut result = 0i32;
    loop {
        let mut byte = [0u8; 1];
        stream.read_exact(&mut byte).await?;
        let val = (byte[0] & 0b0111_1111) as i32;
        result |= val << (7 * num_read);
        num_read += 1;
        if num_read > 5 {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "VarInt too big"));
        }
        if (byte[0] & 0b1000_0000) == 0 {
            return Ok(result);
        }
    }
}

async fn read_mc_packet(stream: &mut TcpStream) -> io::Result<(i32, Vec<u8>)> {
    let length = read_varint_stream(stream).await?;
    if !(1..=1_048_576).contains(&length) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Invalid MC packet length",
        ));
    }
    let mut buf = vec![0u8; length as usize];
    stream.read_exact(&mut buf).await?;
    let (packet_id, id_len) = read_varint_slice(&buf)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "Invalid packet id"))?;
    Ok((packet_id, buf[id_len..].to_vec()))
}

fn load_proxy_state_from_disk(state_file: &Path) -> SleepProxyStateFile {
    if let Ok(raw) = std::fs::read_to_string(state_file)
        && let Ok(parsed) = serde_json::from_str::<SleepProxyStateFile>(&raw)
    {
        return parsed;
    }
    SleepProxyStateFile {
        server_name: "Minecraft Server".to_string(),
        mc_version: "Sleeping".to_string(),
        max_players: 20,
        state: "sleeping".to_string(),
        sleep_motd: "§e§lServer Sleeping\n§7Click to start the server!".to_string(),
        starting_motd: "§b§lServer Starting...\n§7Please wait a moment and reconnect!".to_string(),
        favicon: None,
    }
}

fn build_slp_json(state_doc: &SleepProxyStateFile, client_protocol: i32) -> String {
    let is_starting = state_doc.state == "starting";
    let motd = if is_starting {
        &state_doc.starting_motd
    } else {
        &state_doc.sleep_motd
    };
    let version_name = if is_starting {
        "Starting..."
    } else {
        "Sleeping"
    };
    let sample_msg = if is_starting {
        "Server is starting up..."
    } else {
        "Click to start the server!"
    };

    let mut root = serde_json::json!({
        "version": {
            "name": version_name,
            "protocol": if client_protocol > 0 { client_protocol } else { DEFAULT_PROTOCOL_VERSION }
        },
        "players": {
            "max": state_doc.max_players.max(1),
            "online": 0,
            "sample": [
                {
                    "name": sample_msg,
                    "id": "00000000-0000-0000-0000-000000000000"
                }
            ]
        },
        "description": {
            "text": motd
        }
    });

    if let Some(ref fav) = state_doc.favicon
        && let Some(obj) = root.as_object_mut()
    {
        obj.insert("favicon".to_string(), serde_json::Value::String(fav.clone()));
    }
    root.to_string()
}

async fn handle_sleep_proxy_conn(
    mut stream: TcpStream,
    state_file: &Path,
    wake_file: &Path,
) -> io::Result<()> {
    // Peek first byte to gracefully ignore legacy pre-1.7 0xFE pings
    let mut peek = [0u8; 1];
    let n = tokio::time::timeout(Duration::from_secs(5), stream.peek(&mut peek))
        .await
        .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "handshake timeout"))??;
    if n == 0 || peek[0] == 0xFE {
        return Ok(());
    }

    let (hs_id, hs_payload) = tokio::time::timeout(Duration::from_secs(5), read_mc_packet(&mut stream))
        .await
        .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "handshake read timeout"))??;
    if hs_id != 0x00 {
        return Ok(());
    }

    let (client_protocol, off1) = read_varint_slice(&hs_payload)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "bad protocol"))?;
    let (_host, off2) = read_mc_string(&hs_payload[off1..])
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "bad server addr"))?;
    let port_start = off1 + off2;
    let next_state_start = port_start + 2;
    if hs_payload.len() <= next_state_start {
        return Ok(());
    }
    let (next_state, _) = read_varint_slice(&hs_payload[next_state_start..])
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "bad next_state"))?;

    match next_state {
        // Status (Server List Ping)
        1 => {
            let (req_id, _) =
                tokio::time::timeout(Duration::from_secs(3), read_mc_packet(&mut stream))
                    .await
                    .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "status req timeout"))??;
            if req_id != 0x00 {
                return Ok(());
            }

            let st = load_proxy_state_from_disk(state_file);
            let json_str = build_slp_json(&st, client_protocol);
            let mut resp_payload = Vec::new();
            write_varint(json_str.len() as i32, &mut resp_payload);
            resp_payload.extend_from_slice(json_str.as_bytes());
            stream.write_all(&encode_mc_packet(0x00, &resp_payload)).await?;
            stream.flush().await?;

            if let Ok(Ok((ping_id, ping_payload))) =
                tokio::time::timeout(Duration::from_secs(2), read_mc_packet(&mut stream)).await
                && ping_id == 0x01
                && ping_payload.len() == 8
            {
                stream.write_all(&encode_mc_packet(0x01, &ping_payload)).await?;
                stream.flush().await?;
            }
        }
        // Login (or Transfer = 3) -> Wake the server and show starting MOTD disconnect screen
        2 | 3 => {
            let mut username = "Player".to_string();
            if let Ok(Ok((login_id, login_payload))) =
                tokio::time::timeout(Duration::from_secs(3), read_mc_packet(&mut stream)).await
                && login_id == 0x00
                && let Some((parsed_name, _)) = read_mc_string(&login_payload)
                && !parsed_name.trim().is_empty()
            {
                username = parsed_name.trim().to_string();
            }

            let mut st = load_proxy_state_from_disk(state_file);
            st.state = "starting".to_string();
            if let Ok(st_json) = serde_json::to_string_pretty(&st) {
                let st_tmp = state_file.with_extension("json.tmp");
                let _ = tokio::fs::write(&st_tmp, st_json.as_bytes()).await;
                let _ = tokio::fs::rename(&st_tmp, state_file).await;
            }

            let wake_doc = WakeRequestFile {
                username,
                requested_at: Utc::now().to_rfc3339(),
            };
            if let Ok(wake_json) = serde_json::to_string(&wake_doc) {
                let wake_tmp = wake_file.with_extension("tmp");
                let _ = tokio::fs::write(&wake_tmp, wake_json.as_bytes()).await;
                let _ = tokio::fs::rename(&wake_tmp, wake_file).await;
            }

            let disconnect_json = serde_json::json!({ "text": st.starting_motd }).to_string();
            let mut disc_payload = Vec::new();
            write_varint(disconnect_json.len() as i32, &mut disc_payload);
            disc_payload.extend_from_slice(disconnect_json.as_bytes());
            stream.write_all(&encode_mc_packet(0x00, &disc_payload)).await?;
            stream.flush().await?;
        }
        _ => {}
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    fn build_handshake(proto: i32, host: &str, port: u16, next_state: i32) -> Vec<u8> {
        let mut p = Vec::new();
        write_varint(proto, &mut p);
        write_varint(host.len() as i32, &mut p);
        p.extend_from_slice(host.as_bytes());
        p.extend_from_slice(&port.to_be_bytes());
        write_varint(next_state, &mut p);
        encode_mc_packet(0x00, &p)
    }

    #[tokio::test]
    async fn sleep_proxy_handles_slp_ping_and_login_wake() {
        let root = std::env::temp_dir().join(format!("od_sleep_proxy_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let state_file = root.join(".sleep-proxy.json");
        let wake_file = root.join(".wake-request");

        let state_doc = SleepProxyStateFile {
            server_name: "DeceasedCraft".to_string(),
            mc_version: "1.20.1".to_string(),
            max_players: 20,
            state: "sleeping".to_string(),
            sleep_motd: "§e§lServer Sleeping\n§7Click to start!".to_string(),
            starting_motd: "§b§lStarting...\n§7Reconnect in 30s!".to_string(),
            favicon: None,
        };
        std::fs::write(&state_file, serde_json::to_string(&state_doc).unwrap()).unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let st_clone = state_file.clone();
        let wk_clone = wake_file.clone();
        let server_task = tokio::spawn(async move {
            let _ = run_sleep_proxy_listener(listener, st_clone, wk_clone).await;
        });

        // 1. SLP Status Ping returns Sleeping MOTD and echoes Pong
        {
            let mut client = TcpStream::connect(addr).await.unwrap();
            client
                .write_all(&build_handshake(763, "localhost", 25565, 1))
                .await
                .unwrap();
            client.write_all(&encode_mc_packet(0x00, &[])).await.unwrap();

            let (id, payload) = read_mc_packet(&mut client).await.unwrap();
            assert_eq!(id, 0x00);
            let (json_str, _) = read_mc_string(&payload).unwrap();
            let parsed: serde_json::Value = serde_json::from_str(&json_str).unwrap();
            assert_eq!(parsed["version"]["name"], "Sleeping");
            assert_eq!(parsed["version"]["protocol"], 763);
            assert_eq!(
                parsed["description"]["text"],
                "§e§lServer Sleeping\n§7Click to start!"
            );

            let ping_bytes = 123456789i64.to_be_bytes();
            client
                .write_all(&encode_mc_packet(0x01, &ping_bytes))
                .await
                .unwrap();
            let (pong_id, pong_payload) = read_mc_packet(&mut client).await.unwrap();
            assert_eq!(pong_id, 0x01);
            assert_eq!(pong_payload, ping_bytes);
        }

        // 2. Login Start writes .wake-request and flips state to "starting"
        {
            let mut client = TcpStream::connect(addr).await.unwrap();
            client
                .write_all(&build_handshake(763, "localhost", 25565, 2))
                .await
                .unwrap();
            let mut login_payload = Vec::new();
            let name = "NekoMorie";
            write_varint(name.len() as i32, &mut login_payload);
            login_payload.extend_from_slice(name.as_bytes());
            client
                .write_all(&encode_mc_packet(0x00, &login_payload))
                .await
                .unwrap();

            let (disc_id, disc_payload) = read_mc_packet(&mut client).await.unwrap();
            assert_eq!(disc_id, 0x00);
            let (disc_json, _) = read_mc_string(&disc_payload).unwrap();
            assert!(disc_json.contains("Starting..."));
        }

        assert!(wake_file.exists());
        let wake_parsed: WakeRequestFile =
            serde_json::from_str(&std::fs::read_to_string(&wake_file).unwrap()).unwrap();
        assert_eq!(wake_parsed.username, "NekoMorie");

        // 3. Subsequent SLP Status Ping now shows "Starting..." MOTD
        {
            let mut client = TcpStream::connect(addr).await.unwrap();
            client
                .write_all(&build_handshake(763, "localhost", 25565, 1))
                .await
                .unwrap();
            client.write_all(&encode_mc_packet(0x00, &[])).await.unwrap();

            let (id, payload) = read_mc_packet(&mut client).await.unwrap();
            assert_eq!(id, 0x00);
            let (json_str, _) = read_mc_string(&payload).unwrap();
            let parsed: serde_json::Value = serde_json::from_str(&json_str).unwrap();
            assert_eq!(parsed["version"]["name"], "Starting...");
            assert_eq!(
                parsed["description"]["text"],
                "§b§lStarting...\n§7Reconnect in 30s!"
            );
        }

        server_task.abort();
        let _ = std::fs::remove_dir_all(&root);
    }
}
