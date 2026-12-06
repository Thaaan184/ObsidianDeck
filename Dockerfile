FROM node:24-bookworm-slim AS frontend-builder
WORKDIR /app/frontend
COPY frontend/package*.json ./
RUN npm ci
COPY frontend/ ./
RUN npm run build

FROM rust:1-bookworm AS rust-builder
WORKDIR /app
COPY Cargo.toml Cargo.lock ./
COPY crates/ ./crates/
COPY --from=frontend-builder /app/frontend/dist ./frontend/dist
RUN cargo build --release --locked -p obsidiandeck-server

FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/* \
    && mkdir -p /data \
    && chown 1000:1000 /data

COPY --from=rust-builder /app/target/release/obsidiandeck-server /usr/local/bin/obsidiandeck-server

EXPOSE 8080

HEALTHCHECK --interval=15s --timeout=5s --start-period=10s --retries=3 \
    CMD curl -fsS http://127.0.0.1:8080/api/v1/system/health || exit 1

ENTRYPOINT ["/usr/local/bin/obsidiandeck-server"]
