#!/usr/bin/env bash
# AgentLink server-side deploy script.
# Pulls latest main from GitHub, rebuilds server + CLI, installs assets and restarts services.
# Used by GitHub Actions deploy workflow (via restricted SSH force-command) and for manual deploys.
set -euo pipefail

export PATH=/root/.cargo/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin
export CARGO_PROFILE_RELEASE_LTO=false
export CARGO_PROFILE_RELEASE_CODEGEN_UNITS=4
export CARGO_PROFILE_RELEASE_OPT_LEVEL=2
export CARGO_PROFILE_RELEASE_STRIP=symbols
export CARGO_BUILD_JOBS=2

REPO_DIR=/opt/agentlink/repo
APP_DIR=/opt/agentlink
BRANCH="${DEPLOY_BRANCH:-main}"

echo "==> [$(date -u +%FT%TZ)] AgentLink deploy start (branch=${BRANCH})"
mkdir -p "$APP_DIR/bin" "$APP_DIR/data" "$APP_DIR/web/download"

if [ ! -d "$REPO_DIR/.git" ]; then
  mkdir -p "$REPO_DIR"
  git clone --branch "$BRANCH" https://github.com/MrWoods1692/agentlink.git "$REPO_DIR"
fi

cd "$REPO_DIR"
git remote set-url origin https://github.com/MrWoods1692/agentlink.git
git fetch --depth 1 origin "$BRANCH"
git checkout -B "$BRANCH" "origin/$BRANCH"
git reset --hard "origin/$BRANCH"

echo "==> Building $(git rev-parse --short HEAD) ..."
cargo build --release --locked -p agentlink-server -p agentlink-cli

install -m 755 target/release/agentlink-server "$APP_DIR/bin/agentlink-server.new"
install -m 755 target/release/agentlink "$APP_DIR/bin/agentlink.new"
mv "$APP_DIR/bin/agentlink-server.new" "$APP_DIR/bin/agentlink-server"
mv "$APP_DIR/bin/agentlink.new" "$APP_DIR/bin/agentlink"

echo "==> Updating web assets ..."
rm -rf "$APP_DIR/web.new"
cp -r web "$APP_DIR/web.new"
mkdir -p "$APP_DIR/web.new/download"
# Keep locally hosted CLI downloads created outside git (Linux binary etc.)
if [ -d "$APP_DIR/web/download" ]; then
  cp -f "$APP_DIR/web/download/"* "$APP_DIR/web.new/download/" 2>/dev/null || true
fi
rm -rf "$APP_DIR/web.old"
if [ -d "$APP_DIR/web" ]; then mv "$APP_DIR/web" "$APP_DIR/web.old"; fi
mv "$APP_DIR/web.new" "$APP_DIR/web"
rm -rf "$APP_DIR/web.old"

echo "==> Restarting services ..."
systemctl restart agentlink-server
sleep 2
if ! systemctl is-active --quiet agentlink-server; then
  echo "ERROR: agentlink-server failed to start" >&2
  journalctl -u agentlink-server -n 40 --no-pager >&2 || true
  exit 1
fi
if systemctl is-enabled --quiet agentlink-node 2>/dev/null; then
  systemctl restart agentlink-node
  sleep 2
  systemctl is-active --quiet agentlink-node || echo "WARN: agentlink-node is not active" >&2
fi

echo "==> DEPLOY_OK $(git rev-parse --short HEAD) $(date -u +%FT%TZ)"
