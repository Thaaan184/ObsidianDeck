#!/usr/bin/env bash
set -euo pipefail

if ! command -v docker >/dev/null 2>&1; then
  echo "Error: Docker is required before running install.sh." >&2
  exit 1
fi

if [ ! -S /var/run/docker.sock ]; then
  echo "Error: /var/run/docker.sock not found." >&2
  exit 1
fi

mkdir -p ./data

PUID="$(id -u)"
DOCKER_GID="$(stat -c '%g' /var/run/docker.sock)"
HOST_DATA_DIR="$(pwd)/data"

if [ ! -f .env ]; then
  cat > .env <<EOF
PUID=${PUID}
DOCKER_GID=${DOCKER_GID}
PANEL_PORT=8080
HOST_DATA_DIR=${HOST_DATA_DIR}
COOKIE_SECURE=false
RUST_LOG=obsidiandeck_server=info,tower_http=info
EOF
  echo "Generated .env (PUID=${PUID}, DOCKER_GID=${DOCKER_GID}, HOST_DATA_DIR=${HOST_DATA_DIR})"
fi

docker compose up -d --build
echo "ObsidianDeck is starting on port 8080. Check status with: docker compose ps"
