#!/bin/sh
# Build Skipper and its brain, put them in ~/.local/bin and run the brain as a user service.
set -eu
cd "$(dirname "$0")"
cargo build --release -p skipper -p skipper-brain
target="${CARGO_TARGET_DIR:-target}"
# `install` replaces the file rather than writing into it, so running copies are fine.
for program in skipper skipper-brain; do
    install -Dm755 "$target/release/$program" "$HOME/.local/bin/$program"
    echo "Installed $HOME/.local/bin/$program"
done

units="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user"
install -Dm644 crates/skipper-brain/skipper-brain.service "$units/skipper-brain.service"
echo "Installed $units/skipper-brain.service"
if systemctl --user daemon-reload; then
    systemctl --user enable skipper-brain.service
    # Restart, so a brain that was already running picks up this build.
    systemctl --user restart skipper-brain.service
    echo "The brain is enabled and started: systemctl --user status skipper-brain"
else
    echo "No systemd user session here; the brain was not enabled."
fi
echo "If Skipper is already running, quit it and start it again to use this build."
