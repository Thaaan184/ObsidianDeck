# ObsidianDeck

ObsidianDeck is a lightweight, single-host Minecraft Java Edition server control panel written in Rust and React. It runs as a single Docker container with an embedded SQLite database and manages isolated Minecraft server containers directly through the host Docker socket.

## Why ObsidianDeck
Most self-hosted panels either require heavy multi-container stacks (PHP, Redis, MySQL, Nginx, plus a separate daemon) or lack native Minecraft tooling out of the box. ObsidianDeck packs the control plane, web UI, authentication, and container orchestration into one Rust binary using minimal RAM.

## Key Capabilities (Design & Roadmap)
- **Single-container control plane:** Rust (`axum`, `tokio`, `bollard`, `sqlx` SQLite WAL) serving an embedded React 19 UI (`rust-embed`).
- **Role-based access control:** Single immutable `Owner` account, configurable `Sub-Admin` global capabilities, and granular per-server `Sub-User` permissions, protected by Argon2id password hashing, HttpOnly cookie sessions, TOTP 2FA with recovery codes, CSRF guards, and login rate limiting.
- **Docker-native isolation (Milestone 2+):** Auto-selected `eclipse-temurin` Java 8/17/21 runtimes, automatic container RAM headroom to prevent silent Linux OOM kills, and virtualized ANSI WebSocket console.
- **Minecraft ecosystem integration (Milestone 3+):** Unified content browser for Modrinth, Hangar, CurseForge, and Spiget, 1-click GeyserMC + Floodgate crossplay, `.mrpack` server-side mod filtering, visual `server.properties` editor, `zstd` backups, Crash Analyzer, `russh-sftp`, and Auto-Sleep TCP proxy.

## Quick Start (Docker Compose)

1. Clone the repository on your Linux host:
   ```bash
   git clone https://github.com/Thaaan184/ObsidianDeck.git
   cd ObsidianDeck
   ```
2. Run the setup helper (or configure `.env` manually from `.env.example`):
   ```bash
   chmod +x install.sh
   ./install.sh
   ```
3. Initialize your single root Owner account directly from the host shell (public web registration is disabled):
   ```bash
   docker exec -it obsidiandeck obsidiandeck-server create-owner --username admin --password "YourStrongPassword"
   ```
4. Open `http://<your-server-ip>:8080` in a browser and sign in.

### Manual `.env` Configuration
```bash
cp .env.example .env
# Set DOCKER_GID to the host's docker socket group ID:
# stat -c '%g' /var/run/docker.sock
# Set HOST_DATA_DIR to the absolute path of ./data on the host:
# mkdir -p ./data && pwd
docker compose up -d --build
```

## Development Setup

### Prerequisites
- Rust toolchain (`cargo`, `rustc`)
- Node.js 22+ and `npm`

### Build & Run Locally
```bash
# 1. Build frontend assets (embedded by rust-embed at compile time)
cd frontend
npm ci
npm run build
cd ..

# 2. Run Rust unit & integration tests
cargo test --workspace

# 3. Start backend in local mock-runtime mode (when Docker is not installed locally)
ALLOW_MOCK_RUNTIME=true cargo run -p obsidiandeck-server
```

For frontend hot-reload during development, run `npm run dev` inside `frontend/` alongside `ALLOW_MOCK_RUNTIME=true cargo run -p obsidiandeck-server`. Vite proxies `/api` requests to `http://127.0.0.1:8080`.

## Project Documentation
- [Product Definition](PRODUCT.md)
- [Design System](DESIGN.md)
- [Architecture Specification](docs/superpowers/specs/2026-12-06-obsidiandeck-design.md)
- [Milestone 1 Plan](docs/superpowers/plans/2026-12-06-obsidiandeck-m1-foundation.md)
