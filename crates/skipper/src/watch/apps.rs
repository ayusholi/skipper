//! Which X11 app windows exist, how long since each app was used, and what it holds
//! in memory. Under Wayland only XWayland windows are visible here.

use std::collections::{HashMap, HashSet};
use std::error::Error;
use std::time::{Duration, Instant};

use x11rb::connection::Connection;
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _, Window};
use x11rb::rust_connection::RustConnection;

use super::shell;
use crate::window::x11::open_display;

/// Less than this unused isn't worth mentioning.
const UNUSED: Duration = Duration::from_secs(60);
/// Parts of the desktop that show up as ordinary windows.
const DESKTOP: [&str; 4] = [
    "gnome-shell",
    "mutter-x11-frames",
    "com.desktop.ding",
    "ding",
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppWindow {
    pub id: u32,
    pub instance: String,
    pub class: String,
    pub title: String,
    pub pid: Option<u32>,
    /// Why it is never offered for closing, if so.
    pub ignored: Option<&'static str>,
    /// It takes a polite close request.
    pub closable: bool,
}

impl AppWindow {
    /// What windows of one app have in common.
    pub fn app(&self) -> String {
        self.class.to_lowercase()
    }
}

/// One look at the desktop.
#[derive(Clone, Debug, Default)]
pub struct Scan {
    pub windows: Vec<AppWindow>,
    pub active: Option<u32>,
    /// Memory in MB by `AppWindow::app`.
    pub memory: HashMap<String, u64>,
}

/// An app worth asking about.
#[derive(Clone, Debug, PartialEq)]
pub struct Offer {
    pub app: String,
    pub name: String,
    /// The one of its windows used last.
    pub window: u32,
    pub windows: usize,
    pub minutes: u64,
    pub mb: u64,
}

/// "org.gnome.Calculator" → "Calculator".
pub fn pretty_name(class: &str) -> String {
    let last = class.rsplit('.').next().unwrap_or(class);
    let mut chars = last.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => "Something".into(),
    }
}

/// Remembers when each window was last in use.
#[derive(Default)]
pub struct Tracker {
    used: HashMap<u32, Instant>,
    active: Option<u32>,
}

impl Tracker {
    /// The keyboard moved to `window` (None: to something X11 can't see).
    pub fn focus(&mut self, now: Instant, window: Option<u32>) {
        // Both ends of the switch were in use at this moment.
        for id in [self.active, window].into_iter().flatten() {
            self.used.insert(id, now);
        }
        self.active = window;
    }

    pub fn observe(&mut self, now: Instant, scan: &Scan) {
        // A window seen for the first time counts as used now: no history.
        for w in &scan.windows {
            self.used.entry(w.id).or_insert(now);
        }
        self.focus(now, scan.active);
        self.used
            .retain(|id, _| scan.windows.iter().any(|w| w.id == *id));
    }

    /// Every app that has sat unused for a while, biggest first. Which of them
    /// matter, and what to do about it, is the brain's business.
    pub fn idle_apps(&self, now: Instant, scan: &Scan) -> Vec<Offer> {
        let last_used = |w: &AppWindow| self.used.get(&w.id).copied();
        let in_front = scan
            .windows
            .iter()
            .find(|w| Some(w.id) == self.active)
            .map(AppWindow::app);
        let offerable = |w: &&AppWindow| w.ignored.is_none() && w.closable;
        let mut apps: Vec<Offer> = Vec::new();
        for w in scan.windows.iter().filter(offerable) {
            let app = w.app();
            if in_front.as_ref() == Some(&app) || apps.iter().any(|o| o.app == app) {
                continue;
            }
            // The app was last used when any of its windows was.
            let used = scan
                .windows
                .iter()
                .filter(|w| w.app() == app)
                .filter_map(last_used)
                .max();
            let mine: Vec<&AppWindow> = scan
                .windows
                .iter()
                .filter(offerable)
                .filter(|w| w.app() == app)
                .collect();
            let window = mine.iter().max_by_key(|w| last_used(w));
            let (Some(used), Some(window), Some(&mb)) = (used, window, scan.memory.get(&app))
            else {
                continue;
            };
            let unused = now.saturating_duration_since(used);
            if unused >= UNUSED {
                apps.push(Offer {
                    name: pretty_name(&w.class),
                    window: window.id,
                    windows: mine.len(),
                    minutes: unused.as_secs() / 60,
                    mb,
                    app,
                });
            }
        }
        apps.sort_by_key(|o| std::cmp::Reverse(o.mb));
        apps
    }
}

/// Resident memory of one process in kB, from the text of `/proc/<pid>/status`.
fn vm_rss_kb(status: &str) -> Option<u64> {
    let line = status.lines().find_map(|l| l.strip_prefix("VmRSS:"))?;
    line.split_whitespace().next()?.parse().ok()
}

/// The parent pid, from the text of `/proc/<pid>/stat`.
fn parent_pid(stat: &str) -> Option<u32> {
    let (_, after_name) = stat.rsplit_once(')')?;
    after_name.split_whitespace().nth(1)?.parse().ok()
}

/// `roots` and everything descended from them, not entering `others`.
fn family(
    roots: &HashSet<u32>,
    parents: &HashMap<u32, u32>,
    others: &HashSet<u32>,
) -> HashSet<u32> {
    let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
    for (&child, &parent) in parents {
        children.entry(parent).or_default().push(child);
    }
    let mut found = HashSet::new();
    let mut queue: Vec<u32> = roots.iter().copied().collect();
    while let Some(pid) = queue.pop() {
        if found.insert(pid) {
            let next = children.get(&pid).into_iter().flatten();
            queue.extend(next.filter(|&p| !others.contains(p)));
        }
    }
    found
}

/// Why a window is left alone, if it is.
fn ignored(
    window: &AppWindow,
    own_pid: u32,
    desktop: bool,
    normal: bool,
    never: &[String],
) -> Option<&'static str> {
    let is = |name: &str| {
        window.class.eq_ignore_ascii_case(name) || window.instance.eq_ignore_ascii_case(name)
    };
    if is("skipper") || window.pid == Some(own_pid) {
        Some("Skipper itself")
    } else if desktop || DESKTOP.into_iter().any(is) {
        Some("desktop")
    } else if !normal {
        Some("not a main window")
    } else if never.iter().any(|n| is(n)) {
        Some("never_flag")
    } else {
        None
    }
}

/// Memory per app, counting each window's process and its children.
fn memory(windows: &[AppWindow], own_pid: u32) -> HashMap<String, u64> {
    let parents: HashMap<u32, u32> = std::fs::read_dir("/proc")
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let pid: u32 = entry.ok()?.file_name().to_str()?.parse().ok()?;
            let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
            Some((pid, parent_pid(&stat)?))
        })
        .collect();
    let apps: HashSet<String> = windows.iter().map(AppWindow::app).collect();
    apps.into_iter()
        .filter_map(|app| {
            let pids = |mine: bool| -> HashSet<u32> {
                windows
                    .iter()
                    .filter(|w| (w.app() == app) == mine)
                    .filter_map(|w| w.pid)
                    .collect()
            };
            let roots = pids(true);
            let mut others = pids(false);
            others.insert(own_pid);
            let kb: u64 = family(&roots, &parents, &others)
                .iter()
                .filter_map(|pid| {
                    let status = std::fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
                    vm_rss_kb(&status)
                })
                .sum();
            (kb > 0).then_some((app, kb / 1024))
        })
        .collect()
}

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        UTF8_STRING,
        WM_PROTOCOLS,
        WM_DELETE_WINDOW,
        _NET_CLIENT_LIST,
        _NET_ACTIVE_WINDOW,
        _NET_WM_NAME,
        _NET_WM_PID,
        _NET_WM_STATE,
        _NET_WM_STATE_SKIP_TASKBAR,
        _NET_WM_WINDOW_TYPE,
        _NET_WM_WINDOW_TYPE_NORMAL,
        _NET_WM_WINDOW_TYPE_DESKTOP,
        _NET_WM_WINDOW_TYPE_DOCK,
    }
}

/// Our own connection for looking at other windows.
pub struct Reader {
    conn: RustConnection,
    root: Window,
    atoms: Atoms,
    never: Vec<String>,
}

impl Reader {
    pub fn open(never: Vec<String>) -> Result<Reader, Box<dyn Error>> {
        let (conn, screen) = open_display(None)?;
        let root = conn.setup().roots[screen].root;
        let atoms = Atoms::new(&conn)?.reply()?;
        Ok(Reader {
            conn,
            root,
            atoms,
            never,
        })
    }

    /// Fails only if the window list itself can't be read (the server is gone).
    pub fn scan(&self) -> Result<Scan, Box<dyn Error>> {
        if let Some(desktop) = shell::current() {
            return Ok(self.scan_shell(&desktop));
        }
        let a = &self.atoms;
        let list = self
            .conn
            .get_property(
                false,
                self.root,
                a._NET_CLIENT_LIST,
                AtomEnum::WINDOW,
                0,
                4096,
            )?
            .reply()?;
        let ids: Vec<u32> = list.value32().map(Iterator::collect).unwrap_or_default();
        let own_pid = std::process::id();
        let host = std::fs::read_to_string("/proc/sys/kernel/hostname").unwrap_or_default();
        let windows: Vec<AppWindow> = ids
            .into_iter()
            .map(|id| self.window(id, own_pid, host.trim()))
            .collect();
        let active = self
            .numbers(self.root, a._NET_ACTIVE_WINDOW, AtomEnum::WINDOW)
            .first()
            .copied()
            .filter(|&w| w != x11rb::NONE);
        let memory = memory(&windows, own_pid);
        Ok(Scan {
            windows,
            active,
            memory,
        })
    }

    /// The same from the GNOME add-on, which sees every window.
    fn scan_shell(&self, desktop: &shell::Desktop) -> Scan {
        let own_pid = std::process::id();
        let read = |w: &shell::Win| {
            let mut window = AppWindow {
                id: w.id,
                instance: w.name.clone(),
                class: w.class.clone(),
                title: String::new(),
                pid: u32::try_from(w.pid).ok().filter(|&p| p > 0),
                ignored: None,
                closable: w.closable,
            };
            window.ignored = ignored(&window, own_pid, false, true, &self.never);
            window
        };
        let windows: Vec<AppWindow> = desktop.windows.iter().map(read).collect();
        let memory = memory(&windows, own_pid);
        Scan {
            windows,
            active: desktop.front,
            memory,
        }
    }

    /// A window that vanishes while being read just comes out blank.
    fn window(&self, id: u32, own_pid: u32, host: &str) -> AppWindow {
        let a = &self.atoms;
        let class = self.bytes(id, AtomEnum::WM_CLASS.into(), AtomEnum::STRING.into());
        let mut parts = class
            .split(|&b| b == 0)
            .map(|p| String::from_utf8_lossy(p).into_owned());
        let instance = parts.next().unwrap_or_default();
        let class = parts.next().unwrap_or_default();
        let mut title = self.bytes(id, a._NET_WM_NAME, a.UTF8_STRING);
        if title.is_empty() {
            title = self.bytes(id, AtomEnum::WM_NAME.into(), AtomEnum::STRING.into());
        }
        let machine = self.bytes(
            id,
            AtomEnum::WM_CLIENT_MACHINE.into(),
            AtomEnum::STRING.into(),
        );
        // A remote program's pid means nothing here.
        let local = machine.is_empty() || machine == host.as_bytes();
        let pid = self
            .numbers(id, a._NET_WM_PID, AtomEnum::CARDINAL)
            .first()
            .copied()
            .filter(|_| local);
        let types = self.numbers(id, a._NET_WM_WINDOW_TYPE, AtomEnum::ATOM);
        let state = self.numbers(id, a._NET_WM_STATE, AtomEnum::ATOM);
        let transient = !self
            .numbers(id, AtomEnum::WM_TRANSIENT_FOR.into(), AtomEnum::WINDOW)
            .is_empty();
        let desktop = types.contains(&a._NET_WM_WINDOW_TYPE_DESKTOP)
            || types.contains(&a._NET_WM_WINDOW_TYPE_DOCK);
        let normal = !transient
            && (types.is_empty() || types.contains(&a._NET_WM_WINDOW_TYPE_NORMAL))
            && !state.contains(&a._NET_WM_STATE_SKIP_TASKBAR);
        let mut window = AppWindow {
            id,
            instance,
            class,
            title: String::from_utf8_lossy(&title).into_owned(),
            pid,
            ignored: None,
            closable: self
                .numbers(id, a.WM_PROTOCOLS, AtomEnum::ATOM)
                .contains(&a.WM_DELETE_WINDOW),
        };
        window.ignored = ignored(&window, own_pid, desktop, normal, &self.never);
        window
    }

    fn numbers(&self, window: Window, atom: u32, kind: AtomEnum) -> Vec<u32> {
        self.conn
            .get_property(false, window, atom, kind, 0, 1024)
            .ok()
            .and_then(|c| c.reply().ok())
            .and_then(|r| r.value32().map(|v| v.collect()))
            .unwrap_or_default()
    }

    fn bytes(&self, window: Window, atom: u32, kind: u32) -> Vec<u8> {
        self.conn
            .get_property(false, window, atom, kind, 0, 1024)
            .ok()
            .and_then(|c| c.reply().ok())
            .map(|r| r.value)
            .unwrap_or_default()
    }
}

/// How much of the desktop X11 can see, said once so the gap is visible.
pub fn describe_view(scan: &Scan) -> String {
    let session = std::env::var("XDG_SESSION_TYPE").unwrap_or_else(|_| "unknown".into());
    let others = scan
        .windows
        .iter()
        .filter(|w| w.ignored != Some("Skipper itself"))
        .count();
    let gap = if shell::present() {
        " The GNOME add-on shows them all."
    } else if session == "wayland" {
        " Only XWayland apps show up; native Wayland apps are invisible to this."
    } else {
        ""
    };
    format!("session type: {session}; windows found (not counting Skipper): {others}.{gap}")
}

/// Scan now and then every `every`, until `send` returns false.
pub fn spawn(
    never: Vec<String>,
    every: Duration,
    mut send: impl FnMut(Scan) -> bool + Send + 'static,
) {
    let spawned = std::thread::Builder::new()
        .name("skipper-apps".into())
        .spawn(move || {
            let reader = match Reader::open(never) {
                Ok(r) => r,
                Err(e) => return log!("app watcher can't start: {e}"),
            };
            let mut first = true;
            loop {
                match reader.scan() {
                    Ok(scan) => {
                        if std::mem::take(&mut first) {
                            log!("{}", describe_view(&scan));
                        }
                        if !send(scan) {
                            return;
                        }
                    }
                    Err(e) => return log!("app watcher stopped: {e}"),
                }
                std::thread::sleep(every);
            }
        });
    if let Err(e) = spawned {
        log!("couldn't start the app watcher: {e}");
    }
}

/// `--list-windows`: what the watcher sees, right now. Titles are printed, never logged.
pub fn print_windows(never: Vec<String>) {
    let scan = match Reader::open(never).and_then(|r| r.scan()) {
        Ok(s) => s,
        Err(e) => return println!("can't read the windows: {e}"),
    };
    println!("{}", describe_view(&scan));
    for w in &scan.windows {
        let mb = scan.memory.get(&w.app());
        println!(
            "{:#010x}{} class={:?} pid={} app_memory={} closable={} {} title={:?}",
            w.id,
            if scan.active == Some(w.id) {
                " *"
            } else {
                "  "
            },
            w.class,
            w.pid.map_or("?".into(), |p| p.to_string()),
            mb.map_or("?".into(), |m| format!("{m}MB")),
            w.closable,
            w.ignored
                .map_or("watched".into(), |why| format!("ignored ({why})")),
            w.title,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: Duration = Duration::from_secs(60);

    fn window(id: u32, class: &str) -> AppWindow {
        AppWindow {
            id,
            instance: class.to_lowercase(),
            class: class.into(),
            pid: Some(id * 100),
            closable: true,
            ..Default::default()
        }
    }

    fn scan(windows: Vec<AppWindow>, active: Option<u32>, mb: &[(&str, u64)]) -> Scan {
        Scan {
            windows,
            active,
            memory: mb.iter().map(|(a, m)| (a.to_string(), *m)).collect(),
        }
    }

    fn two_apps(active: Option<u32>) -> Scan {
        scan(
            vec![window(1, "Editor"), window(2, "Mail")],
            active,
            &[("editor", 500), ("mail", 900)],
        )
    }

    fn summary(found: &[Offer]) -> Vec<(&str, u64, u64)> {
        found
            .iter()
            .map(|o| (o.name.as_str(), o.minutes, o.mb))
            .collect()
    }

    #[test]
    fn reports_every_unused_app_biggest_first_whatever_its_size() {
        let t0 = Instant::now();
        let mut t = Tracker::default();
        t.observe(t0, &two_apps(None));
        assert!(t.idle_apps(t0 + MIN / 2, &two_apps(None)).is_empty());
        let found = t.idle_apps(t0 + MIN * 3, &two_apps(None));
        assert_eq!(summary(&found), [("Mail", 3, 900), ("Editor", 3, 500)]);
        // Said again next time: remembering that is the brain's job.
        assert_eq!(t.idle_apps(t0 + MIN * 3, &two_apps(None)), found);
    }

    #[test]
    fn the_app_in_front_is_not_idle_and_leaving_it_starts_the_clock() {
        let t0 = Instant::now();
        let mut t = Tracker::default();
        t.observe(t0, &two_apps(Some(2)));
        let found = t.idle_apps(t0 + MIN * 30, &two_apps(Some(2)));
        assert_eq!(summary(&found), [("Editor", 30, 500)]);
        t.focus(t0 + MIN * 30, None);
        let found = t.idle_apps(t0 + MIN * 35, &two_apps(None));
        assert_eq!(summary(&found), [("Mail", 5, 900), ("Editor", 35, 500)]);
    }

    #[test]
    fn using_any_window_of_an_app_keeps_the_whole_app_fresh() {
        let t0 = Instant::now();
        let mut dialog = window(3, "Editor");
        dialog.ignored = Some("dialog");
        let s = scan(vec![window(1, "Editor"), dialog], None, &[("editor", 800)]);
        let mut t = Tracker::default();
        t.observe(t0, &s);
        t.focus(t0 + MIN * 15, Some(3));
        t.focus(t0 + MIN * 16, None);
        let found = t.idle_apps(t0 + MIN * 30, &s);
        assert_eq!(summary(&found), [("Editor", 14, 800)]);
        assert_eq!(
            (found[0].window, found[0].windows),
            (1, 1),
            "never the dialog"
        );
    }

    #[test]
    fn ignored_or_uncloseable_windows_are_never_reported() {
        let t0 = Instant::now();
        let (mut a, mut b) = (window(1, "Editor"), window(2, "Mail"));
        a.ignored = Some("never_flag");
        b.closable = false;
        let s = scan(vec![a, b], None, &[("editor", 500), ("mail", 900)]);
        let mut t = Tracker::default();
        t.observe(t0, &s);
        assert!(t.idle_apps(t0 + MIN * 60, &s).is_empty());
    }

    #[test]
    fn reasons_for_leaving_a_window_alone() {
        let never = vec!["spotify".to_string()];
        let why = |w: &AppWindow, desktop, normal| ignored(w, 100, desktop, normal, &never);
        assert_eq!(
            why(&window(1, "Skipper"), false, true),
            Some("Skipper itself")
        );
        let mut own = window(2, "Other");
        own.pid = Some(100);
        assert_eq!(why(&own, false, true), Some("Skipper itself"));
        assert_eq!(why(&window(3, "Gnome-shell"), false, true), Some("desktop"));
        assert_eq!(why(&window(3, "Anything"), true, true), Some("desktop"));
        assert_eq!(
            why(&window(3, "Anything"), false, false),
            Some("not a main window")
        );
        assert_eq!(why(&window(3, "Spotify"), false, true), Some("never_flag"));
        assert_eq!(why(&window(3, "Editor"), false, true), None);
    }

    #[test]
    fn names_are_readable() {
        for (class, name) in [
            ("org.gnome.Calculator", "Calculator"),
            ("gimp", "Gimp"),
            ("Code", "Code"),
            ("", "Something"),
        ] {
            assert_eq!(pretty_name(class), name);
        }
    }

    #[test]
    fn reads_proc_text() {
        assert_eq!(vm_rss_kb("Name:\tx\nVmRSS:\t  20480 kB\n"), Some(20480));
        assert_eq!(vm_rss_kb("Name:\tkthread\n"), None);
        // The command name may hold spaces and brackets.
        assert_eq!(parent_pid("42 (a) b (c) S 7 42 42 0"), Some(7));
        assert_eq!(parent_pid("junk"), None);
    }

    #[test]
    fn children_count_unless_they_are_another_app() {
        let parents = HashMap::from([(2, 1), (3, 2), (4, 1), (5, 4), (6, 99)]);
        let got = family(&HashSet::from([1]), &parents, &HashSet::from([4]));
        assert_eq!(got, HashSet::from([1, 2, 3]));
    }
}
