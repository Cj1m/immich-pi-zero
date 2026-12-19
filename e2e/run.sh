#!/usr/bin/env bash
# Run upstream Immich e2e tests against this server.
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/.." && pwd)
VERSION=${IMMICH_E2E_VERSION:-$(python3 "$ROOT/e2e/immich_version.py")}
WORKDIR=${IMMICH_E2E_WORKDIR:-$ROOT/.cache/immich-e2e}
CLONE="$WORKDIR/immich"
DATA_DIR=${IMMICH_DATA_DIR:-$WORKDIR/data}
WEB_ROOT=${IMMICH_WEB_ROOT:-$CLONE/web/build}
RESULTS=${IMMICH_E2E_RESULTS:-$WORKDIR/results}
PROFILE=${E2E_CARGO_PROFILE:-release}
PORT=${IMMICH_PORT:-2285}
SERVER_PORT=${IMMICH_E2E_SERVER_PORT:-2287}
HOST=${IMMICH_HOST:-0.0.0.0}

mkdir -p "$WORKDIR" "$RESULTS" "$DATA_DIR"

log() { printf '==> %s\n' "$*"; }

need() {
  command -v "$1" >/dev/null 2>&1 || {
    echo "missing required command: $1" >&2
    exit 1
  }
}

need git
need python3
need cargo
need curl
need ffmpeg
need sqlite3

if ! command -v pnpm >/dev/null 2>&1; then
  if command -v corepack >/dev/null 2>&1; then
    corepack enable
    corepack prepare pnpm@12.15.0 --activate
  else
    echo "pnpm 12.15.0 is required" >&2
    exit 1
  fi
fi

if [[ ! -d "$CLONE/.git" ]]; then
  log "Cloning Immich v$VERSION"
  rm -rf "$CLONE"
  git clone --depth 1 --branch "v$VERSION" --recurse-submodules --shallow-submodules \
    https://github.com/immich-app/immich.git "$CLONE"
else
  log "Reusing Immich checkout at $CLONE"
  git -C "$CLONE" fetch --depth 1 origin "refs/tags/v$VERSION:refs/tags/v$VERSION" || true
  git -C "$CLONE" checkout -f "v$VERSION"
  git -C "$CLONE" submodule update --init --depth 1 e2e/test-assets
  git -C "$CLONE" checkout -f -- e2e
fi

if [[ ! -d "$CLONE/e2e/test-assets/albums" ]]; then
  git -C "$CLONE" submodule update --init --depth 1 e2e/test-assets
fi

log "Applying harness patches"
python3 "$ROOT/e2e/apply_harness.py" "$CLONE"

log "Installing Node dependencies"
(
  cd "$CLONE"
  pnpm install --frozen-lockfile --filter @immich/sdk --filter @immich/cli --filter immich-e2e --filter @immich/e2e-auth-server --filter immich-web...
  pnpm --filter @immich/sdk build
  pnpm --filter @immich/cli build
)

if [[ ! -f "$WEB_ROOT/index.html" ]]; then
  log "Building Immich web UI v$VERSION"
  (
    cd "$CLONE"
    pnpm --filter immich-web build
  )
fi

log "Building immich-server ($PROFILE)"
if [[ "$PROFILE" == "release" ]]; then
  cargo build -p immich-server --release --locked --manifest-path "$ROOT/Cargo.toml"
  SERVER_BIN="$ROOT/target/release/immich-server"
else
  cargo build -p immich-server --locked --manifest-path "$ROOT/Cargo.toml"
  SERVER_BIN="$ROOT/target/debug/immich-server"
fi

if [[ -n "${IMMICH_S3_ENDPOINT:-}" ]]; then
  log "Creating S3 bucket ${IMMICH_S3_BUCKET}"
  python3 "$ROOT/e2e/create_bucket.py"
fi

if ! grep -q 'e2e-auth-server' /etc/hosts; then
  echo '127.0.0.1 e2e-auth-server' | sudo tee -a /etc/hosts >/dev/null
fi

AUTH_LOG="$RESULTS/e2e-auth-server.log"
SERVER_LOG="$RESULTS/immich-server.log"
rm -f "$AUTH_LOG" "$SERVER_LOG"

log "Starting e2e auth server"
(
  cd "$CLONE/packages/e2e-auth-server"
  pnpm start
) >"$AUTH_LOG" 2>&1 &
AUTH_PID=$!

cleanup() {
  if [[ -n "${PROXY_PID:-}" ]]; then kill "$PROXY_PID" >/dev/null 2>&1 || true; fi
  if [[ -n "${SERVER_PID:-}" ]]; then kill "$SERVER_PID" >/dev/null 2>&1 || true; fi
  if [[ -n "${AUTH_PID:-}" ]]; then kill "$AUTH_PID" >/dev/null 2>&1 || true; fi
}
trap cleanup EXIT

for _ in $(seq 1 50); do
  if curl -fsS "http://127.0.0.1:2286/.well-known/openid-configuration" >/dev/null 2>&1; then
    break
  fi
  sleep 0.2
done

log "Starting immich-server on port $SERVER_PORT"
rm -rf "$DATA_DIR"
mkdir -p "$DATA_DIR"
export IMMICH_DATA_DIR="$DATA_DIR"
export IMMICH_WEB_ROOT="$WEB_ROOT"
export IMMICH_HOST="$HOST"
export IMMICH_PORT="$SERVER_PORT"
export IMMICH_ADMIN_EMAIL="${IMMICH_ADMIN_EMAIL:-admin@immich.cloud}"
export IMMICH_ADMIN_NAME="${IMMICH_ADMIN_NAME:-Immich Admin}"
export IMMICH_ADMIN_PASSWORD="${IMMICH_ADMIN_PASSWORD:-password}"
export IMMICH_MACHINE_LEARNING_ENABLED="${IMMICH_MACHINE_LEARNING_ENABLED:-false}"
export IMMICH_ENV="${IMMICH_ENV:-testing}"
export IMMICH_E2E_SQLITE_BRIDGE="$ROOT/e2e/sqlite_bridge.py"
export IMMICH_E2E_DB="$DATA_DIR/immich.db"
export VITEST_DISABLE_DOCKER_SETUP=true
export PLAYWRIGHT_DISABLE_WEBSERVER=true
export PLAYWRIGHT_BASE_URL="http://127.0.0.1:$PORT"

"$SERVER_BIN" >"$SERVER_LOG" 2>&1 &
SERVER_PID=$!

for _ in $(seq 1 60); do
  if curl -fsS "http://127.0.0.1:$SERVER_PORT/api/server/ping" >/dev/null 2>&1; then
    break
  fi
  if ! kill -0 "$SERVER_PID" >/dev/null 2>&1; then
    echo "immich-server exited during startup" >&2
    cat "$SERVER_LOG" >&2
    exit 1
  fi
  sleep 0.5
done
curl -fsS "http://127.0.0.1:$SERVER_PORT/api/server/ping" >/dev/null

log "Starting auth proxy on port $PORT"
E2E_PROXY_PORT="$PORT" E2E_SERVER_PORT="$SERVER_PORT" node "$ROOT/e2e/auth_proxy.mjs" \
  >"$RESULTS/auth-proxy.log" 2>&1 &
PROXY_PID=$!
for _ in $(seq 1 40); do
  if curl -fsS "http://127.0.0.1:$PORT/api/server/ping" >/dev/null 2>&1; then
    break
  fi
  sleep 0.2
done
curl -fsS "http://127.0.0.1:$PORT/api/server/ping" >/dev/null

# First start creates the admin with shouldChangePassword=1. Match the e2e admin.
python3 "$ROOT/e2e/sqlite_bridge.py" reset

log "Installing Playwright Chromium"
(
  cd "$CLONE/e2e"
  pnpm exec playwright install chromium --only-shell
)

set +e
log "Running API and CLI e2e tests"
(
  cd "$CLONE/e2e"
  pnpm exec vitest --run --reporter=json --reporter=default --outputFile="$RESULTS/api.json"
)
API_STATUS=$?

log "Running maintenance API e2e tests"
(
  cd "$CLONE/e2e"
  pnpm exec vitest --run --config vitest.maintenance.config.ts --reporter=json --reporter=default --outputFile="$RESULTS/maintenance.json"
)
MAINT_STATUS=$?

log "Running web e2e tests"
(
  cd "$CLONE/e2e"
  PLAYWRIGHT_JSON_OUTPUT_NAME="$RESULTS/web.json" pnpm exec playwright test --project=web --reporter=html,json
)
WEB_STATUS=$?
if [[ -d "$CLONE/e2e/playwright-report" ]]; then
  rm -rf "$RESULTS/playwright-report"
  cp -a "$CLONE/e2e/playwright-report" "$RESULTS/playwright-report"
fi

log "Running maintenance web e2e tests"
(
  cd "$CLONE/e2e"
  PLAYWRIGHT_JSON_OUTPUT_NAME="$RESULTS/web-maintenance.json" pnpm exec playwright test --project=maintenance --reporter=html,json
)
WEB_MAINT_STATUS=$?
if [[ -d "$CLONE/e2e/playwright-report" ]]; then
  rm -rf "$RESULTS/playwright-report-maintenance"
  cp -a "$CLONE/e2e/playwright-report" "$RESULTS/playwright-report-maintenance"
fi
set -e

log "Comparing results with the baseline"
python3 "$ROOT/e2e/summarize.py" \
  --baseline "$ROOT/e2e/baseline.json" \
  --api-json "$RESULTS/api.json" \
  --maintenance-json "$RESULTS/maintenance.json" \
  --web-json "$RESULTS/web.json" \
  --web-maintenance-json "$RESULTS/web-maintenance.json" \
  --out "$RESULTS/summary.json" \
  --summary "$RESULTS/summary.md" \
  --version "$VERSION"

echo "vitest api exit: $API_STATUS"
echo "vitest maintenance exit: $MAINT_STATUS"
echo "playwright web exit: $WEB_STATUS"
echo "playwright maintenance exit: $WEB_MAINT_STATUS"
