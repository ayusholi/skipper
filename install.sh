#!/bin/sh
# Build Skipper and put it in ~/.local/bin.
set -eu
cd "$(dirname "$0")"
cargo build --release
target="${CARGO_TARGET_DIR:-target}"
# `install` replaces the file rather than writing into it, so a running Skipper is fine.
install -Dm755 "$target/release/skipper" "$HOME/.local/bin/skipper"
echo "Installed $HOME/.local/bin/skipper"
echo "If Skipper is already running, quit it and start it again to use this build."
