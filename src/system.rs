//! What's happening on the laptop, read from sysfs (`/sys/class`).
//!
//! `read_snapshot` takes a picture; `Detector` turns consecutive pictures into events;
//! `spawn_watcher` does that every couple of seconds on a background thread.
//! Swappable later for a D-Bus source producing the same `SystemEvent`s.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Low-battery thresholds (percent) and the level that re-arms each alarm.
pub const LOW: u8 = 20;
pub const CRITICAL: u8 = 10;
const LOW_REARM: u8 = 23;
const CRITICAL_REARM: u8 = 13;

/// One look at the system. `None` = this machine doesn't have / expose it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub battery: Option<u8>,
    pub on_power: Option<bool>,
    pub wifi_radio: Option<bool>,
    pub bt_radio: Option<bool>,
}

impl Snapshot {
    fn plugged(&self) -> bool {
        self.on_power == Some(true)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SystemEvent {
    ChargerConnected,
    ChargerDisconnected,
    BatteryLow(u8),
    BatteryCritical(u8),
    WifiOn,
    WifiOff,
    BluetoothOn,
    BluetoothOff,
}

/// Turns consecutive snapshots into events. The first snapshot only sets the baseline.
#[derive(Default)]
pub struct Detector {
    last: Option<Snapshot>,
    low_armed: bool,
    critical_armed: bool,
}

impl Detector {
    pub fn update(&mut self, next: Snapshot) -> Vec<SystemEvent> {
        use SystemEvent::*;
        let Some(prev) = self.last.replace(next.clone()) else {
            // Already low at startup: nothing *happened*, so stay quiet.
            let pct = next.battery.unwrap_or(100);
            self.low_armed = next.plugged() || pct > LOW;
            self.critical_armed = next.plugged() || pct > CRITICAL;
            return Vec::new();
        };
        let mut ev = Vec::new();

        match (prev.on_power, next.on_power) {
            (Some(false), Some(true)) => ev.push(ChargerConnected),
            (Some(true), Some(false)) => ev.push(ChargerDisconnected),
            _ => {}
        }

        // Battery alarms, with hysteresis so 20↔21% doesn't nag.
        if let Some(pct) = next.battery {
            if next.plugged() || pct >= LOW_REARM {
                self.low_armed = true;
            }
            if next.plugged() || pct >= CRITICAL_REARM {
                self.critical_armed = true;
            }
            if !next.plugged() {
                if pct <= CRITICAL && self.critical_armed {
                    ev.push(BatteryCritical(pct));
                    self.critical_armed = false;
                    self.low_armed = false;
                } else if pct <= LOW && self.low_armed {
                    ev.push(BatteryLow(pct));
                    self.low_armed = false;
                }
            }
        }

        match (prev.wifi_radio, next.wifi_radio) {
            (Some(false), Some(true)) => ev.push(WifiOn),
            (Some(true), Some(false)) => ev.push(WifiOff),
            _ => {}
        }
        match (prev.bt_radio, next.bt_radio) {
            (Some(false), Some(true)) => ev.push(BluetoothOn),
            (Some(true), Some(false)) => ev.push(BluetoothOff),
            _ => {}
        }
        ev
    }
}

/// Read the current state from a sysfs class directory (normally `/sys/class`).
pub fn read_snapshot(root: &Path) -> Snapshot {
    let mut s = Snapshot::default();

    // Power supplies.
    let mut adapters = Vec::new();
    let mut charging = false;
    for dir in entries(&root.join("power_supply")) {
        match read(&dir.join("type")).as_deref() {
            Some("Battery") if s.battery.is_none() => {
                // Skip peripherals (touchpad, mouse, stylus): they report scope=Device.
                if read(&dir.join("scope")).as_deref() == Some("Device") {
                    continue;
                }
                s.battery = read(&dir.join("capacity")).and_then(|c| c.parse().ok());
                charging = read(&dir.join("status")).as_deref() == Some("Charging");
            }
            Some("Mains" | "USB") => {
                adapters.push(read(&dir.join("online")).as_deref() == Some("1"))
            }
            _ => {}
        }
    }
    s.on_power = if adapters.is_empty() {
        charging.then_some(true)
    } else {
        Some(adapters.iter().any(|&on| on) || charging)
    };

    // Radios: on means neither soft- nor hard-blocked.
    for dir in entries(&root.join("rfkill")) {
        let on = read(&dir.join("soft")).as_deref() == Some("0")
            && read(&dir.join("hard")).as_deref() == Some("0");
        let slot = match read(&dir.join("type")).as_deref() {
            Some("wlan") => &mut s.wifi_radio,
            Some("bluetooth") => &mut s.bt_radio,
            _ => continue,
        };
        *slot = Some(slot.unwrap_or(false) || on);
    }
    s
}

/// Poll `root` every `interval` on a background thread and `send` any events.
/// Stops when `send` returns false (the UI has gone away).
pub fn spawn_watcher(
    root: PathBuf,
    interval: Duration,
    mut send: impl FnMut(Vec<SystemEvent>) -> bool + Send + 'static,
) {
    std::thread::Builder::new()
        .name("skipper-system".into())
        .spawn(move || {
            let mut detector = Detector::default();
            loop {
                let events = detector.update(read_snapshot(&root));
                if !events.is_empty() && !send(events) {
                    return;
                }
                std::thread::sleep(interval);
            }
        })
        .expect("spawn system watcher thread");
}

/// Demo mode: play every event in turn.
pub fn spawn_demo(
    every: Duration,
    mut send: impl FnMut(Vec<SystemEvent>) -> bool + Send + 'static,
) {
    use SystemEvent::*;
    let script = [
        ChargerConnected,
        ChargerDisconnected,
        WifiOff,
        WifiOn,
        BluetoothOff,
        BluetoothOn,
        BatteryLow(18),
        BatteryCritical(7),
    ];
    std::thread::Builder::new()
        .name("skipper-demo".into())
        .spawn(move || {
            for event in script.iter().cycle() {
                eprintln!("skipper demo: {event:?}");
                if !send(vec![*event]) {
                    return;
                }
                std::thread::sleep(every);
            }
        })
        .expect("spawn demo thread");
}

fn read(path: &Path) -> Option<String> {
    fs::read_to_string(path).ok().map(|s| s.trim().to_string())
}

fn entries(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = fs::read_dir(dir)
        .map(|rd| rd.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    v.sort();
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    /// A fake `/sys/class` tree.
    struct Fixture(PathBuf);

    impl Fixture {
        fn new(name: &str) -> Fixture {
            let root =
                std::env::temp_dir().join(format!("skipper-sys-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(&root).unwrap();
            Fixture(root)
        }
        fn file(&self, rel: &str, value: &str) -> &Self {
            let p = self.0.join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, format!("{value}\n")).unwrap();
            self
        }
        /// Shaped like the real laptop.
        fn laptop(name: &str) -> Fixture {
            let f = Fixture::new(name);
            f.file("power_supply/BAT0/type", "Battery")
                .file("power_supply/BAT0/capacity", "86")
                .file("power_supply/BAT0/status", "Discharging")
                .file("power_supply/hid-touchpad-battery/type", "Battery")
                .file("power_supply/hid-touchpad-battery/scope", "Device")
                .file("power_supply/hid-touchpad-battery/capacity", "0")
                .file("power_supply/ADP1/type", "Mains")
                .file("power_supply/ADP1/online", "0")
                .file("power_supply/ucsi-source-psy-1/type", "USB")
                .file("power_supply/ucsi-source-psy-1/online", "0")
                .file("rfkill/rfkill0/type", "bluetooth")
                .file("rfkill/rfkill0/soft", "0")
                .file("rfkill/rfkill0/hard", "0")
                .file("rfkill/rfkill1/type", "wlan")
                .file("rfkill/rfkill1/soft", "0")
                .file("rfkill/rfkill1/hard", "0");
            f
        }
    }

    fn snap() -> Snapshot {
        Snapshot {
            battery: Some(86),
            on_power: Some(false),
            wifi_radio: Some(true),
            bt_radio: Some(true),
        }
    }

    #[test]
    fn reads_laptop_like_tree() {
        let f = Fixture::laptop("laptop");
        assert_eq!(read_snapshot(&f.0), snap());
        f.file("power_supply/ucsi-source-psy-1/online", "1")
            .file("rfkill/rfkill0/soft", "1");
        let s = read_snapshot(&f.0);
        assert_eq!(s.on_power, Some(true));
        assert_eq!(s.bt_radio, Some(false));
    }

    #[test]
    fn snapshot_without_battery_or_radios() {
        let f = Fixture::new("empty");
        let s = read_snapshot(&f.0);
        assert_eq!(s, Snapshot::default());
        let mut d = Detector::default();
        assert!(d.update(s.clone()).is_empty());
        assert!(d.update(s).is_empty());
    }

    fn events(steps: &[Snapshot]) -> Vec<SystemEvent> {
        let mut d = Detector::default();
        steps.iter().flat_map(|s| d.update(s.clone())).collect()
    }

    #[test]
    fn first_snapshot_emits_nothing() {
        let low = Snapshot {
            battery: Some(5),
            ..snap()
        };
        assert!(events(&[low]).is_empty());
    }

    #[test]
    fn charger_events() {
        let plugged = Snapshot {
            on_power: Some(true),
            ..snap()
        };
        assert_eq!(
            events(&[snap(), plugged, snap()]),
            vec![
                SystemEvent::ChargerConnected,
                SystemEvent::ChargerDisconnected
            ]
        );
    }

    #[test]
    fn battery_low_then_critical() {
        let at = |n| Snapshot {
            battery: Some(n),
            ..snap()
        };
        assert_eq!(
            events(&[at(22), at(20), at(15), at(10), at(9)]),
            vec![
                SystemEvent::BatteryLow(20),
                SystemEvent::BatteryCritical(10)
            ]
        );
        assert_eq!(
            events(&[at(30), at(8)]),
            vec![SystemEvent::BatteryCritical(8)]
        );
        let charging = |n| Snapshot {
            battery: Some(n),
            on_power: Some(true),
            ..snap()
        };
        assert!(events(&[charging(25), charging(18)]).is_empty());
    }

    #[test]
    fn low_battery_has_hysteresis() {
        let at = |n| Snapshot {
            battery: Some(n),
            ..snap()
        };
        assert_eq!(
            events(&[
                at(21),
                at(20),
                at(21),
                at(20),
                at(22),
                at(20),
                at(23),
                at(20)
            ]),
            vec![SystemEvent::BatteryLow(20), SystemEvent::BatteryLow(20)],
            "re-arms only after climbing back to 23%"
        );
    }

    #[test]
    fn radio_on_off_events() {
        let wifi_off = Snapshot {
            wifi_radio: Some(false),
            ..snap()
        };
        let bt_off = Snapshot {
            bt_radio: Some(false),
            ..snap()
        };
        assert_eq!(
            events(&[snap(), wifi_off, snap(), bt_off, snap()]),
            vec![
                SystemEvent::WifiOff,
                SystemEvent::WifiOn,
                SystemEvent::BluetoothOff,
                SystemEvent::BluetoothOn,
            ]
        );
    }
}

#[cfg(test)]
mod live {
    /// Dev aid: `cargo test live_snapshot -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn live_snapshot() {
        eprintln!(
            "{:#?}",
            super::read_snapshot(std::path::Path::new("/sys/class"))
        );
    }
}
