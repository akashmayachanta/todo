#!/usr/bin/env bash
# Stops the tasks-server that start.sh started. install-server-linux.sh puts this
# script next to the server.
set -euo pipefail

DIR="$(cd "$(dirname "$0")" && pwd)"
PID_FILE="$DIR/tasks-server.pid"

if [ ! -f "$PID_FILE" ]; then
  echo "Not running (no $PID_FILE)."
  exit 0
fi

PID="$(cat "$PID_FILE")"
if ! kill -0 "$PID" 2>/dev/null || [ "$(ps -p "$PID" -o comm=)" != "tasks-server" ]; then
  rm -f "$PID_FILE"
  echo "Not running (it had already stopped)."
  exit 0
fi

# SIGINT is Ctrl+C: the server closes the live sync streams and stops cleanly.
kill -INT "$PID"
for _ in $(seq 1 30); do
  if ! kill -0 "$PID" 2>/dev/null; then
    rm -f "$PID_FILE"
    echo "Stopped tasks-server (pid $PID)"
    exit 0
  fi
  sleep 0.5
done

# Still up after 15 s. SQLite keeps the data safe even when it's ended this way.
kill -TERM "$PID" 2>/dev/null || true
sleep 1
if kill -0 "$PID" 2>/dev/null; then kill -KILL "$PID" 2>/dev/null || true; fi
rm -f "$PID_FILE"
echo "Stopped tasks-server (pid $PID), forced after 15 s"
