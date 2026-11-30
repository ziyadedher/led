#!/usr/bin/env bash
# Print the path to a pinned Freerouting CLI, fetching and verifying it
# (sha256) into the user cache on first use. Linux x64 only for now.
set -euo pipefail
VER=2.6.0
SHA=dafccebde17577c6752e755eaba40504a6b37df03842b57be8b1bc9d17132445
CACHE="${XDG_CACHE_HOME:-$HOME/.cache}/led/freerouting-$VER"
BIN="$CACHE/freerouting-cli"
if [ ! -x "$BIN" ]; then
  mkdir -p "$CACHE"
  TGZ="$CACHE/freerouting-cli-$VER-linux-x64.tar.gz"
  [ -f "$TGZ" ] || curl -fsSL -o "$TGZ" \
    "https://github.com/freerouting/freerouting/releases/download/v$VER/freerouting-cli-$VER-linux-x64.tar.gz"
  echo "$SHA  $TGZ" | sha256sum -c --quiet - >&2
  tar xzf "$TGZ" -C "$CACHE"
fi
echo "$BIN"
