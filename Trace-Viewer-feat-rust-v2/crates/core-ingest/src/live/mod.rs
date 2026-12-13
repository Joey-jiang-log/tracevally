//! Read-only observations for the desktop monitor. The server owns transitions,
//! acknowledgements and notifications. These facts never change stored verdicts.
mod events;
mod sources;

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use core_model::{redact_text, AgentKind};
use sources::FileCursor;

use crate::triage::truncate_chars;

pub const LOOKBACK: i64 = 30 * 60_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Waiting,
    Working,
    Stopped,
    Done,
    Quiet,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Progress {
    pub completed: u32,
    pub total: u32,
    pub step: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Observation {
    pub id: String,
    pub agent: &'static str,
    pub directory: Option<String>,
    pub title: String,
    pub activity: String,
    pub phase: &'static str,
    pub recent_actions: Vec<String>,
    pub edited_files: Vec<String>,
    pub log_size_mb: u32,
    pub tool: Option<String>,
    pub state: State,
    pub updated_ms: i64,
    pub progress: Option<Progress>,
    pub steps: u32,
    pub turns: u32,
    pub turn_started_ms: i64,
}

fn brief(text: &str) -> String {
    let clean = text.split_whitespace().collect::<Vec<_>>().join(" ");
    truncate_chars(&redact_text(&clean).redacted, 100)
}

impl Observation {
    fn new(agent: &AgentKind, id: &str) -> Self {
        let prefix = if agent == &AgentKind::ClaudeCode {
            "claude"
        } else {
            agent.as_str()
        };
        Self {
            id: format!("{prefix}:{id}"),
            agent: if agent == &AgentKind::ClaudeCode {
                "claude_code"
            } else {
                agent.as_str()
            },
            directory: None,
            title: String::new(),
            activity: String::new(),
            phase: "reading",
            recent_actions: Vec::new(),
            edited_files: Vec::new(),
            log_size_mb: 0,
            tool: None,
            state: State::Quiet,
            updated_ms: 0,
            progress: None,
            steps: 0,
            turns: 0,
            turn_started_ms: 0,
        }
    }

    pub(super) fn push_action(&mut self, action: String) {
        if action.is_empty() {
            return;
        }
        if self.recent_actions.last().map(|s| s.as_str()) == Some(action.as_str()) {
            return;
        }
        self.recent_actions.push(action);
        if self.recent_actions.len() > 3 {
            let excess = self.recent_actions.len() - 3;
            self.recent_actions.drain(0..excess);
        }
    }

    pub(super) fn record_edited_file(&mut self, raw_path: &str) {
        let trimmed = raw_path.trim().trim_end_matches('/');
        let base = Path::new(trimmed)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(trimmed);
        if base.is_empty() {
            return;
        }
        if let Some(pos) = self.edited_files.iter().position(|f| f == base) {
            self.edited_files.remove(pos);
        }
        self.edited_files.push(base.to_string());
        if self.edited_files.len() > 12 {
            self.edited_files.remove(0);
        }
    }

    fn directory(&mut self, cwd: &str) {
        if !cwd.is_empty() {
            self.directory = Some(cwd.to_owned());
        }
    }

    fn mark(&mut self, state: State, time: i64, activity: impl Into<String>) {
        self.state = state;
        self.updated_ms = time;
        self.activity = activity.into();
        self.tool = None;
    }
}

#[derive(Default)]
pub struct LiveSources {
    files: HashMap<PathBuf, FileCursor>,
    codex_index: Option<(i64, HashMap<String, String>)>,
}

impl LiveSources {
    pub fn read(
        &mut self,
        home: &Path,
        now: i64,
    ) -> (HashMap<String, Observation>, BTreeSet<&'static str>) {
        let mut unavailable = BTreeSet::new();
        let mut rows = HashMap::<String, Observation>::new();
        self.collect(home, now, &mut unavailable, |mut row| {
            if !(now - LOOKBACK..=now + 60_000).contains(&row.updated_ms) {
                return;
            }
            if let Some(prev) = rows.get_mut(&row.id) {
                // Claude's status file complements its transcript. "Idle" alone
                // can't confirm success or erase an explicit end-of-turn event.
                if prev.updated_ms > row.updated_ms
                    || (row.state == State::Quiet
                        && matches!(prev.state, State::Done | State::Stopped))
                {
                    prev.turn_started_ms = prev.turn_started_ms.max(row.turn_started_ms);
                    return;
                }
                row.turn_started_ms = row.turn_started_ms.max(prev.turn_started_ms);
                row.progress = row.progress.or_else(|| prev.progress.clone());
                row.steps = row.steps.max(prev.steps);
                row.turns = row.turns.max(prev.turns);
                row.log_size_mb = row.log_size_mb.max(prev.log_size_mb);
                if row.recent_actions.is_empty() {
                    row.recent_actions.clone_from(&prev.recent_actions);
                }
                if row.edited_files.is_empty() {
                    row.edited_files.clone_from(&prev.edited_files);
                }
                if row.title.is_empty() {
                    row.title.clone_from(&prev.title);
                }
                if row.state == prev.state {
                    row.activity.clone_from(&prev.activity);
                    row.tool.clone_from(&prev.tool);
                    row.phase = prev.phase;
                }
            }
            rows.insert(row.id.clone(), row);
        });
        if rows.values().any(|row| row.agent == "codex") {
            if self.load_titles(home).is_err() {
                unavailable.insert("Codex 会话名");
            }
            if let Some((_, names)) = &self.codex_index {
                for (id, row) in &mut rows {
                    if let Some(title) = names.get(id) {
                        row.title = brief(title);
                    }
                }
            }
        }
        (rows, unavailable)
    }
}

#[cfg(test)]
mod tests;
