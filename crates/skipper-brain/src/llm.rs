//! The one place that talks to a language model. To use another one, such as a model on
//! your own server, change [`ask`]: text in, text out. [`work`] is the same with tools, for jobs.
//!
//! What may be sent is decided in `mind/voice.rs` and, for jobs, in `jobs/run.rs`, not here.

use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;

use serde_json::Value;
use skipper_protocol::TOKEN_ENV;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;

use crate::server::State;

/// How much of an error goes in the log.
const SHOWN: usize = 200;

#[derive(Clone, Debug)]
pub struct Model {
    /// The Claude Code program.
    pub program: String,
    pub name: String,
}

/// Answers what the mind wants to know, one at a time, for as long as the server runs.
pub async fn worker(state: Arc<State>, model: Model) {
    loop {
        let request = state.next_request().await;
        let asked = ask(&model, request.system, &request.prompt);
        let answer = match tokio::time::timeout(request.patience, asked).await {
            Ok(answer) => answer,
            Err(_) => Err(format!("no answer in {} s", request.patience.as_secs())),
        };
        state.answered(request.id, answer);
    }
}

/// Ask Claude Code, with no tools, none of the user's settings or plugins, and nothing
/// saved. `system` is visible to other programs while it runs; `prompt` is not.
async fn ask(model: &Model, system: &str, prompt: &str) -> Result<String, String> {
    // It tells the model which folder it's in, so that mustn't name anyone.
    let folder = std::env::temp_dir().join("skipper");
    std::fs::create_dir_all(&folder).map_err(|e| format!("no folder to run in: {e}"))?;
    let mut child = Command::new(&model.program)
        .args(["-p", "--model", &model.name, "--effort", "low"])
        .args(["--safe-mode", "--tools", "", "--strict-mcp-config"])
        .args(["--no-session-persistence", "--system-prompt", system])
        .current_dir(folder)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        // Given up on: stopped too.
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("can't run {}: {e}", model.program))?;
    if let Some(mut input) = child.stdin.take() {
        // If it has already quit, its own error says more than this one.
        let _ = input.write_all(prompt.as_bytes()).await;
    }
    let done = child.wait_with_output().await.map_err(|e| e.to_string())?;
    let said = String::from_utf8_lossy(&done.stdout);
    if done.status.success() {
        return Ok(said.trim().to_string());
    }
    let error = String::from_utf8_lossy(&done.stderr);
    let error = if error.trim().is_empty() { said } else { error };
    let error: String = error.trim().chars().take(SHOWN).collect();
    Err(format!("{}: {error}", done.status))
}

/// What a job may touch. None of them gets a shell.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reach {
    /// The web, and no files.
    Web,
    /// Reading the files in its folder.
    Read,
    /// Changing them too.
    Edit,
}

impl Reach {
    fn arguments(self) -> &'static [&'static str] {
        match self {
            // Named one by one, as nothing else is allowed without asking. Not this machine's own pages.
            Reach::Web => &[
                "--tools",
                "WebSearch,WebFetch",
                "--permission-mode",
                "dontAsk",
                "--allowedTools",
                "WebSearch,WebFetch",
                "--disallowedTools",
                "WebFetch(domain:localhost),WebFetch(domain:127.0.0.1)",
            ],
            Reach::Read => &["--tools", "Read,Glob,Grep", "--permission-mode", "dontAsk"],
            Reach::Edit => &[
                "--tools",
                "Read,Glob,Grep,Edit,Write",
                "--permission-mode",
                "acceptEdits",
            ],
        }
    }
}

pub struct Errand<'a> {
    /// Visible to other programs while it runs; `prompt` is not.
    pub system: &'a str,
    pub prompt: &'a str,
    /// Where it works, and all it can reach.
    pub folder: &'a Path,
    pub reach: Reach,
    /// It stops when it has cost this much.
    pub dollars: f64,
}

/// Have the model do something with tools. `step` hears what it does as it does it. Returns
/// what it cost, if known, and its last words.
pub async fn work(
    model: &Model,
    errand: Errand<'_>,
    mut step: impl FnMut(String),
) -> (Option<f64>, Result<String, String>) {
    let spawned = Command::new(&model.program)
        .args(["-p", "--model", &model.name, "--effort", "medium"])
        // Restricted: the file tools stay in the folder, and nobody's settings count.
        .args(["--restricted", "--safe-mode", "--strict-mcp-config"])
        .args(errand.reach.arguments())
        .args(["--max-budget-usd", &errand.dollars.to_string()])
        .args(["--output-format", "stream-json", "--verbose"])
        .args(["--no-session-persistence", "--system-prompt", errand.system])
        .current_dir(errand.folder)
        .env_remove(TOKEN_ENV)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        // Stopped by the user or out of time: stopped too.
        .kill_on_drop(true)
        .spawn();
    let mut child = match spawned {
        Ok(child) => child,
        Err(e) => return (None, Err(format!("can't run {}: {e}", model.program))),
    };
    if let Some(mut input) = child.stdin.take() {
        // If it has already quit, its own error says more than this one.
        let _ = input.write_all(errand.prompt.as_bytes()).await;
    }
    let (Some(out), Some(mut err)) = (child.stdout.take(), child.stderr.take()) else {
        return (None, Err("nothing to read from".into()));
    };
    let listen = async {
        let mut lines = BufReader::new(out).lines();
        let mut end = None;
        // Words are held back until something follows them: the last ones are the report.
        let mut words: Option<String> = None;
        while let Ok(Some(line)) = lines.next_line().await {
            let Ok(event) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            if event["type"] == "result" {
                end = Some(outcome(&event));
                continue;
            }
            for did in happened(&event, errand.folder) {
                if let Some(words) = words.take() {
                    step(words);
                }
                match did {
                    Did::Said(text) => words = Some(text),
                    Did::Used(text) => step(text),
                }
            }
        }
        end
    };
    let mut complaint = String::new();
    let (end, _) = tokio::join!(listen, err.read_to_string(&mut complaint));
    let status = child.wait().await;
    end.unwrap_or_else(|| {
        let why: String = complaint.trim().chars().take(SHOWN).collect();
        let status = status.map_or_else(|e| e.to_string(), |s| s.to_string());
        (
            None,
            Err(format!("it ended without an answer ({status}) {why}")),
        )
    })
}

#[derive(Debug, PartialEq)]
enum Did {
    Said(String),
    Used(String),
}

/// What one line of its output says it did, in plain words.
fn happened(event: &Value, folder: &Path) -> Vec<Did> {
    if event["type"] != "assistant" {
        return Vec::new();
    }
    let parts = event["message"]["content"].as_array();
    let clip = |text: &str| text.chars().take(SHOWN).collect::<String>();
    parts
        .into_iter()
        .flatten()
        .filter_map(|part| {
            let input = |name: &str| part["input"][name].as_str().unwrap_or_default();
            let file = || {
                let path = Path::new(input("file_path"));
                let path = path.strip_prefix(folder).unwrap_or(path);
                path.display().to_string()
            };
            Some(match (part["type"].as_str()?, part["name"].as_str()) {
                ("text", _) => Did::Said(clip(part["text"].as_str()?.trim())),
                ("tool_use", Some(tool)) => Did::Used(clip(&match tool {
                    "Read" => format!("Read {}", file()),
                    "Edit" | "Write" => format!("Changed {}", file()),
                    "Glob" | "Grep" => format!("Looked for {}", input("pattern")),
                    "WebSearch" => format!("Searched the web for {}", input("query")),
                    "WebFetch" => format!("Opened {}", input("url")),
                    other => format!("Used {other}"),
                })),
                _ => return None,
            })
        })
        .collect()
}

fn outcome(event: &Value) -> (Option<f64>, Result<String, String>) {
    let said = event["result"].as_str().unwrap_or_default().trim();
    let failed = event["is_error"] == true || event["subtype"] != "success";
    let result = match event["subtype"].as_str() {
        Some("error_max_budget_usd") => Err("It reached its spending limit.".into()),
        _ if failed => {
            let why = event["errors"][0].as_str().unwrap_or(said);
            let why: String = why.chars().take(SHOWN).collect();
            Err(format!("The model gave up: {why}"))
        }
        _ if said.is_empty() => Err("It had nothing to say.".into()),
        _ => Ok(said.to_string()),
    };
    (event["total_cost_usd"].as_f64(), result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn what_it_does_is_told_in_plain_words() {
        let event = json!({"type": "assistant", "message": {"content": [
            {"type": "thinking", "thinking": ""},
            {"type": "text", "text": "Looking. "},
            {"type": "tool_use", "name": "Read", "input": {"file_path": "/x/tree/src/a.rs"}},
            {"type": "tool_use", "name": "WebSearch", "input": {"query": "desks"}},
        ]}});
        let did = happened(&event, Path::new("/x/tree"));
        let used = |t: &str| Did::Used(t.into());
        let said = Did::Said("Looking.".into());
        assert_eq!(
            did,
            [
                said,
                used("Read src/a.rs"),
                used("Searched the web for desks")
            ]
        );
        assert_eq!(happened(&json!({"type": "user"}), Path::new("/")), []);
    }

    #[test]
    fn an_ending_is_an_answer_or_a_reason() {
        let good = json!({"subtype": "success", "is_error": false, "result": "Yes.", "total_cost_usd": 0.5});
        assert_eq!(outcome(&good), (Some(0.5), Ok("Yes.".into())));
        let dear =
            json!({"subtype": "error_max_budget_usd", "is_error": true, "total_cost_usd": 1.0});
        assert!(outcome(&dear).1.unwrap_err().contains("limit"));
        // Not signed in, for one, comes as a "success" that is an error.
        let shut = json!({"subtype": "success", "is_error": true, "result": "Please run /login"});
        assert!(outcome(&shut).1.unwrap_err().contains("/login"));
    }
}
