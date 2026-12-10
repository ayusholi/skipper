//! Opening a web address or an app because the brain asked. Only those two things:
//! never a command line, and never a scheme that could run something.

use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const MAX_URL: usize = 2048;
/// A launcher still running after this has done its job.
const LAUNCH_WAIT: Duration = Duration::from_secs(5);

/// Where desktop entries live, the user's own first.
pub fn data_dirs() -> Vec<PathBuf> {
    let home = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")));
    let system = std::env::var_os("XDG_DATA_DIRS")
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    home.into_iter()
        .chain(std::env::split_paths(&system))
        .collect()
}

/// Run `program argument` on the side and report how it went.
pub fn launch(
    program: &'static str,
    argument: String,
    done: impl FnOnce(Result<(), String>) + Send + 'static,
) {
    let run = move || -> Result<(), String> {
        let mut child = Command::new(program)
            .arg(argument)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            // What it opens must outlive Skipper's terminal.
            .process_group(0)
            .spawn()
            .map_err(|e| format!("couldn't run {program}: {e}"))?;
        let started = Instant::now();
        while started.elapsed() < LAUNCH_WAIT {
            match child.try_wait() {
                Ok(Some(status)) if status.success() => return Ok(()),
                Ok(Some(status)) => return Err(format!("{program} failed: {status}")),
                Ok(None) => std::thread::sleep(Duration::from_millis(50)),
                Err(e) => return Err(e.to_string()),
            }
        }
        // Still going: reap it whenever it ends, so no zombie is left.
        std::thread::spawn(move || child.wait());
        Ok(())
    };
    let spawned = std::thread::Builder::new()
        .name("skipper-open".into())
        .spawn(move || done(run()));
    if let Err(e) = spawned {
        log!("couldn't start {program}: {e}");
    }
}

/// A web or mail address with nothing odd in it.
pub fn safe_url(url: &str) -> bool {
    if url.len() > MAX_URL || url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return false;
    }
    let lower = url.to_ascii_lowercase();
    ["https://", "http://", "mailto:"].iter().any(|scheme| {
        lower
            .strip_prefix(scheme)
            .is_some_and(|rest| !rest.is_empty() && !rest.starts_with('/'))
    })
}

/// The id of an installed desktop entry named `app` (with or without `.desktop`).
pub fn desktop_entry(app: &str, data_dirs: &[PathBuf]) -> Option<String> {
    let id = app.strip_suffix(".desktop").unwrap_or(app);
    let plain = |c: char| c.is_ascii_alphanumeric() || "._-".contains(c);
    if id.is_empty() || id.starts_with(['-', '.']) || !id.chars().all(plain) {
        return None;
    }
    let file = format!("{id}.desktop");
    data_dirs
        .iter()
        .any(|dir| dir.join("applications").join(&file).is_file())
        .then(|| id.to_string())
}

/// An installed app, as found by name.
#[derive(Clone, Debug, PartialEq)]
pub struct App {
    pub id: String,
    pub name: String,
    /// `StartupWMClass`, if the entry gives one.
    pub class: Option<String>,
}

/// The app the user means by `wanted`: its id, its name, or whole words of
/// either ("brave" for "Brave Web Browser"). The closest fit wins.
pub fn find_app(wanted: &str, data_dirs: &[PathBuf]) -> Option<App> {
    let wanted = wanted.to_lowercase();
    // "vs code" is how people say it; the entry says "Visual Studio Code".
    let wanted = if wanted == "vs code" || wanted == "vscode" {
        "visual studio code".to_string()
    } else {
        wanted
    };
    let words: Vec<&str> = wanted.split_whitespace().collect();
    if words.is_empty() {
        return None;
    }
    let mut seen = std::collections::HashSet::new();
    let mut best: Option<((u8, usize, String), App)> = None;
    for dir in data_dirs {
        let Ok(files) = std::fs::read_dir(dir.join("applications")) else {
            continue;
        };
        for path in files.flatten().map(|f| f.path()) {
            let Some(id) = path
                .file_name()
                .and_then(|n| n.to_str())
                .and_then(|n| n.strip_suffix(".desktop"))
            else {
                continue;
            };
            // An earlier folder's entry replaces a later one's.
            if !seen.insert(id.to_string()) || desktop_entry(id, data_dirs).is_none() {
                continue;
            }
            let Some(app) = read_entry(id, &path) else {
                continue;
            };
            let name = app.name.to_lowercase();
            let id = id.to_lowercase();
            let mut parts: Vec<&str> = name.split_whitespace().collect();
            let rank = if id == wanted || name == wanted {
                0
            } else if id.rsplit(['.', '_']).next() == Some(wanted.as_str()) {
                1
            } else {
                parts.extend(id.split(['.', '_', '-']));
                if !words.iter().all(|w| parts.contains(w)) {
                    continue;
                }
                2
            };
            let key = (rank, name.len(), id);
            if best.as_ref().is_none_or(|(held, _)| key < *held) {
                best = Some((key, app));
            }
        }
    }
    best.map(|(_, app)| app)
}

/// None for entries that aren't shown in the app grid.
fn read_entry(id: &str, path: &std::path::Path) -> Option<App> {
    let text = std::fs::read_to_string(path).ok()?;
    let (mut name, mut class) = (None, None);
    let main = text
        .lines()
        .map(str::trim)
        .skip_while(|l| *l != "[Desktop Entry]")
        .skip(1)
        .take_while(|l| !l.starts_with('['));
    for line in main {
        match line.split_once('=') {
            Some(("Name", v)) => name = Some(v.to_string()),
            Some(("StartupWMClass", v)) => class = Some(v.to_string()),
            Some(("NoDisplay" | "Hidden", "true")) => return None,
            _ => {}
        }
    }
    Some(App {
        id: id.to_string(),
        name: name?,
        class,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_web_and_mail_addresses() {
        for good in [
            "https://example.com/a?b=1#c",
            "http://localhost:3000",
            "HTTPS://Example.com",
            "mailto:someone@example.com",
        ] {
            assert!(safe_url(good), "{good}");
        }
        for bad in [
            "",
            "https://",
            "mailto:",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "ssh://host",
            "/usr/bin/true",
            "--help",
            "https://a b",
            "https://a\nb",
            "notion://x",
        ] {
            assert!(!safe_url(bad), "{bad:?}");
        }
        assert!(!safe_url(&format!("https://{}", "a".repeat(3000))));
    }

    #[test]
    fn apps_are_found_by_the_name_people_use() {
        let dir = std::env::temp_dir().join(format!("skipper-find-{}", std::process::id()));
        let apps = dir.join("applications");
        std::fs::create_dir_all(&apps).unwrap();
        let entry = |id: &str, body: &str| {
            let text = format!("[Desktop Entry]\n{body}\n[Desktop Action new]\nName=New Window\n");
            std::fs::write(apps.join(format!("{id}.desktop")), text).unwrap();
        };
        entry(
            "brave_brave",
            "Name=Brave Web Browser\nStartupWMClass=brave-browser",
        );
        entry("org.gnome.Terminal", "Name=Terminal");
        entry("code_code", "Name=Visual Studio Code\nStartupWMClass=Code");
        entry(
            "code_code-url-handler",
            "Name=Visual Studio Code - URL Handler\nNoDisplay=true",
        );
        let dirs = [dir.clone()];
        let id = |name| find_app(name, &dirs).map(|a| a.id);
        assert_eq!(id("brave").as_deref(), Some("brave_brave"));
        assert_eq!(id("terminal").as_deref(), Some("org.gnome.Terminal"));
        assert_eq!(id("code").as_deref(), Some("code_code"));
        assert_eq!(id("visual studio code").as_deref(), Some("code_code"));
        assert_eq!(id("vs code").as_deref(), Some("code_code"));
        assert_eq!(
            id("org.gnome.Terminal").as_deref(),
            Some("org.gnome.Terminal")
        );
        for missing in ["chrome", "new window", "url handler", "bra", ""] {
            assert_eq!(id(missing), None, "{missing:?}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn only_installed_apps_by_id() {
        let dir = std::env::temp_dir().join(format!("skipper-open-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("applications")).unwrap();
        std::fs::write(dir.join("applications/org.example.Calc.desktop"), "").unwrap();
        let dirs = [dir.clone()];
        let found = Some("org.example.Calc".to_string());
        assert_eq!(desktop_entry("org.example.Calc", &dirs), found);
        assert_eq!(desktop_entry("org.example.Calc.desktop", &dirs), found);
        for bad in [
            "",
            "missing",
            "../applications/org.example.Calc",
            "-x",
            "a b",
            "rm -rf ~",
        ] {
            assert_eq!(desktop_entry(bad, &dirs), None, "{bad:?}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}
