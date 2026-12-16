#!/usr/bin/env bash
# Builds the signed release APK on the shared Linux server, in place (no WSL, no Windows copy).
#   bash scripts/build-android-linux.sh
# Uses the shared toolchains: Rust in /opt/rust, Android SDK in /opt/android-sdk, system Node.
# The NDK is installed per user in ~/android/ndk on the first run (no admin needed).
# The APK goes to target/apk/tasks.apk, with its version in target/apk/tasks.apk.version.
# If the server is installed in ~/tasks-server (TASKS_DIR), the APK is offered to the
# phones from there too (scripts/offer-apk-linux.sh): the app asks to update when it opens.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"

# A script doesn't read ~/.bashrc, so load the shared toolchains here.
[ -f /etc/profile.d/rust.sh ] && source /etc/profile.d/rust.sh
[ -f /etc/profile.d/android.sh ] && source /etc/profile.d/android.sh
[ -f "$HOME/.cargo/env" ] && source "$HOME/.cargo/env"
if [ -s "$HOME/.nvm/nvm.sh" ]; then export NVM_DIR="$HOME/.nvm"; source "$NVM_DIR/nvm.sh"; fi

export ANDROID_HOME="${ANDROID_HOME:-/opt/android-sdk}"
export ANDROID_SDK_ROOT="$ANDROID_HOME"
if [ -z "${JAVA_HOME:-}" ] && command -v javac >/dev/null; then
  JAVA_HOME="$(dirname "$(dirname "$(readlink -f "$(command -v javac)")")")"
fi
export JAVA_HOME
export PATH="$ANDROID_HOME/platform-tools:$PATH"

die() { echo "error: $*" >&2; exit 1; }

for tool in cargo rustup node npm cc javac keytool unzip curl; do
  command -v "$tool" >/dev/null || die "$tool not found. See WorkspaceSetup/Android and WorkspaceSetup/Rust in aitoolguides."
done

# SDK packages are read-only for users, so check them here instead of letting
# Gradle fail halfway through trying to download them.
for pkg in platforms/android-36 platforms/android-37.0 build-tools/36.0.0; do
  [ -d "$ANDROID_HOME/$pkg" ] || die "$ANDROID_HOME/$pkg is missing. Ask an admin to run: sudo env \"PATH=\$PATH\" \"JAVA_HOME=\$JAVA_HOME\" sdkmanager \"platforms;android-37.0\" (and the other missing packages)."
done

# Android targets of the shared Rust toolchain (/opt/rust is root-owned, so an admin adds them).
MISSING_TARGETS=""
for t in aarch64-linux-android armv7-linux-androideabi i686-linux-android x86_64-linux-android; do
  rustup target list --installed | grep -qx "$t" || MISSING_TARGETS="$MISSING_TARGETS $t"
done
[ -z "$MISSING_TARGETS" ] || die "Rust targets missing:$MISSING_TARGETS. Ask an admin to run: sudo env RUSTUP_HOME=/opt/rust /opt/rust/bin/rustup target add$MISSING_TARGETS"

# NDK: per user, because the shared SDK is read-only. Same version as BUILD.md.
NDK_VERSION="27.2.12479018"
if [ -z "${NDK_HOME:-}" ]; then
  if [ -d "$ANDROID_HOME/ndk/$NDK_VERSION" ]; then
    NDK_HOME="$ANDROID_HOME/ndk/$NDK_VERSION"
  else
    NDK_HOME="$HOME/android/ndk/$NDK_VERSION"
  fi
fi
export NDK_HOME
if [ ! -d "$NDK_HOME" ]; then
  echo "NDK not found. Downloading android-ndk-r27c (664 MB) to $NDK_HOME ..."
  mkdir -p "$HOME/android/downloads" "$(dirname "$NDK_HOME")"
  cd "$HOME/android/downloads"
  curl -L -C - --progress-bar -O https://dl.google.com/android/repository/android-ndk-r27c-linux.zip
  echo "090e8083a715fdb1a3e402d0763c388abb03fb4e  android-ndk-r27c-linux.zip" | sha1sum -c
  rm -rf "$NDK_HOME" "$(dirname "$NDK_HOME")/android-ndk-r27c"
  unzip -q android-ndk-r27c-linux.zip -d "$(dirname "$NDK_HOME")"
  mv "$(dirname "$NDK_HOME")/android-ndk-r27c" "$NDK_HOME"
  rm android-ndk-r27c-linux.zip
fi

# Version: the Windows build's when newer than the last APK's, else one higher.
VERSION="$(node "$ROOT/app/scripts/bump-version.mjs" "$ROOT/target/apk/tasks.apk.version")"

# The repo builds the app crate as an rlib only (Windows). Android needs a cdylib too.
# Switch it for this build and restore it on exit, so the working tree stays clean.
MANIFEST="$ROOT/app/src-tauri/Cargo.toml"
cp "$MANIFEST" "$MANIFEST.bak-android"
trap 'mv -f "$MANIFEST.bak-android" "$MANIFEST"' EXIT
sed -i 's/^crate-type = \["rlib"\]$/crate-type = ["cdylib", "rlib"]/' "$MANIFEST"
grep -q '^crate-type = \["cdylib", "rlib"\]$' "$MANIFEST" \
  || die "couldn't set crate-type to cdylib in $MANIFEST; see scripts/build-android-linux.sh."

cd "$ROOT/app"
# npm ci only when node_modules is missing or the package files changed since the last
# install here. A node_modules copied from Windows (Windows binaries) is replaced.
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

# One-time: generate the Android project.
if [ ! -d src-tauri/gen/android ]; then
  npm run android:init
fi

# One-time: the signing key. Not created automatically, because it must be kept and backed up.
KEYPROPS="src-tauri/gen/android/keystore.properties"
if [ ! -f "$KEYPROPS" ]; then
  cat >&2 << EOF
error: $ROOT/app/$KEYPROPS is missing (git-ignored). Create the key once, and back it up:
  keytool -genkey -v -keystore ~/tasks-release.jks -keyalg RSA -keysize 2048 -validity 10000 -alias tasks
Then create $KEYPROPS with:
  password=<keystore password>
  keyAlias=tasks
  storeFile=$HOME/tasks-release.jks
EOF
  exit 1
fi

APK="$ROOT/app/src-tauri/gen/android/app/build/outputs/apk/universal/release/app-universal-release.apk"
# Delete the old APK, so the copy below can't pick it up if this build writes elsewhere.
rm -f "$APK"
npm run android:build

mkdir -p "$ROOT/target/apk"
cp "$APK" "$ROOT/target/apk/tasks.apk"
echo "$VERSION" > "$ROOT/target/apk/tasks.apk.version"

echo
echo "Done: $ROOT/target/apk/tasks.apk, version $VERSION"
bash "$ROOT/scripts/offer-apk-linux.sh"
echo "Or install it by hand:  adb install -r tasks.apk"
