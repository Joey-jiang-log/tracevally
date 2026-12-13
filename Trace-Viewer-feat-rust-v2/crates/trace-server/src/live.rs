use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use core_ingest::live::{LiveSources, Observation, State, LOOKBACK};
use core_ingest::parsers::load_antigravity_workspace_index;
use core_model::now_ms;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::broadcast;

use crate::deploy::detect_claude_live_hook_installed;

/// Quiet window before a finished turn transitions into alertable `Done` (Orca lesson).
const DONE_QUIET_WINDOW_MS: i64 = 5_000;

/// Log-only sessions with no file writes for longer than this decay from `Working` to `Idle`.
const WORKING_STALE_MS: i64 = 3 * 60 * 1000;
/// Hook-backed sessions stay authoritative for this long before falling back to log heuristics.
const HOOK_AUTHORITY_MS: i64 = 10 * 60 * 1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LiveStatus {
    NeedsInput,
    Working,
    Done,
    Idle,
}

impl LiveStatus {
    pub fn sort_rank(self) -> u8 {
        match self {
            Self::NeedsInput => 0,
            Self::Working => 1,
            Self::Done => 2,
            Self::Idle => 3,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LiveSession {
    pub session_id: String,
    pub agent_id: String,
    pub agent_label: String,
    pub project_name: String,
    pub directory: Option<String>,
    pub status: LiveStatus,
    pub source: String, // "hook" | "log"
    pub summary: String,
    pub phase: String,
    pub recent_actions: Vec<String>,
    pub edited_files: Vec<String>,
    pub log_size_mb: u32,
    pub current_tool: Option<String>,
    pub detail: Option<String>,
    pub step_count: u32,
    pub turn_count: u32,
    pub todo_done: Option<u32>,
    pub todo_total: Option<u32>,
    pub todo_step: Option<String>,
    pub started_at_ms: i64,
    pub updated_at_ms: i64,
    pub status_since_ms: i64,
    /// When you sent the request this turn answers; 0 when the scan never saw it.
    pub turn_started_ms: i64,
    pub unread: bool,
    pub notify_seq: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LiveSnapshot {
    pub generated_at_ms: i64,
    pub scanned_at_ms: i64,
    pub unavailable: Vec<String>,
    pub claude_live_hook_installed: bool,
    pub needs_input_count: usize,
    pub working_count: usize,
    pub done_count: usize,
    pub sessions: Vec<LiveSession>,
}

#[derive(Debug, Deserialize)]
pub struct LiveHookEventInput {
    pub event: String,
    #[serde(default)]
    pub payload: Value,
}

#[derive(Debug, Clone)]
struct SessionEntry {
    session: LiveSession,
    last_observation: Option<Observation>,
    hook_until_ms: i64,
    pending_done_since_ms: Option<i64>,
    was_working: bool,
}

struct MonitorInner {
    home_dir: PathBuf,
    entries: HashMap<String, SessionEntry>,
    unavailable: Vec<String>,
    ag_dirs: HashMap<String, String>,
    ag_dirs_loaded_ms: i64,
    notify_seq: u64,
    scanned_at_ms: i64,
    hook_installed: bool,
    last_snapshot_hash: u64,
}

pub struct LiveMonitor {
    inner: Mutex<MonitorInner>,
    sources: Mutex<LiveSources>,
    tx: broadcast::Sender<String>,
}

impl LiveMonitor {
    pub fn new(home_dir: PathBuf) -> Arc<Self> {
        let (tx, _) = broadcast::channel(64);
        Arc::new(Self {
            sources: Mutex::default(),
            inner: Mutex::new(MonitorInner {
                home_dir,
                entries: HashMap::new(),
                unavailable: Vec::new(),
                ag_dirs: HashMap::new(),
                ag_dirs_loaded_ms: 0,
                notify_seq: 0,
                scanned_at_ms: 0,
                hook_installed: false,
                last_snapshot_hash: 0,
            }),
            tx,
        })
    }

    pub fn subscribe(&self) -> broadcast::Receiver<String> {
        self.tx.subscribe()
    }

    pub fn snapshot(&self) -> LiveSnapshot {
        let guard = self.inner.lock().unwrap();
        build_snapshot(&guard, now_ms())
    }

    pub fn acknowledge(&self, session_id: Option<&str>, all: bool) -> LiveSnapshot {
        let now = now_ms();
        let (snap, changed) = {
            let mut guard = self.inner.lock().unwrap();
            let mut changed = false;
            for (id, entry) in guard.entries.iter_mut() {
                let target = all || session_id.map(|s| s == id).unwrap_or(false);
                if !target {
                    continue;
                }
                if entry.session.unread {
                    entry.session.unread = false;
                    changed = true;
                }
                if entry.session.status == LiveStatus::Done {
                    entry.session.status = LiveStatus::Idle;
                    entry.session.status_since_ms = now;
                    entry.pending_done_since_ms = None;
                    changed = true;
                }
            }
            (build_snapshot(&guard, now), changed)
        };
        if changed {
            self.broadcast_snapshot(&snap);
        }
        snap
    }

    /// Ingest a real-time lifecycle hook event (e.g. Claude Code hooks).
    pub fn ingest_hook_event(&self, input: LiveHookEventInput) -> LiveSnapshot {
        let now = now_ms();
        let snap = {
            let mut guard = self.inner.lock().unwrap();
            if let Some(obs) = Observation::claude_hook(&input.event, &input.payload, now) {
                apply_observation(&mut guard, obs, now, Origin::Hook);
            }
            build_snapshot(&guard, now)
        };
        self.broadcast_snapshot(&snap);
        snap
    }

    /// Background 2-second tick: scan recently modified agent logs + settle quiet windows.
    pub fn poll_once(&self) {
        let now = now_ms();
        // Never hold the snapshot/ack lock during disk IO. A hook may arrive mid-scan.
        let home = self.inner.lock().unwrap().home_dir.clone();
        let (observations, unavailable) = self.sources.lock().unwrap().read(&home, now);
        let hook_installed = detect_claude_live_hook_installed(&home);
        let need_ag_refresh = observations.values().any(|s| s.agent == "antigravity")
            && now - self.inner.lock().unwrap().ag_dirs_loaded_ms > 60_000;
        let refreshed_ag = need_ag_refresh.then(|| {
            load_antigravity_workspace_index(&home)
                .into_iter()
                .filter_map(|(id, meta)| meta.directory.map(|dir| (id, dir)))
                .collect()
        });
        let maybe_broadcast = {
            let mut guard = self.inner.lock().unwrap();
            if let Some(m) = refreshed_ag {
                guard.ag_dirs = m;
                guard.ag_dirs_loaded_ms = now;
            }
            let origin = if guard.scanned_at_ms == 0 {
                Origin::Initial
            } else {
                Origin::Log
            };
            guard.hook_installed = hook_installed;

            guard.unavailable = unavailable.into_iter().map(agent_display_label).collect();
            for obs in observations.into_values() {
                apply_observation(&mut guard, obs, now, origin);
            }
            settle_timers_and_prune(&mut guard, now);
            guard.scanned_at_ms = now;

            let snap = build_snapshot(&guard, now);
            let hash = snapshot_fingerprint(&snap);
            if hash != guard.last_snapshot_hash {
                guard.last_snapshot_hash = hash;
                Some(snap)
            } else {
                None
            }
        };

        if let Some(snap) = maybe_broadcast {
            self.broadcast_snapshot(&snap);
        }
    }

    fn broadcast_snapshot(&self, snap: &LiveSnapshot) {
        if let Ok(json_str) = serde_json::to_string(snap) {
            let _ = self.tx.send(json_str);
        }
    }
}

pub fn spawn_live_monitor_loop(monitor: Arc<LiveMonitor>) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_millis(1800));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            interval.tick().await;
            let mon = monitor.clone();
            if let Err(err) = tokio::task::spawn_blocking(move || mon.poll_once()).await {
                eprintln!("Live session scan failed: {err}");
            }
        }
    });
}

fn agent_display_label(agent_id: &str) -> String {
    match agent_id {
        "claude_code" | "claude-code" => "Claude Code".into(),
        "codex" => "Codex".into(),
        "antigravity" => "Antigravity".into(),
        "cursor" => "Cursor".into(),
        "grok" => "Grok".into(),
        "opencode" => "OpenCode".into(),
        other => other.to_string(),
    }
}

fn project_name_from_dir(dir: Option<&str>, fallback: &str) -> String {
    if let Some(d) = dir {
        let trimmed = d.trim().trim_end_matches('/');
        if let Some(name) = Path::new(trimmed).file_name().and_then(|s| s.to_str()) {
            if !name.is_empty() {
                return name.to_string();
            }
        }
    }
    fallback.to_string()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Origin {
    Initial,
    Log,
    Hook,
}

fn apply_observation(guard: &mut MonitorInner, obs: Observation, now: i64, origin: Origin) {
    let sid = obs.id.clone();
    let directory = obs.directory.clone().or_else(|| {
        let id = sid.strip_prefix("antigravity:")?;
        guard.ag_dirs.get(id).cloned()
    });
    let label = agent_display_label(obs.agent);
    let t = obs.updated_ms;
    let entry = guard
        .entries
        .entry(sid.clone())
        .or_insert_with(|| SessionEntry {
            session: LiveSession {
                session_id: sid,
                agent_id: obs.agent.into(),
                project_name: project_name_from_dir(directory.as_deref(), &label),
                agent_label: label,
                directory: directory.clone(),
                status: LiveStatus::Idle,
                source: "log".into(),
                summary: String::new(),
                phase: "reading".into(),
                recent_actions: Vec::new(),
                edited_files: Vec::new(),
                log_size_mb: 0,
                current_tool: None,
                detail: None,
                step_count: 0,
                turn_count: 0,
                todo_done: None,
                todo_total: None,
                todo_step: None,
                started_at_ms: t,
                updated_at_ms: t,
                status_since_ms: t,
                turn_started_ms: 0,
                unread: false,
                notify_seq: 0,
            },
            last_observation: None,
            hook_until_ms: 0,
            pending_done_since_ms: None,
            was_working: false,
        });
    let row = &mut entry.session;
    // A transcript can lag the hook, so an older turn start never replaces a newer one.
    row.turn_started_ms = row.turn_started_ms.max(obs.turn_started_ms);
    if let Some(dir) = directory {
        row.project_name = project_name_from_dir(Some(&dir), &row.project_name);
        row.directory = Some(dir);
    }
    let state = obs.state;
    let is_new_turn;
    if origin == Origin::Hook {
        is_new_turn = obs.turns > 0;
        row.source = "hook".into();
        entry.hook_until_ms = now + HOOK_AUTHORITY_MS;
        if is_new_turn {
            row.step_count = 0;
            row.turn_count = row.turn_count.saturating_add(1);
            row.todo_done = None;
            row.todo_total = None;
            row.todo_step = None;
            row.detail = None;
            row.recent_actions.clear();
        }
        row.step_count = row.step_count.saturating_add(obs.steps);
        if let Some(p) = obs.progress {
            row.todo_done = Some(p.completed);
            row.todo_total = Some(p.total);
            row.todo_step = (!p.step.is_empty()).then_some(p.step);
        }
        if !obs.recent_actions.is_empty() {
            for act in obs.recent_actions {
                if row.recent_actions.last().map(|s| s.as_str()) != Some(act.as_str()) {
                    row.recent_actions.push(act);
                }
            }
            if row.recent_actions.len() > 3 {
                let excess = row.recent_actions.len() - 3;
                row.recent_actions.drain(0..excess);
            }
        }
        for f in obs.edited_files {
            if !row.edited_files.contains(&f) {
                row.edited_files.push(f);
            }
        }
        if obs.activity != "继续处理" || row.summary.is_empty() {
            row.summary = obs.activity;
            row.phase = obs.phase.to_string();
        }
        if obs.tool.is_some() {
            row.current_tool = obs.tool;
        }
    } else {
        if entry.last_observation.as_ref() == Some(&obs) {
            return;
        }
        // The hook supplies state, while titles, edited files, log size, and step descriptions
        // still come from the local transcript.
        if obs.log_size_mb > 0 {
            row.log_size_mb = obs.log_size_mb;
        }
        if !obs.edited_files.is_empty() {
            row.edited_files.clone_from(&obs.edited_files);
        }
        if row.recent_actions.is_empty() && !obs.recent_actions.is_empty() {
            row.recent_actions.clone_from(&obs.recent_actions);
        }
        row.todo_step = obs
            .progress
            .as_ref()
            .map(|p| p.step.clone())
            .filter(|s| !s.is_empty());
        row.detail = (!obs.title.is_empty())
            .then(|| obs.title.clone())
            .or_else(|| row.todo_step.clone());
        if row.source == "hook" && (entry.hook_until_ms > now || t <= row.updated_at_ms) {
            return;
        }
        let old = entry.last_observation.as_ref();
        is_new_turn = old.is_some_and(|prev| obs.turns > prev.turns);
        let metadata_only =
            old.is_some_and(|prev| prev.state == state && prev.updated_ms == t && !is_new_turn);
        if metadata_only {
            entry.last_observation = Some(obs);
            return;
        }
        row.source = "log".into();
        row.summary.clone_from(&obs.activity);
        row.phase = obs.phase.to_string();
        row.recent_actions.clone_from(&obs.recent_actions);
        row.current_tool.clone_from(&obs.tool);
        row.step_count = obs.steps;
        row.turn_count = obs.turns;
        row.todo_done = obs.progress.as_ref().map(|p| p.completed);
        row.todo_total = obs.progress.as_ref().map(|p| p.total);
        entry.last_observation = Some(obs);
    }
    row.updated_at_ms = t;
    let age = now.saturating_sub(t);
    let previous = row.status;
    entry.pending_done_since_ms = None;
    row.status = match state {
        State::Waiting => LiveStatus::NeedsInput,
        State::Working if age <= WORKING_STALE_MS => LiveStatus::Working,
        State::Done if origin != Origin::Initial && (entry.was_working || age < 60_000) => {
            // Confirmation after the quiet window avoids pinging on a short-lived
            // intermediate stop. Reuse the same timer as the Claude Stop hook.
            entry.pending_done_since_ms = Some(t);
            row.summary = "快完成了…".into();
            LiveStatus::Working
        }
        State::Working => {
            row.summary = "最近没有新进展".into();
            LiveStatus::Idle
        }
        State::Quiet | State::Stopped | State::Done => LiveStatus::Idle,
    };
    entry.was_working = row.status == LiveStatus::Working;
    if row.status != previous || is_new_turn {
        row.status_since_ms = t;
        row.unread = row.status == LiveStatus::NeedsInput;
        if row.unread && origin != Origin::Initial {
            guard.notify_seq = guard.notify_seq.saturating_add(1);
            row.notify_seq = guard.notify_seq;
        }
    }
}

fn settle_timers_and_prune(guard: &mut MonitorInner, now: i64) {
    let mut notify_ids: Vec<String> = Vec::new();
    let mut drop_ids: Vec<String> = Vec::new();

    for (sid, entry) in guard.entries.iter_mut() {
        // 1. Settle pending Done quiet window
        if let Some(pending_at) = entry.pending_done_since_ms {
            if now - pending_at >= DONE_QUIET_WINDOW_MS {
                entry.pending_done_since_ms = None;
                if entry.session.status != LiveStatus::NeedsInput {
                    let was_done = entry.session.status == LiveStatus::Done;
                    entry.session.status = LiveStatus::Done;
                    entry.session.status_since_ms = now;
                    entry.session.unread = true;
                    entry.session.summary = "已完成，等你查看".into();
                    entry.was_working = false;
                    if !was_done {
                        notify_ids.push(sid.clone());
                    }
                }
            }
        }

        // 2. Decay stale log-only Working -> Idle
        if entry.session.status == LiveStatus::Working
            && entry.hook_until_ms <= now
            && now - entry.session.updated_at_ms > WORKING_STALE_MS
        {
            entry.session.status = LiveStatus::Idle;
            entry.session.status_since_ms = now;
            entry.session.current_tool = None;
            entry.session.summary = "已静默".into();
            entry.was_working = false;
        }

        // 3. Prune sessions inactive for > 30 min (unless still unread NeedsInput/Done)
        let age = now.saturating_sub(entry.session.updated_at_ms);
        if age > LOOKBACK && (!entry.session.unread || age > 4 * LOOKBACK) {
            drop_ids.push(sid.clone());
        }
    }

    for sid in notify_ids {
        guard.notify_seq = guard.notify_seq.saturating_add(1);
        if let Some(e) = guard.entries.get_mut(&sid) {
            e.session.notify_seq = guard.notify_seq;
        }
    }
    for sid in drop_ids {
        guard.entries.remove(&sid);
    }
}

fn build_snapshot(guard: &MonitorInner, now: i64) -> LiveSnapshot {
    let mut sessions: Vec<LiveSession> =
        guard.entries.values().map(|e| e.session.clone()).collect();
    sessions.sort_by(|a, b| {
        a.status
            .sort_rank()
            .cmp(&b.status.sort_rank())
            .then_with(|| b.updated_at_ms.cmp(&a.updated_at_ms))
            .then_with(|| a.session_id.cmp(&b.session_id))
    });

    let needs_input_count = sessions
        .iter()
        .filter(|s| s.status == LiveStatus::NeedsInput)
        .count();
    let working_count = sessions
        .iter()
        .filter(|s| s.status == LiveStatus::Working)
        .count();
    let done_count = sessions
        .iter()
        .filter(|s| s.status == LiveStatus::Done && s.unread)
        .count();

    LiveSnapshot {
        generated_at_ms: now,
        scanned_at_ms: guard.scanned_at_ms,
        unavailable: guard.unavailable.clone(),
        claude_live_hook_installed: guard.hook_installed,
        needs_input_count,
        working_count,
        done_count,
        sessions,
    }
}

fn snapshot_fingerprint(snap: &LiveSnapshot) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    snap.claude_live_hook_installed.hash(&mut h);
    snap.unavailable.hash(&mut h);
    snap.needs_input_count.hash(&mut h);
    snap.working_count.hash(&mut h);
    snap.done_count.hash(&mut h);
    for s in &snap.sessions {
        s.session_id.hash(&mut h);
        (s.status.sort_rank()).hash(&mut h);
        s.summary.hash(&mut h);
        s.updated_at_ms.hash(&mut h);
        s.project_name.hash(&mut h);
        s.detail.hash(&mut h);
        s.step_count.hash(&mut h);
        s.turn_count.hash(&mut h);
        s.todo_done.hash(&mut h);
        s.todo_total.hash(&mut h);
        s.unread.hash(&mut h);
        s.notify_seq.hash(&mut h);
    }
    h.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn hook_lifecycle_working_permission_stop_and_ack() {
        let mon = LiveMonitor::new(PathBuf::from("/tmp/nonexistent-tv-home"));
        let s1 = mon.ingest_hook_event(LiveHookEventInput {
            event: "UserPromptSubmit".into(),
            payload: json!({
                "session_id": "abc-1",
                "cwd": "/Users/demo/my-app",
                "prompt": "Fix the login bug"
            }),
        });
        assert_eq!(s1.working_count, 1);
        assert_eq!(s1.sessions[0].project_name, "my-app");
        assert_eq!(s1.sessions[0].status, LiveStatus::Working);

        let s2 = mon.ingest_hook_event(LiveHookEventInput {
            event: "PreToolUse".into(),
            payload: json!({
                "session_id": "abc-1",
                "tool_name": "TodoWrite",
                "tool_input": {
                    "todos": [
                        { "content": "Inspect", "status": "completed" },
                        { "content": "Patch", "status": "in_progress" }
                    ]
                }
            }),
        });
        assert_eq!(s2.sessions[0].todo_done, Some(1));
        assert_eq!(s2.sessions[0].todo_total, Some(2));
        assert_eq!(s2.sessions[0].step_count, 1);

        let s3 = mon.ingest_hook_event(LiveHookEventInput {
            event: "PermissionRequest".into(),
            payload: json!({
                "session_id": "abc-1",
                "tool_name": "Bash",
                "tool_input": { "command": "rm -rf build" }
            }),
        });
        assert_eq!(s3.needs_input_count, 1);
        assert_eq!(s3.sessions[0].status, LiveStatus::NeedsInput);
        assert!(s3.sessions[0].unread);
        assert!(s3.sessions[0].notify_seq > 0);

        let s4 = mon.ingest_hook_event(LiveHookEventInput {
            event: "PostToolUse".into(),
            payload: json!({ "session_id": "abc-1", "tool_name": "Bash" }),
        });
        assert_eq!(s4.working_count, 1);
        assert_eq!(s4.needs_input_count, 0);

        // Stop enters quiet window first
        let _ = mon.ingest_hook_event(LiveHookEventInput {
            event: "Stop".into(),
            payload: json!({ "session_id": "abc-1" }),
        });
        {
            let mut guard = mon.inner.lock().unwrap();
            let future = now_ms() + DONE_QUIET_WINDOW_MS + 1000;
            settle_timers_and_prune(&mut guard, future);
        }
        let s5 = mon.snapshot();
        assert_eq!(s5.done_count, 1);
        assert_eq!(s5.sessions[0].status, LiveStatus::Done);
        assert!(s5.sessions[0].unread);

        let s6 = mon.acknowledge(Some("claude:abc-1"), false);
        assert_eq!(s6.done_count, 0);
        assert_eq!(s6.sessions[0].status, LiveStatus::Idle);
        assert!(!s6.sessions[0].unread);
    }
}

#[cfg(test)]
mod session_tests;
