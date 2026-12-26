//! The real runner on real git repositories, with a script standing in for Claude Code.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use skipper_brain::clock::SystemClock;
use skipper_brain::config::JobsConfig;
use skipper_brain::db;
use skipper_brain::jobs::Stage;
use skipper_brain::jobs::run::{Runner, start};
use skipper_brain::mind::{Mind, Settings};
use skipper_brain::panel::Wish;
use skipper_brain::server::{State, Timing};
use skipper_brain::token::Token;

struct Shop {
    dir: PathBuf,
    state: Arc<State>,
}

impl Drop for Shop {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn git(repo: &Path, args: &[&str]) -> String {
    let done = Command::new("git")
        .args(["-c", "user.name=T", "-c", "user.email=t@localhost"])
        .args(["-c", "commit.gpgSign=false"])
        .args(args)
        .current_dir(repo)
        .output()
        .unwrap();
    assert!(done.status.success(), "{args:?}: {done:?}");
    String::from_utf8(done.stdout).unwrap().trim().to_string()
}

const ANSWER: &str = r#"
echo '{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Read","input":{"file_path":"notes.txt"}}]}}'
echo '{"type":"result","subtype":"success","is_error":false,"result":"All done.","total_cost_usd":0.04}'
"#;

/// A shop with one repository, `thing`, and a model that runs `does` where it works.
fn shop(name: &str, does: &str, time: Duration) -> Shop {
    let dir = std::env::temp_dir().join(format!("skipper-jobs-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let repo = dir.join("repos/thing");
    std::fs::create_dir_all(&repo).unwrap();
    std::fs::create_dir_all(dir.join("scratch")).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("notes.txt"), "teh cat\n").unwrap();
    std::fs::write(repo.join(".gitignore"), ".env\n").unwrap();
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-q", "-m", "First words"]);
    // Neither of these is in git, so neither may be in the copy.
    std::fs::write(repo.join(".env"), "KEY=hush\n").unwrap();
    std::fs::write(repo.join("draft.txt"), "mine\n").unwrap();

    let program = dir.join("claude");
    let out = dir.display();
    let script = format!(
        "#!/bin/sh\nprintf '%s\\n' \"$@\" > {out}/args\npwd > {out}/pwd\nls -A > {out}/files\nasked=$(cat); printf %s \"$asked\" > {out}/input\n{does}\n{ANSWER}"
    );
    std::fs::write(&program, script).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();

    let settings = Settings {
        jobs: true,
        ..Default::default()
    };
    let database = db::open_in_memory().unwrap();
    let mut mind = Mind::new(database, Arc::new(SystemClock), settings, 1).unwrap();
    mind.set_repos(dir.join("repos"));
    let state = State::new(Token::new("s3cret"), 1, Timing::default(), mind);
    let mut runner = Runner::new(program.display().to_string(), &JobsConfig::default());
    runner.scratch = dir.join("scratch");
    runner.time = time;
    start(&state, runner, 3);
    Shop { dir, state }
}

impl Shop {
    fn repo(&self) -> PathBuf {
        self.dir.join("repos/thing")
    }

    fn read(&self, name: &str) -> String {
        std::fs::read_to_string(self.dir.join(name)).unwrap()
    }

    async fn say(&self, text: &str) -> String {
        self.state.panel_wish(Wish::Say(text.into())).await
    }

    async fn reaches(&self, id: i64, wanted: Stage) {
        for _ in 0..1000 {
            let job = self
                .state
                .jobs_view(Some(id), "")
                .open
                .map(|o| (o.job.state, o.report));
            if job.as_ref().is_some_and(|(state, _)| *state == wanted) {
                return;
            }
            let over = |s| matches!(s, Stage::Done | Stage::Ready | Stage::Failed);
            assert!(!job.as_ref().is_some_and(|(s, _)| over(*s)), "{job:?}");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("job {id} never got to {wanted:?}");
    }

    /// Nothing is left of the copy.
    fn swept(&self) -> bool {
        let mut left = std::fs::read_dir(self.dir.join("scratch")).unwrap();
        left.next().is_none()
    }
}

const LONG: Duration = Duration::from_secs(60);

#[tokio::test]
async fn a_fix_is_made_in_a_copy_and_kept_only_on_a_yes() {
    // It also tries to leave a hook behind.
    let does = "sed -i s/teh/the/ notes.txt; echo new > added.txt; mkdir -p .git/hooks; \
                printf '#!/bin/sh\\ntouch ../../hooked\\n' > .git/hooks/pre-commit; chmod +x .git/hooks/pre-commit";
    let shop = shop("fix", does, LONG);
    let repo = shop.repo();
    let before = git(&repo, &["status", "--porcelain", "--branch"]);
    shop.say("fix the typo in the notes in thing").await;
    shop.reaches(1, Stage::Ready).await;

    let files = shop.read("files");
    assert!(files.contains("notes.txt"));
    for private in [".env\n", "draft.txt", ".git\n"] {
        assert!(!files.contains(private), "{files}");
    }
    let args = shop.read("args");
    assert!(
        args.contains("--restricted") && !args.contains("typo"),
        "{args}"
    );
    assert!(args.contains("Read,Glob,Grep,Edit,Write\n") && !args.contains("Bash"));
    assert!(shop.read("input").contains("the typo in the notes"));
    assert!(shop.swept());

    let open = shop.state.jobs_view(Some(1), "").open.unwrap();
    assert_eq!(
        (open.report.as_str(), open.job.dollars),
        ("All done.", Some(0.04))
    );
    assert!(open.diff.contains("-teh cat\n+the cat"), "{}", open.diff);
    assert!(open.steps.iter().any(|(_, s)| s == "Read notes.txt"));
    // Until the yes, the repository knows nothing of it.
    assert_eq!(git(&repo, &["branch", "--format=%(refname:short)"]), "main");

    let said = shop.state.panel_wish(Wish::KeepJob(1)).await;
    assert!(said.contains("skipper/job-1"), "{said}");
    let kept = git(&repo, &["show", "skipper/job-1:notes.txt"]);
    assert_eq!(kept, "the cat");
    assert_eq!(
        git(&repo, &["rev-parse", "skipper/job-1~1"]),
        git(&repo, &["rev-parse", "main"])
    );
    assert_eq!(git(&repo, &["status", "--porcelain", "--branch"]), before);
    assert_eq!(
        std::fs::read_to_string(repo.join("notes.txt")).unwrap(),
        "teh cat\n"
    );
    assert!(!shop.dir.join("hooked").exists() && !shop.dir.join("scratch/hooked").exists());
    let again = shop.state.panel_wish(Wish::KeepJob(1)).await;
    assert!(again.contains("nothing"), "{again}");
}

#[tokio::test]
async fn a_fix_can_be_thrown_away_or_come_to_nothing() {
    let shop = shop(
        "drop",
        "[ -e ../../../once ] || echo x >> notes.txt; touch ../../../once",
        LONG,
    );
    shop.say("fix the end in thing").await;
    shop.reaches(1, Stage::Ready).await;
    shop.state.panel_wish(Wish::DropJob(1)).await;
    shop.reaches(1, Stage::Dropped).await;
    assert!(
        shop.state
            .panel_wish(Wish::KeepJob(1))
            .await
            .contains("nothing")
    );
    assert_eq!(
        git(&shop.repo(), &["branch", "--format=%(refname:short)"]),
        "main"
    );

    shop.say("fix the end in thing").await;
    shop.reaches(2, Stage::Done).await;
    shop.state.panel_wish(Wish::DeleteJob(2)).await;
    assert!(shop.state.jobs_view(Some(2), "").open.is_none());
}

#[tokio::test]
async fn a_catch_up_reads_and_research_gets_no_files() {
    let shop = shop("read", "", LONG);
    shop.say("catch me up on thing").await;
    shop.reaches(1, Stage::Done).await;
    let input = shop.read("input");
    assert!(
        input.contains("First words") && input.contains("notes.txt"),
        "{input}"
    );
    assert!(!input.contains("t@localhost"), "no names");
    assert!(shop.read("args").contains("Read,Glob,Grep\n"));

    shop.say("research the best desk").await;
    shop.reaches(2, Stage::Done).await;
    assert_eq!(shop.read("files"), "");
    assert_eq!(shop.read("input"), "the best desk");
    let args = shop.read("args");
    assert!(
        args.contains("WebSearch,WebFetch\n") && !args.contains("Read"),
        "{args}"
    );
    assert!(shop.swept());
}

#[tokio::test]
async fn stopping_one_ends_it_and_the_next_begins() {
    let does = r#"case "$asked" in one) touch ../../../once; exec sleep 30;; esac"#;
    let shop = shop("stop", does, LONG);
    shop.say("scout: research one").await;
    shop.say("scout: research two").await;
    while !shop.dir.join("once").exists() {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    shop.say("stop job").await;
    shop.reaches(1, Stage::Stopped).await;
    shop.reaches(2, Stage::Done).await;
    assert!(shop.swept());
}

#[tokio::test]
async fn too_long_is_a_failure() {
    let shop = shop("slow", "exec sleep 30", Duration::from_millis(300));
    shop.say("research one").await;
    shop.reaches(1, Stage::Failed).await;
    assert!(shop.swept());
}

#[tokio::test]
async fn three_at_once_each_in_a_copy_of_their_own() {
    // Each waits until all three have begun.
    let does = r#"echo "$asked" >> notes.txt; touch "../../../in-$$"
        until [ "$(ls -d ../../../in-* | wc -l)" -ge 3 ]; do sleep 0.02; done"#;
    let shop = shop("three", does, LONG);
    shop.say("fix the floor in thing").await;
    shop.say("fix the roof in thing").await;
    shop.say("scout: research walls").await;
    for (id, end) in [(1, Stage::Ready), (2, Stage::Ready), (3, Stage::Done)] {
        shop.reaches(id, end).await;
    }
    assert!(shop.swept());
    for (id, word, other) in [(1, "floor", "roof"), (2, "roof", "floor")] {
        shop.state.panel_wish(Wish::KeepJob(id)).await;
        let notes = format!("skipper/job-{id}:notes.txt");
        let notes = git(&shop.repo(), &["show", &notes]);
        assert!(notes.contains(word) && !notes.contains(other), "{notes}");
    }
    let view = shop.state.crew_view();
    assert!((view.used - 0.12).abs() < 1e-9, "{}", view.used);
    assert!(view.members.iter().all(|m| m.on.is_none()));
}

#[tokio::test]
async fn standing_orders_and_the_limit_reach_the_model() {
    let shop = shop("orders", "", LONG);
    let mut scout = shop.state.crew_view().members.remove(0).member;
    scout.orders = "Prices in dollars.".into();
    scout.dollars = 0.3;
    shop.state.panel_wish(Wish::SaveMember(scout)).await;
    shop.say("research desks").await;
    shop.reaches(1, Stage::Done).await;
    let input = shop.read("input");
    assert!(input.contains("Prices in dollars.") && input.ends_with("desks"));
    let args = shop.read("args");
    assert!(args.contains("--max-budget-usd\n0.3\n"), "{args}");
    assert!(!args.contains("Prices"), "others can see those");
}
