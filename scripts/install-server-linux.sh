#!/usr/bin/env bash
# Installs or updates the server that build-server-linux.sh built, in a folder of
# your own. No sudo, no service: you start it when you need it.
#   bash scripts/install-server-linux.sh
# It puts tasks-server, web/, start.sh and stop.sh in ~/tasks-server (set
# TASKS_DIR for another folder). .env and data/ there are kept. The first install
# copies .env.example to .env. Then:
#   ~/tasks-server/start.sh    runs it in the background
#   ~/tasks-server/stop.sh     stops it
# Before an update it backs up the data folder to ~/tasks-server/backups/, since
# the new build migrates the DBs when it starts and migrations can't be undone.
# It keeps the newest 5 (set TASKS_KEEP_BACKUPS for another number).
# If build-android-linux.sh has built an APK, it's offered to the phones as an
# update too (scripts/offer-apk-linux.sh).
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

# Back up the DBs before the new build can migrate them.
DATA="data"
if [ -f "$DIR/.env" ]; then
  LINE="$(grep -E '^[[:space:]]*TASKS_DATA_DIR=' "$DIR/.env" | tail -n1 || true)"
  if [ -n "$LINE" ]; then
    DATA="${LINE#*=}"
    DATA="${DATA%\"}"; DATA="${DATA#\"}"; DATA="${DATA%\'}"; DATA="${DATA#\'}"
  fi
fi
case "$DATA" in /*) ;; *) DATA="$DIR/$DATA" ;; esac

if compgen -G "$DATA/*.db" >/dev/null; then
  RUNNING=0
  if [ -f "$DIR/tasks-server.pid" ]; then
    PID="$(cat "$DIR/tasks-server.pid")"
    if kill -0 "$PID" 2>/dev/null && [ "$(ps -p "$PID" -o comm=)" = "tasks-server" ]; then
      RUNNING=1
    fi
  fi
  BACKUP="$DIR/backups/data-$(date +%Y%m%d-%H%M%S)"
  mkdir -p "$BACKUP"
  chmod 0700 "$DIR/backups"
  if [ "$RUNNING" -eq 1 ]; then
    # Copying a live SQLite DB file can catch it mid-write; .backup can't.
    if ! command -v sqlite3 >/dev/null; then
      rmdir "$BACKUP"
      echo "error: tasks-server is running, so the data can't be copied safely." >&2
      echo "  Stop it first ($DIR/stop.sh), or install sqlite3, then run this again." >&2
      exit 1
    fi
    for DB in "$DATA"/*.db; do
      sqlite3 "$DB" ".backup '$BACKUP/$(basename "$DB")'"
    done
  else
    # Stopped: the files are consistent, so copy them with their -wal/-shm.
    cp -a "$DATA"/. "$BACKUP"/
  fi
  echo "Backed up $DATA to $BACKUP"

  KEEP="${TASKS_KEEP_BACKUPS:-5}"
  ls -1d "$DIR"/backups/data-* 2>/dev/null | sort -r | tail -n +"$((KEEP + 1))" | while read -r OLD; do
    rm -rf "$OLD"
  done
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
install -m 0755 "$ROOT/scripts/linux-server/start.sh" "$DIR/start.sh"
install -m 0755 "$ROOT/scripts/linux-server/stop.sh" "$DIR/stop.sh"
if [ ! -f "$DIR/.env" ]; then
  install -m 0600 "$ROOT/.env.example" "$DIR/.env"
  echo "Created $DIR/.env from .env.example; edit it if needed."
fi
chmod 0700 "$DIR/data"
bash "$ROOT/scripts/offer-apk-linux.sh"

echo
echo "Done: installed in $DIR"
echo "  start:           $DIR/start.sh"
echo "  stop:            $DIR/stop.sh"
echo "  log:             $DIR/tasks-server.log"
echo "  settings:        $DIR/.env, read when it starts"
echo "  reset password:  $DIR/tasks-server reset-password"
echo "  backups:         $DIR/backups (to roll back: stop, restore data/ and the old binary)"
echo "If it's running, run stop.sh and start.sh to use the new build."
