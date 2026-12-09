//! What you seem to be working on: the git repo touched most recently in the
//! configured folders. Read straight from `.git`, without running git.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use skipper_protocol::Repo;

/// Only the end of a long reflog is read.
const REFLOG_TAIL: u64 = 64 * 1024;
/// Commit subjects are cut to this many characters.
const SUBJECT_MAX: usize = 60;
/// Files in `.git` that change when you work in the repo.
const TOUCHED_BY: [&str; 5] = ["index", "HEAD", "logs/HEAD", "FETCH_HEAD", "ORIG_HEAD"];

/// `~/Developer` → `/home/you/Developer`. Without a home folder, `~` paths are skipped.
pub fn expand(dir: &str, home: Option<&Path>) -> Option<PathBuf> {
    match dir.strip_prefix("~/") {
        Some(rest) => Some(home?.join(rest)),
        None if dir == "~" => home.map(Path::to_path_buf),
        None => Some(PathBuf::from(dir)),
    }
}

/// The repo touched last among `dirs` and their immediate subfolders.
pub fn latest_repo(dirs: &[PathBuf], now: SystemTime) -> Option<Repo> {
    let mut best: Option<(SystemTime, PathBuf, PathBuf)> = None;
    for dir in dirs {
        let children = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path());
        for candidate in std::iter::once(dir.clone()).chain(children) {
            let Some(git) = git_dir(&candidate) else {
                continue;
            };
            let Some(touched) = touched(&git) else {
                continue;
            };
            if best.as_ref().is_none_or(|(t, _, _)| touched > *t) {
                best = Some((touched, candidate, git));
            }
        }
    }
    let (touched, repo, git) = best?;
    let name = repo.file_name()?.to_string_lossy().into_owned();
    Some(Repo {
        name,
        branch: branch(&git),
        last_commit: last_commit(&git),
        minutes_ago: now.duration_since(touched).map_or(0, |d| d.as_secs() / 60),
    })
}

/// `.git` as a folder, or the folder a `.git` file points to (worktrees, submodules).
fn git_dir(repo: &Path) -> Option<PathBuf> {
    let dot = repo.join(".git");
    let meta = std::fs::metadata(&dot).ok()?;
    if meta.is_dir() {
        return Some(dot);
    }
    let text = std::fs::read_to_string(&dot).ok()?;
    let target = text.trim().strip_prefix("gitdir:")?.trim();
    let target = repo.join(target);
    target.is_dir().then_some(target)
}

fn touched(git: &Path) -> Option<SystemTime> {
    TOUCHED_BY
        .iter()
        .filter_map(|f| std::fs::metadata(git.join(f)).ok()?.modified().ok())
        .max()
}

fn branch(git: &Path) -> Option<String> {
    let head = std::fs::read_to_string(git.join("HEAD")).ok()?;
    branch_from_head(&head)
}

/// "ref: refs/heads/main" → "main". A detached HEAD has no branch.
pub fn branch_from_head(head: &str) -> Option<String> {
    let name = head.trim().strip_prefix("ref: refs/heads/")?;
    (!name.is_empty()).then(|| name.to_string())
}

fn last_commit(git: &Path) -> Option<String> {
    let mut file = File::open(git.join("logs/HEAD")).ok()?;
    let len = file.metadata().ok()?.len();
    file.seek(SeekFrom::Start(len.saturating_sub(REFLOG_TAIL)))
        .ok()?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).ok()?;
    subject_from_reflog(&String::from_utf8_lossy(&bytes))
}

/// The subject of the newest commit in a reflog. Checkouts, resets and the
/// like are passed over. Names and emails in it are never read.
pub fn subject_from_reflog(reflog: &str) -> Option<String> {
    reflog.lines().rev().find_map(|line| {
        let (_, message) = line.split_once('\t')?;
        let (kind, subject) = message.split_once(": ")?;
        let is_commit = kind == "commit" || kind.starts_with("commit (");
        let subject = subject.trim();
        (is_commit && !subject.is_empty()).then(|| clip(subject))
    })
}

fn clip(text: &str) -> String {
    if text.chars().count() <= SUBJECT_MAX {
        return text.to_string();
    }
    let cut: String = text.chars().take(SUBJECT_MAX - 3).collect();
    format!("{}...", cut.trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    const REFLOG: &str = "\
0000 aaaa A <a@x> 1700000000 +0000\tcommit (initial): first
aaaa bbbb A <a@x> 1700000100 +0000\tcommit: feat: wave hello
bbbb bbbb A <a@x> 1700000200 +0000\tcheckout: moving from main to wip
";

    #[test]
    fn the_newest_commit_subject_skips_checkouts() {
        assert_eq!(
            subject_from_reflog(REFLOG).as_deref(),
            Some("feat: wave hello")
        );
        let amended = "a b A <a@x> 1 +0000\tcommit (amend): fix: typo\n";
        assert_eq!(subject_from_reflog(amended).as_deref(), Some("fix: typo"));
        assert_eq!(
            subject_from_reflog("a b A <a@x> 1 +0000\treset: moving"),
            None
        );
        assert_eq!(subject_from_reflog(""), None);
    }

    #[test]
    fn long_subjects_are_cut() {
        let long = format!("a b A <a@x> 1 +0000\tcommit: {}\n", "y".repeat(100));
        let got = subject_from_reflog(&long).unwrap();
        assert_eq!(got.chars().count(), SUBJECT_MAX);
        assert!(got.ends_with("..."));
    }

    #[test]
    fn branch_names() {
        assert_eq!(
            branch_from_head("ref: refs/heads/feature/x\n").as_deref(),
            Some("feature/x")
        );
        assert_eq!(branch_from_head("4f2c9a0d\n"), None);
    }

    #[test]
    fn home_is_expanded() {
        let home = Path::new("/home/me");
        assert_eq!(
            expand("~/Developer", Some(home)),
            Some(PathBuf::from("/home/me/Developer"))
        );
        assert_eq!(expand("/srv/code", None), Some(PathBuf::from("/srv/code")));
        assert_eq!(expand("~/Developer", None), None);
    }

    fn fake_repo(root: &Path, name: &str, head: &str, reflog: &str) -> PathBuf {
        let git = root.join(name).join(".git");
        std::fs::create_dir_all(git.join("logs")).unwrap();
        std::fs::write(git.join("HEAD"), head).unwrap();
        std::fs::write(git.join("logs/HEAD"), reflog).unwrap();
        git
    }

    #[test]
    fn finds_the_repo_touched_last() {
        let root = std::env::temp_dir().join(format!("skipper-work-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        fake_repo(&root, "old", "ref: refs/heads/main\n", REFLOG);
        // Not a repo at all.
        std::fs::create_dir_all(root.join("notes")).unwrap();
        let git = fake_repo(&root, "skipper", "ref: refs/heads/wip\n", REFLOG);
        // Touched a little after the other one.
        let later = SystemTime::now() + Duration::from_secs(5);
        File::options()
            .write(true)
            .open(git.join("HEAD"))
            .unwrap()
            .set_modified(later)
            .unwrap();

        let found = latest_repo(
            std::slice::from_ref(&root),
            later + Duration::from_secs(600),
        )
        .unwrap();
        assert_eq!(found.name, "skipper");
        assert_eq!(found.branch.as_deref(), Some("wip"));
        assert_eq!(found.last_commit.as_deref(), Some("feat: wave hello"));
        assert_eq!(found.minutes_ago, 10);

        assert!(latest_repo(&[root.join("missing")], later).is_none());
        std::fs::remove_dir_all(&root).unwrap();
    }
}
