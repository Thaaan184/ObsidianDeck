# ObsidianDeck Milestone 1 Implementation Plan

> **For agentic workers:** Build and verify each task sequentially. Keep code clean, modular, and free of placeholder logic.

**Goal:** Deliver the working ObsidianDeck foundation: Rust Axum server + SQLite WAL + Argon2id/TOTP 2FA/CSRF/RBAC + Bollard Docker & host telemetry + React 19/Tailwind v4 ObsidianDeck UI + Docker Compose packaging, pushed to GitHub and verified live on `llm@100.106.40.93`.

**Architecture:** Single Rust binary serving embedded React static files via `rust-embed`, backed by SQLite WAL (`sqlx`) and `ContainerRuntime` trait (`DockerRuntime` via `bollard` + `MockRuntime`).

**Tech Stack:** Rust (`axum`, `tokio`, `sqlx`, `argon2`, `totp-rs`, `bollard`, `sysinfo`, `rust-embed`), React 19, TypeScript, Vite, Tailwind CSS v4, Docker Compose.

**Spec:** `docs/superpowers/specs/2026-12-06-obsidiandeck-design.md`

---

## Checklist
- [x] Task 1: Initialize Git repository, `.gitignore`, `PRODUCT.md`, `DESIGN.md`, spec, plan, and `README.md`.
- [ ] Task 2: Scaffold Rust workspace, configuration, error handling, and SQLite WAL migrations.
- [ ] Task 3: Implement Argon2id password hashing, SHA-256 cookie sessions, TOTP 2FA + recovery codes, sliding-window rate limiter, CSRF guard, security headers, and Owner/Sub-Admin/Sub-User RBAC engine with unit tests.
- [ ] Task 4: Implement `ContainerRuntime` (`DockerRuntime` + `MockRuntime`), `sysinfo` host telemetry, `rust-embed` SPA handler, and all Milestone 1 REST endpoints with integration tests.
- [ ] Task 5: Scaffold React 19 + Vite + TypeScript + Tailwind v4 frontend with `DESIGN.md` tokens, FOUC-free System/Dark/Light theme engine, custom ObsidianDeck SVG brand mark, and native `<dialog>`/segmented pill primitives.
- [ ] Task 6: Implement Onboarding Wizard, Login/2FA, designed AppShell + `Cmd+K` palette, Servers view, Users & RBAC management, System diagnostics & Audit log, and Account Settings.
- [ ] Task 7: Add multi-stage `Dockerfile`, `docker-compose.yml`, `.env.example`, `install.sh`, and push to `https://github.com/Thaaan184/ObsidianDeck.git`.
- [ ] Task 8: Deploy live on Tailscale VPS (`llm@100.106.40.93`), verify container health, RAM usage, full E2E browser click-through (desktop + mobile, dark + light), and leave port `8080` clean at the fresh Owner Onboarding screen.
