#!/usr/bin/env bash
# Offers the last APK build (target/apk/tasks.apk) to the phones as an update:
# copies it and tasks.apk.version into the server's folder, ~/tasks-server (set
# TASKS_DIR for another one). The server reads them on each request, so it needs
# no restart; the app asks the next time it opens.
#   bash scripts/offer-apk-linux.sh
# build-android-linux.sh and install-server-linux.sh run it for you.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DIR="${TASKS_DIR:-$HOME/tasks-server}"
APK="$ROOT/target/apk/tasks.apk"

if [ ! -f "$APK" ] || [ ! -s "$APK.version" ]; then
  echo "No APK to offer: build it with  bash $ROOT/scripts/build-android-linux.sh"
  exit 0
fi
if [ ! -x "$DIR/tasks-server" ]; then
  echo "No server in $DIR, so the APK isn't offered. Install it with  bash $ROOT/scripts/install-server-linux.sh"
  exit 0
fi

if cmp -s "$APK" "$DIR/tasks.apk" && cmp -s "$APK.version" "$DIR/tasks.apk.version"; then
  echo "Phones: tasks.apk $(cat "$APK.version") is already offered."
  exit 0
fi

# The APK goes in by rename, so a phone never downloads half a file, and the
# version only after it, so the server never shows a version with the build before it.
cp "$APK" "$DIR/tasks.apk.new"
mv -f "$DIR/tasks.apk.new" "$DIR/tasks.apk"
cp "$APK.version" "$DIR/tasks.apk.version.new"
mv -f "$DIR/tasks.apk.version.new" "$DIR/tasks.apk.version"
echo "Phones: offering tasks.apk $(cat "$APK.version") from $DIR. The app asks the next time it opens."
