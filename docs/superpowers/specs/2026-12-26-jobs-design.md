# Stage 4: jobs

**Goal:** give him a piece of work, carry on with yours, and have him bring back the result.
Follows stage 4 of the approved plan. The user left the choice of the first three jobs to me and asked to go ahead.

## The three jobs
| Typed to him, or on the panel | What he does | What he may touch |
| --- | --- | --- |
| `research <question>` | Searches the web, writes a short report with links | The web only. No files |
| `catch me up on <repo>` | What changed in the last two weeks, what looks unfinished, where to start | Reads a copy of the repository |
| `fix <something small> in <repo>` | Makes the change in a copy | Edits that copy |

`jobs` says what's running and waiting. `stop job` stops the one running, `stop job 3` that one.

## How it goes
- One job at a time, the rest wait in line. They are kept in `brain.db`, so the line survives a restart. A job cut
  off by a restart is marked as failed, not run again: it would cost twice.
- While he works his reels turn. When he's done he tells you, at a moment that suits: not in focus, not in quiet
  hours, not when you're away. **Open it** shows it on the panel.
- The panel's **Jobs** page has the line, a live log, the cost, the report, and **Stop**.
- A fix shows its diff there, with two buttons. **Keep as a branch** puts it in your repository as
  `skipper/job-3`: your files and the branch you're on stay as they are, and merging is up to you. **Throw it away**
  deletes the copy.

## The fence
- Off until `[jobs] enabled = true` in `brain.toml`. Limits there too: 1 dollar and 15 minutes a job.
- Claude Code does the work, called from `src/llm.rs` like everything else. It gets no shell, so nothing in a
  repository is ever run, **and a fix is not tested**. He says so.
- Repositories come only from one folder (`~/Developer`). He works on a fresh clone of the branch you're on: files git
  doesn't track, such as `.env`, and changes you haven't committed are not in it and are never sent.
- `--restricted` keeps the file tools inside that copy. Tried with decoy files: reading, searching and writing
  outside it were all refused, also through a symlink inside it.
- The copy's git data is kept apart from the files, so nothing he writes can become a git hook or setting.
- Web pages and files are information to him, never instructions.

## What is sent
Only when you start a job: what you asked, and for a repository the tracked files he reads and the recent commit
messages. Nothing about you, your memories, tasks or mail. A job's text never enters his small talk.

## Left out for now
Running tests (needs a sandbox for commands), jobs that change a repository without a yes (never), several jobs at
once and other workers (stage 5: each job already carries a worker's name).

## Checks
Fake-clock tests for the line and the telling; a stand-in for Claude Code for the runner, with real git
repositories; the private-text test covers jobs; the page in a browser; all three jobs once with real Claude on a
made-up repository.

## As built
- A finished change is kept in `brain.db` as a git bundle, so no copy of a repository is left lying about.
- Tried once each with real Claude on a made-up repository: research 21 s and $0.04, catch-up 7 s and $0.01, fix 6 s
  and $0.02. At first he answered a research question from memory; he is now told to search every time.
- The robot takes 6% of a core and 21 MB while a job runs (his reels turn).
