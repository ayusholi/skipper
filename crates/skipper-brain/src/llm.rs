//! The one place that talks to a language model. To use another one, such as a model on
//! your own server, change [`ask`]: text in, text out.
//!
//! What may be sent is decided in `mind/voice.rs`, not here.

use std::process::Stdio;
use std::sync::Arc;

use tokio::io::AsyncWriteExt;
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
