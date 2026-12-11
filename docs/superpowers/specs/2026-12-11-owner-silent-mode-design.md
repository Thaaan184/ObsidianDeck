# Owner Always-Silent Mode Design

**Date:** 2026-12-11  
**Status:** Approved for execution (Approach A)  
**Scope:** ObsidianDeck Control Plane (`crates/server`)

## 1. Intent & Goals

Ensure every administrative action and terminal command performed by the `Owner` role (`Huthaaan`) is completely hidden from `SubAdmin` and `SubUser` accounts across all panel surfaces and in-game Minecraft operator feedback, while preserving full visibility for the `Owner`.

### Goals
- **Always-On Stealth for `Role::Owner`:** No toggle required; all Owner actions are automatically silent to non-Owners.
- **Role-Scoped Audit Logs:** Owner actions (including Owner terminal commands) continue to be recorded in `audit_logs` for the Owner, but `GET /api/v1/system/audit` filters out all Owner-authored entries for non-Owners.
- **Silent Discord Alerts:** Manual Owner actions (power control, backup restore, world reset/upload) skip `notify_panel_event` Discord webhook alerts. System-triggered alerts (unexpected crash/OOM, auto-sleep, wake-on-join, scheduled backup failure) continue firing normally.
- **Smart Per-Command Log Filtering:** Non-Owners never see Owner terminal command echoes or outputs in:
  - Live Console WebSocket (`GET /api/v1/servers/{id}/ws`, both `tail: 250` backlog and live streaming)
  - Crash Analyzer (`GET /api/v1/servers/{id}/crash` and `POST /api/v1/servers/{id}/crash/share` mclo.gs upload)
  - File Manager log reads & downloads (`GET /api/v1/servers/{id}/files/read` and `/download` for `logs/...` including `.log` and `.log.gz`)
- **In-Game OP Silence & Metadata Anonymization:**
  - Auto-set `broadcast-console-to-ops=false` in `server.properties` on server provisioning and container start (without locking `server.properties`).
  - Offline ban entries created by Owner record `"source": "Server"` instead of the Owner's username.

### Non-Goals
- Hiding physical game-state artifacts outside log/audit channels (e.g. a banned player appearing in `banned-players.json` or an item existing in a player's inventory).
- Modifying Minecraft server JARs or requiring custom Bukkit/Paper plugins.

## 2. Approaches Considered

1. **Approach A (Selected) — Persistent Stealth-Window Correlation + Role-Scoped Filtering:**  
   Record Owner terminal/player commands in SQLite (`stealth_commands`) + in-memory cache immediately before container dispatch, filter log streams/files/crash previews on read for non-Owners, filter `audit_logs` on read for non-Owners, suppress Owner Discord alerts, and enforce `broadcast-console-to-ops=false` on provision/start. Preserves untouched disk logs for Owner, works across all MC server software, and survives panel restarts.
2. **Approach B — Disk Log Scrubbing + RCON Side-Channel:**  
   Rejected because mutating `logs/latest.log` while Log4j2 holds open handles risks log corruption/rotation races and strips logs from the Owner as well.
3. **Approach C — Dynamic `gamerule sendCommandFeedback` Toggle per Command:**  
   Rejected because toggling the gamerule via stdin itself broadcasts `[Server: Gamerule ...]` to online OPs and races with Sub-Admin in-game commands.

## 3. Architecture Summary

- **Migration `20261211000001_owner_stealth.sql`:** Adds `stealth_commands (id, server_id, actor_user_id, command, issued_at)` indexed on `(server_id, issued_at DESC)`.
- **Module `crates/server/src/stealth.rs`:**
  - `StealthTracker` (in `AppState`) caching recent per-server stealth command windows in memory, hydrated from SQLite and updated synchronously *before* `runtime.send_command(...)`.
  - `sanitize_log_line_stream` / `filter_log_lines_for_role` implementing hybrid timestamp-window (`[-1s, +3s]`) + command-target/admin-response correlation while preserving normal player join/leave/chat/chunk-save lines (and hiding `lost connection: Kicked/Banned` for targeted `kick`/`ban` stealth commands, plus multi-line continuations).
  - Gzip-aware log sanitizer for `.log.gz` downloads under `logs/`.
- **Integration Points:**
  - `routes/servers.rs`: `send_server_command`, `handle_console_ws`, `power_server`, `start_server_container`
  - `routes/players.rs`: `player_action` (live command tracking + offline ban `"Server"` source)
  - `routes/system.rs`: `list_audit_logs`
  - `routes/files.rs`: `read_text_file`, `download_file`
  - `routes/crash.rs`: `analyze_crash`, `share_crash_to_mclogs`
  - `routes/backups.rs` & `routes/world.rs`: suppress `notify_panel_event` for `Role::Owner`
  - `minecraft/provisioner.rs`: include `broadcast-console-to-ops=false` in initial `server.properties`
