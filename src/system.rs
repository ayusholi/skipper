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
    pub battery_full: bool,
    pub on_power: Option<bool>,
    pub wifi_radio: Option<bool>,
    pub wifi_link: Option<bool>,
    pub bt_radio: Option<bool>,
    pub bt_devices: Option<usize>,
}

impl Snapshot {
    fn plugged(&self) -> bool {
        self.on_power == Some(true)
    }

    /// Every radio this machine has is switched off (needs at least two radios,
    /// otherwise it's just that one radio being turned off).
    fn airplane(&self) -> bool {
        let radios = [self.wifi_radio, self.bt_radio];
        let known: Vec<bool> = radios.into_iter().flatten().collect();
        known.len() >= 2 && known.iter().all(|on| !on)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SystemEvent {
    ChargerConnected,
    ChargerDisconnected,
    BatteryFull,
    BatteryLow(u8),
    BatteryCritical(u8),
    WifiConnected,
    WifiDisconnected,
    WifiRadioOn,
    WifiRadioOff,
    BluetoothOn,
    BluetoothOff,
    BluetoothDeviceConnected,
    BluetoothDeviceDisconnected,
    AirplaneOn,
    AirplaneOff,
}

/// Lasting battery worry, shown for as long as it's true.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BatteryMood {
    Low,
    Critical,
}

pub fn battery_mood(s: &Snapshot) -> Option<BatteryMood> {
    let pct = s.battery?;
    if s.plugged() {
        None
    } else if pct <= CRITICAL {
        Some(BatteryMood::Critical)
    } else if pct <= LOW {
        Some(BatteryMood::Low)
    } else {
        None
    }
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
            // Already low at startup: the mood shows it; don't also shout.
            let pct = next.battery.unwrap_or(100);
            self.low_armed = next.plugged() || pct > LOW;
            self.critical_armed = next.plugged() || pct > CRITICAL;
            return Vec::new();
        };
        let mut ev = Vec::new();

        // Power.
        match (prev.on_power, next.on_power) {
            (Some(false), Some(true)) => ev.push(ChargerConnected),
            (Some(true), Some(false)) => ev.push(ChargerDisconnected),
            _ => {}
        }
        if next.plugged() && next.battery_full && !prev.battery_full {
            ev.push(BatteryFull);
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

        // Radios. Airplane mode explains everything else that changed with it.
        match (prev.airplane(), next.airplane()) {
            (false, true) => {
                ev.push(AirplaneOn);
                return ev;
            }
            (true, false) => {
                ev.push(AirplaneOff);
                return ev;
            }
            _ => {}
        }
        let wifi_radio_off = prev.wifi_radio == Some(true) && next.wifi_radio == Some(false);
        let bt_radio_off = prev.bt_radio == Some(true) && next.bt_radio == Some(false);
        match (prev.wifi_radio, next.wifi_radio) {
            (Some(false), Some(true)) => ev.push(WifiRadioOn),
            (Some(true), Some(false)) => ev.push(WifiRadioOff),
            _ => {}
        }
        match (prev.wifi_link, next.wifi_link) {
            (Some(false), Some(true)) => ev.push(WifiConnected),
            (Some(true), Some(false)) if !wifi_radio_off => ev.push(WifiDisconnected),
            _ => {}
        }
        match (prev.bt_radio, next.bt_radio) {
            (Some(false), Some(true)) => ev.push(BluetoothOn),
            (Some(true), Some(false)) => ev.push(BluetoothOff),
            _ => {}
        }
        match (prev.bt_devices, next.bt_devices) {
            (Some(a), Some(b)) if b > a => ev.push(BluetoothDeviceConnected),
            (Some(a), Some(b)) if b < a && !bt_radio_off => ev.push(BluetoothDeviceDisconnected),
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
                let status = read(&dir.join("status")).unwrap_or_default();
                s.battery_full = status == "Full";
                charging = status == "Charging";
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

    // Wi-Fi link: any wireless interface that's up.
    let wifi: Vec<PathBuf> = entries(&root.join("net"))
        .into_iter()
        .filter(|d| d.join("wireless").is_dir())
        .collect();
    if !wifi.is_empty() {
        s.wifi_link = Some(
            wifi.iter()
                .any(|d| read(&d.join("operstate")).as_deref() == Some("up")),
        );
    }

    // Bluetooth connections show up as `hciN:handle`.
    let bt = root.join("bluetooth");
    if bt.is_dir() {
        let is_conn = |d: &PathBuf| {
            d.file_name()
                .is_some_and(|n| n.to_string_lossy().contains(':'))
        };
        s.bt_devices = Some(entries(&bt).iter().filter(|d| is_conn(d)).count());
    }
    s
}

/// Poll `root` every `interval` on a background thread. `send` gets every snapshot that
/// differs from the previous one, with the events it caused. Stops when `send` returns false.
pub fn spawn_watcher(
    root: PathBuf,
    interval: Duration,
    mut send: impl FnMut(Snapshot, Vec<SystemEvent>) -> bool + Send + 'static,
) {
    std::thread::Builder::new()
        .name("skipper-system".into())
        .spawn(move || {
            let mut detector = Detector::default();
            let mut last: Option<Snapshot> = None;
            loop {
                let snap = read_snapshot(&root);
                let events = detector.update(snap.clone());
                if (last.as_ref() != Some(&snap) || !events.is_empty())
                    && !send(snap.clone(), events)
                {
                    return;
                }
                last = Some(snap);
                std::thread::sleep(interval);
            }
        })
        .expect("spawn system watcher thread");
}

/// Demo mode: play every event in turn (with a matching snapshot so moods show too).
pub fn spawn_demo(
    every: Duration,
    mut send: impl FnMut(Snapshot, Vec<SystemEvent>) -> bool + Send + 'static,
) {
    use SystemEvent::*;
    let script = [
        ChargerConnected,
        BatteryFull,
        ChargerDisconnected,
        WifiDisconnected,
        WifiConnected,
        WifiRadioOff,
        WifiRadioOn,
        BluetoothDeviceConnected,
        BluetoothOff,
        BluetoothOn,
        AirplaneOn,
        AirplaneOff,
        BatteryLow(18),
        BatteryCritical(7),
    ];
    std::thread::Builder::new()
        .name("skipper-demo".into())
        .spawn(move || {
            for event in script.iter().cycle() {
                let battery = match event {
                    BatteryLow(n) | BatteryCritical(n) => *n,
                    _ => 80,
                };
                let snap = Snapshot {
                    battery: Some(battery),
                    on_power: Some(false),
                    ..Snapshot::default()
                };
                eprintln!("skipper demo: {event:?}");
                if !send(snap, vec![*event]) {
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
        fn dir(&self, rel: &str) -> &Self {
            fs::create_dir_all(self.0.join(rel)).unwrap();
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
                .file("rfkill/rfkill1/hard", "0")
                .dir("net/wlo1/wireless")
                .file("net/wlo1/operstate", "up")
                .file("net/enx0/operstate", "down")
                .dir("bluetooth/hci0")
                .dir("bluetooth/hci0:2048");
            f
        }
    }

    fn snap() -> Snapshot {
        Snapshot {
            battery: Some(86),
            battery_full: false,
            on_power: Some(false),
            wifi_radio: Some(true),
            wifi_link: Some(true),
            bt_radio: Some(true),
            bt_devices: Some(1),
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
            events(&[snap(), plugged.clone(), snap()]),
            vec![
                SystemEvent::ChargerConnected,
                SystemEvent::ChargerDisconnected
            ]
        );
        let full = Snapshot {
            battery: Some(100),
            battery_full: true,
            ..plugged.clone()
        };
        assert_eq!(
            events(&[plugged, full.clone(), full]),
            vec![SystemEvent::BatteryFull]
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
        // A big drop straight past both thresholds only shouts once.
        assert_eq!(
            events(&[at(30), at(8)]),
            vec![SystemEvent::BatteryCritical(8)]
        );
        // On power, a low number isn't an alarm.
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
    fn wifi_and_bluetooth_events() {
        let lost = Snapshot {
            wifi_link: Some(false),
            ..snap()
        };
        let two = Snapshot {
            bt_devices: Some(2),
            ..snap()
        };
        assert_eq!(
            events(&[snap(), lost, snap(), two, snap()]),
            vec![
                SystemEvent::WifiDisconnected,
                SystemEvent::WifiConnected,
                SystemEvent::BluetoothDeviceConnected,
                SystemEvent::BluetoothDeviceDisconnected,
            ]
        );
    }

    #[test]
    fn radio_off_suppresses_link_lost() {
        let wifi_off = Snapshot {
            wifi_radio: Some(false),
            wifi_link: Some(false),
            ..snap()
        };
        let bt_off = Snapshot {
            bt_radio: Some(false),
            bt_devices: Some(0),
            ..snap()
        };
        assert_eq!(events(&[snap(), wifi_off]), vec![SystemEvent::WifiRadioOff]);
        assert_eq!(
            events(&[snap(), bt_off, snap()]),
            vec![
                SystemEvent::BluetoothOff,
                SystemEvent::BluetoothOn,
                SystemEvent::BluetoothDeviceConnected
            ]
        );
    }

    #[test]
    fn airplane_suppresses_radio_events() {
        let plane = Snapshot {
            wifi_radio: Some(false),
            wifi_link: Some(false),
            bt_radio: Some(false),
            bt_devices: Some(0),
            ..snap()
        };
        assert_eq!(
            events(&[snap(), plane, snap()]),
            vec![SystemEvent::AirplaneOn, SystemEvent::AirplaneOff]
        );
    }

    #[test]
    fn battery_mood_levels() {
        let at = |n, power| Snapshot {
            battery: Some(n),
            on_power: Some(power),
            ..snap()
        };
        assert_eq!(battery_mood(&at(50, false)), None);
        assert_eq!(battery_mood(&at(20, false)), Some(BatteryMood::Low));
        assert_eq!(battery_mood(&at(10, false)), Some(BatteryMood::Critical));
        assert_eq!(battery_mood(&at(5, true)), None, "plugged in: no worries");
        assert_eq!(battery_mood(&Snapshot::default()), None);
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
