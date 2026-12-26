//! What the tray menu does, and keeping its ticks truthful.

use winit::event_loop::ActiveEventLoop;

use crate::config::{self, Config};
use crate::lines;
use crate::sound::{Cue, Sound};
use crate::tray::{Action, State, autostart};

use super::App;

impl App {
    pub(super) fn on_tray(&mut self, event_loop: &ActiveEventLoop, action: Action) {
        match action {
            Action::ToggleShown => {
                self.user_hidden = !self.user_hidden;
                self.apply_visibility();
            }
            // The brain serves it and knows its address.
            Action::OpenPanel => self.on_typed(event_loop, "panel"),
            Action::ToggleStandDown => self.toggle_stand_down(event_loop),
            Action::ToggleSound => {
                self.config.sound_enabled = !self.config.sound_enabled;
                let on = self.config.sound_enabled;
                if let Err(e) = config::save_sound_enabled(&self.config_path, on) {
                    log!("couldn't save {}: {e}", self.config_path.display());
                }
            }
            Action::ToggleAutostart => self.toggle_autostart(event_loop),
            Action::OpenConfig => open_config(&self.config_path),
            Action::Quit => self.go_to_sleep(event_loop),
        }
        // Send the menu its state again, even if nothing changed.
        self.tray_state = None;
    }

    fn toggle_autostart(&mut self, event_loop: &ActiveEventLoop) {
        let (Some(entry), Some(binary)) = (autostart::entry_path(), autostart::installed_binary())
        else {
            log!("no home directory; can't set up start on login");
            return;
        };
        if let Err(e) = autostart::set(&entry, &binary, !self.autostart) {
            log!("couldn't change start on login: {e}");
            let line = if e.kind() == std::io::ErrorKind::NotFound {
                lines::NOT_INSTALLED
            } else {
                lines::ERROR
            };
            self.say(event_loop, line, true);
            self.beep(Cue::Own(Sound::Fall));
        }
        self.autostart = autostart_enabled();
    }

    /// Tell the tray about any change since last time.
    pub(super) fn sync_tray(&mut self) {
        let state = State {
            shown: !self.user_hidden,
            stand_down: self.config.stand_down,
            sound: self.config.sound_enabled,
            autostart: self.autostart,
        };
        if self.tray_state != Some(state) {
            self.tray_state = Some(state);
            self.tray.update(state);
        }
    }
}

pub(super) fn autostart_enabled() -> bool {
    autostart::entry_path().is_some_and(|e| autostart::enabled(&e))
}

/// In whatever the desktop uses for text files.
fn open_config(path: &std::path::Path) {
    Config::load_or_create(path); // make sure there's something to open
    match std::process::Command::new("xdg-open").arg(path).spawn() {
        // Waited for on the side, so no zombie is left behind.
        Ok(mut child) => {
            std::thread::spawn(move || match child.wait() {
                Ok(status) if !status.success() => log!("xdg-open failed: {status}"),
                Err(e) => log!("xdg-open: {e}"),
                Ok(_) => {}
            });
        }
        Err(e) => log!("couldn't run xdg-open: {e}"),
    }
}
