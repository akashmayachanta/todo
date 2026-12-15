#!/usr/bin/env bash
# Builds the sync server on Linux (Ubuntu): target/release/tasks-server, and the
# browser UI in target/release/web.
# Run it on the Linux machine, from its own copy of the repo:
#   bash scripts/build-server-linux.sh
# Then install or update it in ~/tasks-server with:
#   bash scripts/install-server-linux.sh
# One-time setup (build tools, Rust, Node.js): see BUILD.md, section 4.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"

# A script doesn't read ~/.bashrc, so load a per-user toolchain here.
if [ -f "$HOME/.cargo/env" ]; then source "$HOME/.cargo/env"; fi
if [ -s "$HOME/.nvm/nvm.sh" ]; then export NVM_DIR="$HOME/.nvm"; source "$NVM_DIR/nvm.sh"; fi

for tool in cargo node npm cc; do
  if ! command -v "$tool" >/dev/null; then
    echo "error: $tool not found. See BUILD.md, section 4." >&2
    exit 1
  fi
done

cd "$ROOT"
cargo build --release -p tasks-server

cd "$ROOT/app"
# npm ci only when node_modules is missing or package.json / package-lock.json
# changed since the last install here. The stamp is Linux's own, so a
# node_modules copied over from Windows (with Windows binaries) is replaced.
STAMP="node_modules/.build-stamp-linux"
if [ ! -d node_modules ] \
  || ! cmp -s package.json "$STAMP-package.json" \
  || ! cmp -s package-lock.json "$STAMP-package-lock.json"; then
  npm ci
  cp package.json "$STAMP-package.json"
  cp package-lock.json "$STAMP-package-lock.json"
else
  echo "npm packages unchanged, skipping npm ci."
fi
npm run build:web

echo
echo "Done: $ROOT/target/release/tasks-server"
echo "Web UI: $ROOT/target/release/web"
echo "Install or update it in ~/tasks-server:  bash $ROOT/scripts/install-server-linux.sh"
echo "Or run it from here:                     $ROOT/target/release/tasks-server   (Ctrl+C stops it)"
