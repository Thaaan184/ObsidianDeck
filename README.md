# ObsidianDeck

ObsidianDeck is a lightweight, single-host Minecraft Java Edition control panel written in **Rust** and **React**. It runs as a single Docker container with an embedded SQLite database (`WAL` mode) and orchestrates isolated Minecraft server containers directly over the host Docker socket.

## Why ObsidianDeck

Traditional game panels often require multi-container stacks (PHP, Redis, MySQL, Nginx, plus a separate daemon) or lack Minecraft-specific workflows out of the box. ObsidianDeck packs the control plane, web UI, authentication, backup scheduler, sleep proxy, and Docker orchestration into one compact Rust binary with minimal memory overhead.

## Features

- **Single-Container Control Plane:** Rust (`axum`, `tokio`, `bollard`, `sqlx` SQLite) serving an embedded React 19 + TypeScript + Tailwind CSS UI via `rust-embed`.
- **Docker-Native Minecraft Orchestration:**
  - Supports **Vanilla, Paper, Purpur, Folia, Fabric, Quilt, NeoForge, Forge,** and **Velocity**.
  - Automatic Java runtime selection (`eclipse-temurin` Java 8 / 17 / 21), Aikar / Generational ZGC / Minimal JVM presets, and automatic container RAM headroom (`Xmx + 20%`, minimum `+512 MB`) to avoid silent OOM kills.
  - Real-time CPU, memory, and network telemetry alongside a virtualized ANSI WebSocket console.
- **Security, RBAC & Owner Stealth Mode:**
  - Single immutable `Owner` account, configurable `Sub-Admin` global permissions, and granular per-server `Sub-User` permissions.
  - Argon2id password hashing, `HttpOnly` session cookies with configurable idle timeout, TOTP 2FA with single-use recovery codes, CSRF header checks, and login rate limiting.
  - **Owner Always-Silent Mode:** Owner terminal commands and admin actions are automatically hidden from non-Owners across Audit Logs, Live Console streams, `logs/` files (including `.log.gz`), Crash Analyzer / `mclo.gs` previews, Discord alerts, offline ban metadata, and in-game console broadcasts (`broadcast-console-to-ops=false`).
- **Unified Content Hub & Crossplay:**
  - Built-in browser and 1-click installer for **Modrinth**, **Hangar**, **CurseForge** (optional API key), and **Spiget**.
  - 1-click **GeyserMC + Floodgate** Bedrock crossplay setup, `.mrpack` / `.zip` modpack importer with client-only filtering, and `.jar` / `.jar.disabled` toggling.
- **Files, Configs, Worlds & Players:**
  - File Manager with directory browsing, upload, `.zip` extraction, download, and CodeMirror 6 text/YAML/TOML/JSON editing.
  - Visual `server.properties` editor, World Reset / Seed / Zip Upload manager, and live/offline Player Manager (OP, Kick, Ban, Whitelist).
- **Backups, Crash Diagnostics, Sleep & Alerts:**
  - Streaming `zstd` backups with local or S3-compatible storage and scheduled daily backups in your configured IANA timezone.
  - **Auto-Sleep TCP Proxy:** Scale-to-zero Rust TCP proxy that shows a custom sleep MOTD and wakes the Minecraft container automatically on player join.
  - **Crash Analyzer:** Detects OOM kills, Java mismatches, port conflicts, and broken dependencies with 1-click sanitized `mclo.gs` sharing.
  - **Discord Webhook Alerts** & **Dynamic Public Endpoints** (global or per-server Java/Bedrock addresses for Cloudflare Tunnel / Playit.gg).

## Quick Start (Docker Compose)

1. Clone the repository on your Linux host:
   ```bash
   git clone https://github.com/Thaaan184/ObsidianDeck.git
   cd ObsidianDeck
   ```

2. Run the setup helper (auto-detects `PUID`, `DOCKER_GID`, and `HOST_DATA_DIR`, then builds and starts the container):
   ```bash
   chmod +x install.sh
   ./install.sh
   ```

3. Create your single root `Owner` account from the host shell (public web registration is disabled):
   ```bash
   docker exec -it obsidiandeck obsidiandeck-server create-owner --username Huthaaan --password "YourStrongPassword"
   ```

4. Open `http://<your-server-ip>:8080` in a browser and sign in.

### Manual `.env` Configuration

Copy `.env.example` to `.env` and adjust as needed before running `docker compose up -d --build`:

| Variable | Default | Description |
|---|---|---|
| `PUID` | `1000` | Host user ID owning `./data` |
| `PGID` | `1000` | Group ID used inside spawned Minecraft containers |
| `DOCKER_GID` | `118` | Host `/var/run/docker.sock` GID (`stat -c '%g' /var/run/docker.sock`) |
| `PANEL_PORT` | `8080` | Exposed host HTTP port for the web UI & API |
| `HOST_DATA_DIR` | `./data` | Absolute host path mounted to `/data` (used for child server bind mounts) |
| `TZ` | `Asia/Jakarta` | Default IANA timezone for logs and daily backup schedules |
| `COOKIE_SECURE` | `false` | Set `true` when serving behind an HTTPS reverse proxy |
| `SESSION_IDLE_TIMEOUT_MINUTES` | `30` | Session inactivity timeout (`5`–`1440` minutes) |
| `PUBLIC_PANEL_URL` | *(empty)* | Optional public panel URL (e.g. Cloudflare Tunnel) |
| `PUBLIC_JAVA_ADDRESS` | *(empty)* | Optional global Java server public address |
| `PUBLIC_BEDROCK_ADDRESS` | *(empty)* | Optional global Bedrock public address |
| `ALLOW_MOCK_RUNTIME` | `false` | Set `true` for local development without Docker |
| `RUST_LOG` | `obsidiandeck_server=info,tower_http=info` | Tracing log filter |

## Development Setup

### Prerequisites
- Rust toolchain (`cargo`, `rustc`)
- Node.js 22+ and `npm`

### Build & Run Locally

```bash
# 1. Build frontend assets (embedded into the Rust binary via rust-embed)
cd frontend
npm ci
npm run build
cd ..

# 2. Run Rust unit & integration tests
cargo test --workspace

# 3. Start backend in local mock-runtime mode (no Docker daemon required)
ALLOW_MOCK_RUNTIME=true cargo run -p obsidiandeck-server
```

For frontend hot-reload during development, run `npm run dev` inside `frontend/` alongside `ALLOW_MOCK_RUNTIME=true cargo run -p obsidiandeck-server`. Vite proxies `/api` requests to `http://127.0.0.1:8080`.

## Project Structure

```text
.
├── crates/server/          # Axum API, RBAC, SQLite migrations, Docker/Mock runtime, stealth & MC tooling
│   ├── migrations/         # SQLite schema migrations (sqlx)
│   └── tests/              # Integration tests (auth/RBAC, server lifecycle, owner stealth)
├── frontend/               # React 19 + TypeScript + Vite + Tailwind CSS UI
├── docs/superpowers/       # Architecture & feature design specs
├── Dockerfile              # Multi-stage Node + Rust release build
├── docker-compose.yml      # Single-container deployment definition
└── install.sh              # Linux host bootstrap script
```

## Documentation

- [Product Definition](PRODUCT.md)
- [Design System](DESIGN.md)
- [Architecture Specification](docs/superpowers/specs/2026-12-06-obsidiandeck-design.md)
- [Owner Silent Mode Design](docs/superpowers/specs/2026-12-11-owner-silent-mode-design.md)
- [Milestone 1 Plan](docs/superpowers/plans/2026-12-06-obsidiandeck-m1-foundation.md)
