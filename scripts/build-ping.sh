#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
TARGET_TRIPLE="$(rustc -vV | awk '/^host:/ {print $2}')"
BIN_DIR="$ROOT_DIR/src-tauri/binaries"
mkdir -p "$BIN_DIR"

PROFILE="${1:-}"
if [ -z "$PROFILE" ]; then
  case "${TAURI_ENV_DEBUG:-}" in
    true|1) PROFILE="debug" ;;
    *) PROFILE="release" ;;
  esac
fi

if [ "$PROFILE" = "release" ]; then
  cargo build --manifest-path "$ROOT_DIR/src-tauri/Cargo.toml" -p mirai-ping --release
  SRC="$ROOT_DIR/src-tauri/target/release/mirai-ping"
else
  cargo build --manifest-path "$ROOT_DIR/src-tauri/Cargo.toml" -p mirai-ping
  SRC="$ROOT_DIR/src-tauri/target/debug/mirai-ping"
fi

EXT=""
if [[ "$TARGET_TRIPLE" == *"windows"* ]]; then
  EXT=".exe"
fi

DST="$BIN_DIR/mirai-ping-${TARGET_TRIPLE}${EXT}"
cp "$SRC${EXT}" "$DST"
chmod +x "$DST"
echo "Prepared sidecar: $DST"
