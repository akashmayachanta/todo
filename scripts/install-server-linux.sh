#!/usr/bin/env bash
# Installs or updates the server that build-server-linux.sh built, in a folder of
# your own. No sudo, no service: you start it when you need it.
#   bash scripts/install-server-linux.sh
# It puts tasks-server and web/ in ~/tasks-server (set TASKS_DIR for another
# folder). .env and data/ there are kept. The first install copies .env.example
# to .env. Then run it with:
#   ~/tasks-server/tasks-server        (Ctrl+C stops it)
set -euo pipefail

if [ "$(id -u)" -eq 0 ]; then
  echo "error: run it as your own user, without sudo." >&2
  exit 1
fi

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DIR="${TASKS_DIR:-$HOME/tasks-server}"
BIN="$ROOT/target/release/tasks-server"
WEB="$ROOT/target/release/web"

if [ ! -x "$BIN" ] || [ ! -f "$WEB/index.html" ]; then
  echo "error: build it first:  bash $ROOT/scripts/build-server-linux.sh" >&2
  exit 1
fi

mkdir -p "$DIR/data"
# install writes a new file, so this is safe while the old binary is running;
# the running server keeps the old one until you restart it.
install -m 0755 "$BIN" "$DIR/tasks-server"
# The web UI goes in whole, so the server never serves half of an old build.
rm -rf "$DIR/web.new"
cp -r "$WEB" "$DIR/web.new"
rm -rf "$DIR/web"
mv "$DIR/web.new" "$DIR/web"
if [ ! -f "$DIR/.env" ]; then
  install -m 0600 "$ROOT/.env.example" "$DIR/.env"
  echo "Created $DIR/.env from .env.example; edit it if needed."
fi
chmod 0700 "$DIR/data"

echo
echo "Done: installed in $DIR"
echo "  start:           $DIR/tasks-server   (Ctrl+C stops it)"
echo "  settings:        $DIR/.env, read when it starts"
echo "  reset password:  $DIR/tasks-server reset-password"
echo "If it's running, stop it and start it again to use the new build."
