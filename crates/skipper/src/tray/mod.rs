//! Tray icon and menu (StatusNotifierItem, shown on GNOME by the AppIndicator
//! extension). It only reports what was chosen; the app does the work.

pub mod autostart;
mod icon;

use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};

use ksni::blocking::TrayMethods as _;
use ksni::menu::{CheckmarkItem, MenuItem, StandardItem};

/// Something chosen from the menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    ToggleShown,
    OpenPanel,
    ToggleStandDown,
    ToggleSound,
    ToggleAutostart,
    OpenConfig,
    Quit,
}

/// What the menu displays.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    pub shown: bool,
    pub stand_down: bool,
    pub sound: bool,
    pub autostart: bool,
}

type Send = Box<dyn Fn(Action) + std::marker::Send>;

struct SkipperTray {
    state: State,
    send: Send,
}

impl ksni::Tray for SkipperTray {
    fn id(&self) -> String {
        "skipper".into()
    }

    fn title(&self) -> String {
        "Skipper".into()
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        static ICONS: LazyLock<Vec<ksni::Icon>> =
            LazyLock::new(|| [22, 32, 48].into_iter().filter_map(icon::render).collect());
        ICONS.clone()
    }

    /// A left click opens the menu too.
    const MENU_ON_ACTIVATE: bool = true;

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let plain = |label: &str, action: Action| -> MenuItem<Self> {
            StandardItem {
                label: label.into(),
                activate: Box::new(move |tray: &mut Self| (tray.send)(action)),
                ..Default::default()
            }
            .into()
        };
        // The box is ticked by the app's next update, not by the click itself.
        let check = |label: &str, checked: bool, action: Action| -> MenuItem<Self> {
            CheckmarkItem {
                label: label.into(),
                checked,
                activate: Box::new(move |tray: &mut Self| (tray.send)(action)),
                ..Default::default()
            }
            .into()
        };
        let s = self.state;
        let show = if s.shown { "Hide robot" } else { "Show robot" };
        vec![
            plain(show, Action::ToggleShown),
            plain("Control panel", Action::OpenPanel),
            check("Stand down", s.stand_down, Action::ToggleStandDown),
            check("Sound", s.sound, Action::ToggleSound),
            check("Start on login", s.autostart, Action::ToggleAutostart),
            MenuItem::Separator,
            plain("Open config", Action::OpenConfig),
            plain("Quit", Action::Quit),
        ]
    }

    /// No tray service (extension off, or the shell restarting): wait for one.
    fn watcher_offline(&self, reason: ksni::OfflineReason) -> bool {
        static SAID: AtomicBool = AtomicBool::new(false);
        if !SAID.swap(true, Ordering::Relaxed) {
            log!("no tray available yet, carrying on without it: {reason:?}");
        }
        true
    }

    fn watcher_online(&self) {
        log!("tray is available");
    }
}

/// Handle to the tray thread.
pub struct Tray {
    updates: Option<Sender<State>>,
}

impl Tray {
    /// Starts the tray on its own thread, which appears once `update` is first called.
    /// `send` gets whatever is chosen.
    pub fn spawn(send: impl Fn(Action) + std::marker::Send + 'static) -> Tray {
        let (updates, states) = mpsc::channel::<State>();
        let spawned = std::thread::Builder::new()
            .name("skipper-tray".into())
            .spawn(move || {
                let Ok(state) = states.recv() else {
                    return;
                };
                let tray = SkipperTray {
                    state,
                    send: Box::new(send),
                };
                let handle = match tray.assume_sni_available(true).spawn() {
                    Ok(handle) => handle,
                    Err(e) => {
                        log!("no tray, carrying on without it: {e}");
                        return;
                    }
                };
                for state in states {
                    if handle.update(|tray| tray.state = state).is_none() {
                        log!("the tray has stopped");
                        return;
                    }
                }
            });
        match spawned {
            Ok(_) => Tray {
                updates: Some(updates),
            },
            Err(e) => {
                log!("couldn't start the tray: {e}");
                Tray { updates: None }
            }
        }
    }

    /// Show `state` in the menu. Never blocks.
    pub fn update(&self, state: State) {
        if let Some(updates) = &self.updates {
            let _ = updates.send(state);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ksni::Tray as _;
    use std::sync::mpsc;

    /// Each entry: label, checkbox state (None for a plain entry), what it sends.
    fn entries(state: State) -> Vec<(String, Option<bool>, Action)> {
        let (tx, rx) = mpsc::channel();
        let mut tray = SkipperTray {
            state,
            send: Box::new(move |a| tx.send(a).unwrap()),
        };
        tray.menu()
            .into_iter()
            .filter_map(|item| match item {
                MenuItem::Standard(i) => Some((i.label, None, i.activate)),
                MenuItem::Checkmark(i) => Some((i.label, Some(i.checked), i.activate)),
                _ => None,
            })
            .map(|(label, checked, activate)| {
                activate(&mut tray);
                (label, checked, rx.try_recv().unwrap())
            })
            .collect()
    }

    #[test]
    fn the_menu_is_the_agreed_one() {
        use Action::*;
        let state = State {
            shown: true,
            stand_down: false,
            sound: true,
            autostart: false,
        };
        let got = entries(state);
        let want = [
            ("Hide robot", None, ToggleShown),
            ("Control panel", None, OpenPanel),
            ("Stand down", Some(false), ToggleStandDown),
            ("Sound", Some(true), ToggleSound),
            ("Start on login", Some(false), ToggleAutostart),
            ("Open config", None, OpenConfig),
            ("Quit", None, Quit),
        ];
        assert_eq!(got.len(), want.len());
        for (got, want) in got.iter().zip(want) {
            assert_eq!((got.0.as_str(), got.1, got.2), want);
        }
    }

    #[test]
    fn a_hidden_robot_offers_to_come_back() {
        assert_eq!(entries(State::default())[0].0, "Show robot");
    }
}
