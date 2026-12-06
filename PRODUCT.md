# ObsidianDeck Product Definition

## Vision
ObsidianDeck is a lightweight, single-host Minecraft Java Edition control panel built in Rust and React. It manages multiple isolated Minecraft servers and modpacks on a single VPS using Docker containers, with zero external database containers and direct integration with Minecraft mod and plugin registries.

## Target User & Deployment Scene
- **Primary user:** Self-hosters and community server admins running multiple Minecraft Java instances or modpacks on a single Linux VPS or homelab host (for example via Tailscale or reverse proxy).
- **Scale:** Single host, multiple isolated Minecraft Docker containers (either running concurrently on separate ports or swapped on demand with optional Auto-Sleep).
- **Installation floor:** One Docker Compose file or one-line shell installer, running as a single non-root container mounted to `/var/run/docker.sock` and `${HOST_DATA_DIR}`.

## Core Non-Goals
- Multi-node clustering across separate VPS machines (single-host control plane only).
- Commercial hosting billing, invoicing, or WHMCS integrations.
- Generic non-Minecraft game egg marketplaces.

## 6-Milestone Roadmap
1. **Milestone 1 (Foundation, Auth/RBAC & Shell):** Rust Axum backend + SQLite WAL + Argon2id/TOTP 2FA/CSRF + Owner/Sub-Admin/Sub-User RBAC + Bollard Docker & host telemetry + ObsidianDeck React 19 UI embedded via `rust-embed` + GitHub & VPS live deployment.
2. **Milestone 2 (Container Engine, Server Wizard & Live Console):** `DockerRuntime` container lifecycle (`create`, `start`, `stop`, `restart`, `kill`, `remove`), Server Creation Wizard (Vanilla, Paper, Purpur, Folia, Fabric, Quilt, NeoForge, Forge, Velocity), auto Java version selection (`eclipse-temurin:{8,17,21}-jre-noble`), Aikar/Generational ZGC presets, automatic Docker OOM headroom (`Xmx + 20%`, min `+512 MB`), virtualized ANSI WebSocket console, and real-time CPU/RAM/Disk/TPS telemetry.
3. **Milestone 3 (Unified Content Hub & Crossplay):** Native browser and 1-click installer for Modrinth, Hangar, CurseForge (optional API key), Spiget, 1-click GeyserMC + Floodgate crossplay, automatic dependency resolution, `.mrpack`/`.zip` importer (server-side filter + root picker), and `.jar` / `.jar.disabled` toggle.
4. **Milestone 4 (File Manager, Visual Config Editor & Players):** Tree File Manager with upload/archive extract, structured `server.properties` editor with live MOTD preview, CodeMirror 6 editor for YAML/TOML/JSON, and visual Player Manager (skins, OP, Kick, Ban, Whitelist via SLP/RCON).
5. **Milestone 5 (Backups, Crash Analyzer & Alerts):** Streaming `zstd` backup scheduler (local + S3), 1-click restore, Crash Analyzer (OOMKill exit detection, Java mismatch, missing dependencies) with 1-click `mclo.gs` upload, and Discord Webhook notifications.
6. **Milestone 6 (Auto-Sleep Proxy & Built-in SFTP):** Rust TCP scale-to-zero proxy (Lazymc-style wake-on-join), built-in `russh-sftp` server authenticated directly against SQLite RBAC, and full end-to-end hardening.
