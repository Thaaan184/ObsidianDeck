# ObsidianDeck Architecture & Design Specification

## 1. System Architecture
ObsidianDeck compiles to a single statically served Rust binary (`obsidiandeck-server`) that bundles the compiled React 19 SPA via `rust-embed`. In production, a single lightweight Docker container communicates with the host Docker Engine over `/var/run/docker.sock` using `bollard`.

### Core Components
1. **HTTP/WebSocket Control Plane (`axum` + `tokio`):** Serves REST endpoints under `/api/v1/*`, WebSocket streams for console/telemetry (M2+), and embedded static frontend assets with SPA fallback.
2. **Embedded Database (`SQLite` WAL via `sqlx`):** Zero external DB dependencies. Stores users, sessions, RBAC policies, server definitions, installed mods/plugins, scheduled backups, audit logs, and cached API metadata.
3. **Container Runtime Abstraction (`ContainerRuntime` trait):**
   - `DockerRuntime`: Uses `bollard` for host Docker Engine inspection, container lifecycle, stats, and `OOMKilled` detection.
   - `MockRuntime`: Deterministic in-memory runtime for local unit/integration tests when no Docker daemon is available.
4. **Docker-out-of-Docker Volume Mapping (`HOST_DATA_DIR`):**
   - Panel container writes server files into `/data/servers/<server-id>`.
   - When spawning child Minecraft containers via host `/var/run/docker.sock`, bind mounts point to `${HOST_DATA_DIR}/servers/<server-id>:/data` on the host so child containers always mount valid host paths.

## 2. Minecraft Runtime Safety Rules (M2+)
- **OOM Headroom Calculation:** Container memory limit equals `memory_mb + max(512, ceil(memory_mb * 0.20))` so JVM Metaspace, thread stacks, and Netty off-heap buffers do not trigger silent Linux OOM kills.
- **Java Runtime Selection:** Default `eclipse-temurin` glibc-based slim images (`jre-noble`): Java 8 for MC <= 1.16.5, Java 17 for MC 1.17 to 1.20.4, Java 21 for MC >= 1.20.5, with manual override allowed.
- **Registry Sources:** Mojang Piston Meta, PaperMC API, Purpur API, Fabric/Quilt Meta, NeoForge/Forge Maven, Modrinth v2, Hangar, CurseForge (optional key), Spiget, GeyserMC/Floodgate.

## 3. Security & RBAC Design
- **Password Hashing:** `Argon2id` (`argon2` crate) with random 16-byte CSPRNG salt per password. Minimum password length: 10 characters.
- **Session Tokens:** 32-byte CSPRNG token stored as `SHA-256` hex digest in `sessions`, delivered via `HttpOnly; SameSite=Lax; Path=/` cookie (`obsidiandeck_session`). `Secure` flag controlled by `COOKIE_SECURE=true` or `X-Forwarded-Proto: https`.
- **Two-Factor Authentication:** RFC 6238 TOTP (`totp-rs`) with issuer `ObsidianDeck`, QR code SVG output, 1-step skew tolerance, and 8 single-use recovery codes hashed via Argon2id.
- **CSRF Protection:** All mutating `/api/v1/*` routes (`POST`, `PUT`, `PATCH`, `DELETE`) verify:
  1. If `Origin` header is present, its host must match the request `Host` header.
  2. `X-Requested-With: ObsidianDeck` header must be present.
- **Rate Limiting:** Sliding window limiter on `POST /api/v1/auth/login` and `POST /api/v1/auth/2fa/verify` (10 requests per 5 minutes per IP + username key), returning `429 Too Many Requests` with `Retry-After`.
- **RBAC Hierarchy:**
  - `owner`: Single immutable root account created on first boot when `users` table is empty. Implicitly holds all global and server permissions. Cannot be edited, demoted, or deleted by anyone else.
  - `sub_admin`: Holds an explicit subset of global capabilities (`users.manage`, `servers.create`, `servers.delete`, `settings.manage`, `audit.view`) plus optional per-server permissions. Cannot touch `owner`, cannot promote anyone to `owner`, and cannot grant a global permission they do not hold themselves.
  - `sub_user`: Holds zero global capabilities; accesses only servers explicitly assigned in `server_permissions` (`console.read`, `console.write`, `power.control`, `files.read`, `files.write`, `sftp.access`, `mods.manage`, `backups.manage`, `config.edit`, `players.manage`, `startup.edit`).
- **Container Privilege Floor:** Runs as non-root UID `1000` with host Docker socket group GID (`DOCKER_GID`).

## 4. Milestone 1 API Surface
- `GET /api/v1/system/health` (public minimal health + `initialized` boolean)
- `POST /api/v1/auth/setup` (atomic Owner creation when uninitialized)
- `POST /api/v1/auth/login` (password verification + optional 2FA challenge)
- `POST /api/v1/auth/2fa/verify` (TOTP or recovery code verification)
- `POST /api/v1/auth/logout`
- `GET /api/v1/auth/me`
- `POST /api/v1/auth/password`
- `GET /api/v1/auth/sessions` & `DELETE /api/v1/auth/sessions/{id}`
- `POST /api/v1/auth/2fa/enroll`, `POST /api/v1/auth/2fa/confirm`, `POST /api/v1/auth/2fa/disable`
- `GET /api/v1/users`, `POST /api/v1/users`, `PATCH /api/v1/users/{id}`, `DELETE /api/v1/users/{id}`
- `GET /api/v1/servers` (returns accessible servers; empty in M1 prior to M2 provisioner)
- `GET /api/v1/system/host` (CPU, RAM, disk, panel RSS, Docker Engine status)
- `GET /api/v1/system/audit` (paginated audit log entries)
