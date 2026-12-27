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

# The control panel's window. Optional: without gjs and WebKitGTK 4.1 it opens in the browser.
panel="${XDG_DATA_HOME:-$HOME/.local/share}/skipper/panel.js"
install -Dm755 crates/skipper/assets/panel.js "$panel"
echo "Installed $panel"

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

# His GNOME add-on: which app is in front and where its window is, never window titles.
addon="skipper@local"
if command -v gnome-shell >/dev/null; then
    addons="${XDG_DATA_HOME:-$HOME/.local/share}/gnome-shell/extensions/$addon"
    for file in metadata.json extension.js; do
        install -Dm644 "gnome-extension/$addon/$file" "$addons/$file"
    done
    # Add it to the ones switched on, leaving the rest as they are.
    enabled="$(gsettings get org.gnome.shell enabled-extensions)"
    case "$enabled" in
        *"'$addon'"*) ;;
        "@as []" | "[]") gsettings set org.gnome.shell enabled-extensions "['$addon']" ;;
        *) gsettings set org.gnome.shell enabled-extensions "${enabled%]}, '$addon']" ;;
    esac
    echo "Installed the GNOME add-on. Log out and back in once for GNOME to load it (and after it changes)."
fi

# His voice: Piper and one voice model, in their own Python (uv fetches one if needed).
# Optional: without it he crackles instead of talking.
voice="${XDG_DATA_HOME:-$HOME/.local/share}/skipper/voice"
python="$voice/venv/bin/python"
if command -v uv >/dev/null \
    && install -Dm644 crates/skipper/assets/voice.py "$voice/voice.py" \
    && { [ -x "$python" ] || uv venv -q -p 3.12 "$voice/venv"; } \
    && uv pip install -q -p "$python" piper-tts \
    && { [ -f "$voice/en_US-lessac-medium.onnx" ] \
        || "$python" -I -m piper_tts.download_voices --data-dir "$voice" en_US-lessac-medium; } \
    && "$python" -I "$voice/voice.py" --check >/dev/null; then
    echo "Installed his voice in $voice"
else
    echo "His voice was not installed (it needs uv and, the first time, the internet); he'll crackle instead."
fi
echo "If Skipper is already running, quit it and start it again to use this build."
