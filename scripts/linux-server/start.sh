#!/usr/bin/env bash
# Starts tasks-server in the background, from the folder this script is in.
# It keeps running after you close the terminal or SSH session; ./stop.sh stops it.
# Its output goes to tasks-server.log here (the last run's is kept as tasks-server.log.1).
# install-server-linux.sh puts this script next to the server.
set -euo pipefail

DIR="$(cd "$(dirname "$0")" && pwd)"
PID_FILE="$DIR/tasks-server.pid"
LOG="$DIR/tasks-server.log"

if [ -f "$PID_FILE" ]; then
  PID="$(cat "$PID_FILE")"
  if kill -0 "$PID" 2>/dev/null && [ "$(ps -p "$PID" -o comm=)" = "tasks-server" ]; then
    echo "Already running (pid $PID). Stop it with $DIR/stop.sh"
    exit 0
  fi
  rm -f "$PID_FILE"
fi

if [ -f "$LOG" ]; then mv -f "$LOG" "$LOG.1"; fi

cd "$DIR"
# setsid gives it a session of its own, so closing the terminal doesn't stop it.
setsid nohup "$DIR/tasks-server" >"$LOG" 2>&1 </dev/null &
PID=$!
echo "$PID" >"$PID_FILE"

# A wrong .env or a port in use stops it at once, so check it's still up.
sleep 1
if ! kill -0 "$PID" 2>/dev/null; then
  rm -f "$PID_FILE"
  echo "error: tasks-server stopped right away. Its log:" >&2
  cat "$LOG" >&2
  exit 1
fi

echo "Started tasks-server (pid $PID)"
grep -m1 'listening on' "$LOG" || true
echo "Log: tail -f $LOG"
echo "Stop: $DIR/stop.sh"
