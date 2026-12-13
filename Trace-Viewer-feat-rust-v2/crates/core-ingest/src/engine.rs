use std::collections::HashMap;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::Instant;

use core_model::{
    make_dotted_order, now_ms, AutoPromptRules, EventCore, EventKind, IngestCursor, PayloadPointer,
    ScoreRecord, SessionRecord, CURRENT_DERIVE_VERSION,
};
use core_store::{Store, StoreError};
use rayon::prelude::*;
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;
use walkdir::WalkDir;

use crate::parsers::{
    finalize_session_batch, load_antigravity_workspace_index, parse_antigravity_file_with_rules,
    parse_claude_code_file_with_rules, parse_codex_file_with_rules,
    parse_cursor_composer_from_vscdb, parse_cursor_jsonl_events, parse_grok_session_dir_with_rules,
    ParsedSessionBatch,
};
use crate::triage::{
    clean_user_text, is_automated_prompt, is_user_interrupt_text, looks_like_error, truncate_chars,
    ExtraSignals,
};

#[derive(Debug, Error)]
pub enum IngestError {
    #[error("Store error: {0}")]
    Store(#[from] StoreError),
    #[error("SQLite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone)]
pub struct IngestConfig {
    pub home_dir: PathBuf,
    pub include_traces_db_bridge: bool,
    pub include_subagents: bool,
}

impl IngestConfig {
    pub fn default_macos() -> Self {
        let home = std::env::var("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("/tmp"));
        Self {
            home_dir: home,
            include_traces_db_bridge: true,
            include_subagents: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IngestReport {
    pub elapsed_ms: f64,
    pub files_discovered: usize,
    pub files_skipped_unchanged: usize,
    pub files_parsed: usize,
    pub sessions_upserted: usize,
    pub events_inserted: usize,
    pub high_value_sessions: usize,
    pub candidate_sessions: usize,
    pub noise_sessions: usize,
    pub bridge_traces_ingested: usize,
    pub db_size_bytes: u64,
}

enum DiscoveredSource {
    ClaudeCode(PathBuf),
    Codex(PathBuf),
    Antigravity(PathBuf),
    GrokDir(PathBuf),
}

impl DiscoveredSource {
    fn cursor_path(&self) -> PathBuf {
        match self {
            Self::ClaudeCode(p) | Self::Codex(p) | Self::Antigravity(p) => p.clone(),
            Self::GrokDir(d) => d.join("chat_history.jsonl"),
        }
    }
}

fn discover_sources(cfg: &IngestConfig) -> Vec<DiscoveredSource> {
    let mut found = Vec::new();

    // 1. Claude Code (`~/.claude/projects/*/*.jsonl`)
    let cc_root = cfg.home_dir.join(".claude/projects");
    if cc_root.is_dir() {
        for entry in WalkDir::new(&cc_root).max_depth(4).into_iter().flatten() {
            let p = entry.path();
            if p.is_file() && p.extension().and_then(|e| e.to_str()) == Some("jsonl") {
                let s = p.to_string_lossy();
                if !cfg.include_subagents && s.contains("/subagents/") {
                    continue;
                }
                found.push(DiscoveredSource::ClaudeCode(p.to_path_buf()));
            }
        }
    }

    // 2. Codex (`~/.codex/sessions/**/*.jsonl`)
    let codex_root = cfg.home_dir.join(".codex/sessions");
    if codex_root.is_dir() {
        for entry in WalkDir::new(&codex_root).max_depth(6).into_iter().flatten() {
            let p = entry.path();
            if p.is_file() && p.extension().and_then(|e| e.to_str()) == Some("jsonl") {
                found.push(DiscoveredSource::Codex(p.to_path_buf()));
            }
        }
    }

    // 3. Antigravity (`~/.gemini/antigravity/brain/*` & `antigravity-cli/brain/*`)
    for sub in [".gemini/antigravity/brain", ".gemini/antigravity-cli/brain"] {
        let root = cfg.home_dir.join(sub);
        if !root.is_dir() {
            continue;
        }
        if let Ok(entries) = std::fs::read_dir(&root) {
            for ent in entries.flatten() {
                let logs = ent.path().join(".system_generated/logs");
                let compact = logs.join("transcript.jsonl");
                let full = logs.join("transcript_full.jsonl");
                if compact.is_file() {
                    found.push(DiscoveredSource::Antigravity(compact));
                } else if full.is_file() {
                    found.push(DiscoveredSource::Antigravity(full));
                }
            }
        }
    }

    // 4. Grok (`~/.grok/sessions/*/*/chat_history.jsonl`)
    let grok_root = cfg.home_dir.join(".grok/sessions");
    if grok_root.is_dir() {
        for entry in WalkDir::new(&grok_root)
            .min_depth(2)
            .max_depth(2)
            .into_iter()
            .flatten()
        {
            let p = entry.path();
            if p.is_dir() && p.join("chat_history.jsonl").is_file() {
                found.push(DiscoveredSource::GrokDir(p.to_path_buf()));
            }
        }
    }

    found
}

fn is_unchanged(
    path: &Path,
    existing: &HashMap<String, IngestCursor>,
    force_rederive: bool,
) -> Option<u64> {
    if force_rederive {
        return Some(0);
    }
    let key = path.to_string_lossy();
    let meta = std::fs::metadata(path).ok()?;
    let mtime_ns = meta.mtime() * 1_000_000_000 + meta.mtime_nsec();
    let len = meta.len();
    let inode = meta.ino();

    if let Some(cur) = existing.get(key.as_ref()) {
        if cur.inode == inode && cur.byte_offset == len && cur.mtime_ns == mtime_ns {
            return None; // Unchanged: skip completely in microseconds!
        }
    }
    // Always re-parse changed files from byte 0 so session-level derived facts
    // (real usage totals, active duration, turns, 4-class verdict) remain 100% exact.
    Some(0)
}

fn is_generic_cursor_title(title: &str) -> bool {
    let t = title.trim().to_lowercase();
    t.is_empty()
        || t == "(no preview)"
        || t == "general chat"
        || t == "general chat conversation"
        || t == "greeting conversation"
        || t == "new chat"
}

/// Bridge adapter for `traces.db` (covers `cursor` and `opencode`).
/// For Cursor sessions that have no rows in `traces.db.events`, reads real user/assistant/tool
/// turns via O(log N) primary-key lookups on Cursor's `state.vscdb` (`cursorDiskKV`) or local
type BridgeIngestBatch = (
    IngestCursor,
    Vec<SessionRecord>,
    Vec<EventCore>,
    Vec<ScoreRecord>,
);
type BridgeTraceRow = (String, String, String, String, i64, Option<String>, String);

/// `.jsonl` transcripts — never full-scanning `state.vscdb`.
fn ingest_traces_db_bridge(
    home_dir: &Path,
    db_path: &Path,
    existing_cursors: &HashMap<String, IngestCursor>,
    force_rederive: bool,
    rules: &AutoPromptRules,
) -> Result<Option<BridgeIngestBatch>, IngestError> {
    if !db_path.is_file() {
        return Ok(None);
    }
    let key = format!("bridge:{}", db_path.to_string_lossy());
    let meta = std::fs::metadata(db_path)?;
    let traces_mtime_ns = meta.mtime() * 1_000_000_000 + meta.mtime_nsec();

    let vscdb_path =
        home_dir.join("Library/Application Support/Cursor/User/globalStorage/state.vscdb");
    let vscdb_mtime_ns = std::fs::metadata(&vscdb_path)
        .map(|m| m.mtime() * 1_000_000_000 + m.mtime_nsec())
        .unwrap_or(0);
    // Combine mtimes so changes in either traces.db or state.vscdb trigger a clean refresh
    let combined_mtime_ns = traces_mtime_ns ^ vscdb_mtime_ns.rotate_left(7);

    let prev = existing_cursors.get(&key);
    if !force_rederive {
        if let Some(c) = prev {
            if c.inode == meta.ino() && c.mtime_ns == combined_mtime_ns {
                return Ok(None);
            }
        }
    }

    let conn = Connection::open_with_flags(
        db_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    let _ = conn.busy_timeout(std::time::Duration::from_millis(1500));

    let vscdb_conn = if vscdb_path.is_file() {
        Connection::open_with_flags(
            &vscdb_path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .ok()
        .inspect(|c| {
            let _ = c.busy_timeout(std::time::Duration::from_millis(1500));
        })
    } else {
        None
    };
    let vscdb_path_str = vscdb_path.to_string_lossy().into_owned();
    let db_path_str = db_path.to_string_lossy().into_owned();

    // Pull cursor / opencode sessions
    let mut trace_stmt = conn.prepare(
        "SELECT id, agent_id, COALESCE(title, ''), COALESCE(preview, ''),
                COALESCE(CAST(timestamp AS INTEGER), 0), directory, COALESCE(source_path, '')
         FROM traces
         WHERE agent_id IN ('cursor', 'opencode')",
    )?;
    let trace_rows: Vec<BridgeTraceRow> = trace_stmt
        .query_map([], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;

    if trace_rows.is_empty() {
        return Ok(None);
    }

    let mut events_by_trace: HashMap<String, Vec<EventCore>> = HashMap::new();
    let mut extra_by_trace: HashMap<String, ExtraSignals> = HashMap::new();
    let mut max_rowid = 0i64;
    let mut ev_stmt = conn.prepare(
        "SELECT e.id, e.trace_id, t.agent_id, e.event_json
         FROM events e
         JOIN traces t ON t.id = e.trace_id
         WHERE t.agent_id IN ('cursor', 'opencode')
         ORDER BY e.id ASC",
    )?;
    let ev_rows = ev_stmt.query_map([], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
        ))
    })?;

    for row in ev_rows.flatten() {
        let (row_id, trace_id, agent_id, raw_json) = row;
        if row_id > max_rowid {
            max_rowid = row_id;
        }
        let Ok(obj) = serde_json::from_str::<Value>(&raw_json) else {
            continue;
        };
        let list = events_by_trace.entry(trace_id.clone()).or_default();
        let ex = extra_by_trace.entry(trace_id.clone()).or_default();
        let seq = (list.len() + 1) as i64;
        let kind_str = obj
            .get("type")
            .or_else(|| obj.get("role"))
            .and_then(|v| v.as_str())
            .unwrap_or("system");
        let kind = EventKind::from_str_lossy(kind_str);
        let ts_ms = obj.get("timestamp").and_then(|v| v.as_i64()).unwrap_or(0);
        let content = obj
            .get("content")
            .or_else(|| obj.get("output"))
            .or_else(|| obj.get("text"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let tool_name = obj
            .get("toolName")
            .or_else(|| obj.get("name"))
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        let is_err = kind == EventKind::Error
            || obj.get("status").and_then(|v| v.as_str()) == Some("error")
            || looks_like_error(content);
        let session_id = format!("{}:{}", agent_id, trace_id);

        if kind == EventKind::User {
            if is_user_interrupt_text(content) {
                ex.user_interrupt_count += 1;
                ex.last_event_was_interrupt = true;
                continue;
            }
            if is_automated_prompt(content) {
                ex.is_automated = true;
                continue;
            }
            ex.est_input_bytes += content.len() as i64;
            let cleaned = clean_user_text(content, 220);
            if cleaned.is_empty() {
                continue;
            }
            ex.last_event_was_interrupt = false;
            list.push(EventCore {
                event_id: format!("{}:row{}", session_id, row_id),
                session_id,
                agent_id,
                dotted_order: make_dotted_order(1, None, seq as u64),
                seq,
                ts_ms,
                kind: EventKind::User,
                tool_name,
                is_error: false,
                short_summary: cleaned,
                pointer: PayloadPointer {
                    source_path: db_path_str.clone(),
                    byte_offset: 0,
                    byte_len: raw_json.len() as u32,
                    external_ref: Some(format!("traces_db_event:{}", row_id)),
                },
                user_origin: Some("typed".into()),
            });
        } else {
            if matches!(kind, EventKind::Assistant | EventKind::ToolCall) {
                ex.est_output_bytes += content.len() as i64;
                ex.last_event_was_interrupt = false;
            } else {
                ex.est_input_bytes += content.len() as i64;
            }
            let summary = truncate_chars(
                &content.split_whitespace().collect::<Vec<_>>().join(" "),
                220,
            );
            list.push(EventCore {
                event_id: format!("{}:row{}", session_id, row_id),
                session_id,
                agent_id,
                dotted_order: make_dotted_order(1, None, seq as u64),
                seq,
                ts_ms,
                kind,
                tool_name,
                is_error: is_err,
                short_summary: summary,
                pointer: PayloadPointer {
                    source_path: db_path_str.clone(),
                    byte_offset: 0,
                    byte_len: raw_json.len() as u32,
                    external_ref: Some(format!("traces_db_event:{}", row_id)),
                },
                user_origin: None,
            });
        }
    }

    let mut sessions = Vec::with_capacity(trace_rows.len());
    let mut all_events = Vec::new();
    let mut all_scores = Vec::new();
    let now = now_ms();

    let dummy_cursor = IngestCursor {
        source_path: key.clone(),
        agent_id: "traces-db-bridge".into(),
        inode: meta.ino(),
        byte_offset: meta.len(),
        last_rowid: max_rowid,
        mtime_ns: combined_mtime_ns,
        updated_at_ms: now,
    };

    for (tid, agent_id, title, preview, ts, directory, sp) in trace_rows {
        let session_id = format!("{}:{}", agent_id, tid);
        let mut evs = events_by_trace.remove(&tid).unwrap_or_default();
        let mut extra = extra_by_trace.remove(&tid).unwrap_or_default();
        let mut is_subagent = false;
        let mut parsed_first_goal = String::new();
        let mut effective_sp = if sp.is_empty() {
            db_path_str.clone()
        } else {
            sp.clone()
        };

        // Cursor fix: `traces.db` stores 246 cursor rows with 0 rows in `events`.
        // Hydrate real user/assistant/tool turns from local `.jsonl` or indexed `state.vscdb`!
        if agent_id == "cursor" && evs.is_empty() {
            if sp.ends_with(".jsonl") && Path::new(&sp).is_file() {
                if let Ok((parsed, _)) = parse_cursor_jsonl_events(Path::new(&sp), &session_id, 0) {
                    evs = parsed.events;
                    parsed_first_goal = parsed.first_goal;
                    is_subagent = parsed.is_subagent;
                    extra = parsed.extra;
                }
            }
            if evs.is_empty() {
                if let Some(vc) = vscdb_conn.as_ref() {
                    if let Some(parsed) =
                        parse_cursor_composer_from_vscdb(vc, &vscdb_path_str, &tid, &session_id)
                    {
                        evs = parsed.events;
                        parsed_first_goal = parsed.first_goal;
                        is_subagent = parsed.is_subagent;
                        extra = parsed.extra;
                        if sp.starts_with("global:") || sp.is_empty() {
                            effective_sp = vscdb_path_str.clone();
                        }
                    }
                }
            }
        }

        let goal_src = if !parsed_first_goal.is_empty()
            && (is_generic_cursor_title(&title) || title.trim().is_empty())
        {
            parsed_first_goal
        } else if !title.trim().is_empty() && !is_generic_cursor_title(&title) {
            title
        } else if !parsed_first_goal.is_empty() {
            parsed_first_goal
        } else if !preview.trim().is_empty() && !is_generic_cursor_title(&preview) {
            preview
        } else {
            title
        };

        let batch = finalize_session_batch(
            session_id,
            &agent_id,
            effective_sp,
            directory,
            None,
            is_subagent,
            evs,
            goal_src,
            ts,
            dummy_cursor.clone(),
            &extra,
            rules,
        );
        sessions.push(batch.session);
        all_events.extend(batch.events);
        all_scores.extend(batch.scores);
    }

    Ok(Some((dummy_cursor, sessions, all_events, all_scores)))
}

/// Full parallel incremental ingestion across all local agents -> SQLite WAL hot store.
pub fn run_incremental_ingest(
    store: &mut Store,
    cfg: &IngestConfig,
) -> Result<IngestReport, IngestError> {
    let t0 = Instant::now();
    let stored_derive = store
        .get_meta("derive_version")?
        .and_then(|v| v.parse::<i32>().ok())
        .unwrap_or(0);
    let stale_paths = store.list_stale_session_paths(CURRENT_DERIVE_VERSION)?;
    let stale_bridge_count = store.count_stale_bridge_sessions(CURRENT_DERIVE_VERSION)?;
    let force_rederive = stored_derive < CURRENT_DERIVE_VERSION;

    let existing = store.load_all_cursors()?;
    let discovered = discover_sources(cfg);
    let files_discovered = discovered.len();

    // Filter out unchanged files in microseconds using inode + mtime + byte_offset!
    // Force re-parse if global derive_version upgraded OR if this file still has a stale v1 session.
    let mut work: Vec<(DiscoveredSource, u64)> = Vec::new();
    let mut files_skipped_unchanged = 0usize;
    for src in discovered {
        let cp = src.cursor_path();
        let path_is_stale = stale_paths.contains(cp.to_string_lossy().as_ref());
        if let Some(offset) = is_unchanged(&cp, &existing, force_rederive || path_is_stale) {
            work.push((src, offset));
        } else {
            files_skipped_unchanged += 1;
        }
    }

    let files_parsed = work.len();
    let ag_index = load_antigravity_workspace_index(&cfg.home_dir);
    let rules = store.load_auto_prompt_rules();

    // Parse all changed/new files in parallel across CPU cores via Rayon!
    // D4 (SPEC §3.2, §4): Do NOT delete fork-duplicate events during ingest; keep every raw
    // event with its immutable byte-offset `event_id` and deduplicate across all batches at
    // query time in `core-store/src/analytics.rs`.
    let parsed_batches: Vec<ParsedSessionBatch> = work
        .into_par_iter()
        .filter_map(|(src, offset)| match src {
            DiscoveredSource::ClaudeCode(p) => {
                parse_claude_code_file_with_rules(&p, offset, &rules)
                    .ok()
                    .flatten()
            }
            DiscoveredSource::Codex(p) => parse_codex_file_with_rules(&p, offset, &rules)
                .ok()
                .flatten(),
            DiscoveredSource::Antigravity(p) => {
                let conv_id = p
                    .ancestors()
                    .nth(3)
                    .and_then(|a| a.file_name())
                    .and_then(|s| s.to_str())
                    .unwrap_or("");
                let meta = ag_index.get(conv_id);
                parse_antigravity_file_with_rules(&p, offset, meta, &rules)
                    .ok()
                    .flatten()
            }
            DiscoveredSource::GrokDir(d) => parse_grok_session_dir_with_rules(&d, offset, &rules)
                .ok()
                .flatten(),
        })
        .collect();

    let mut cursors = Vec::with_capacity(parsed_batches.len() + 1);
    let mut sessions = Vec::with_capacity(parsed_batches.len());
    let mut events = Vec::new();
    let mut scores = Vec::new();

    for batch in parsed_batches {
        cursors.push(batch.cursor);
        sessions.push(batch.session);
        events.extend(batch.events);
        scores.extend(batch.scores);
    }

    let mut bridge_traces_ingested = 0usize;
    if cfg.include_traces_db_bridge {
        let traces_db = cfg
            .home_dir
            .join("Library/Application Support/traces/traces.db");
        let bridge_force = force_rederive || stale_bridge_count > 0;
        if let Ok(Some((b_cur, b_sess, b_evs, b_sc))) =
            ingest_traces_db_bridge(&cfg.home_dir, &traces_db, &existing, bridge_force, &rules)
        {
            bridge_traces_ingested = b_sess.len();
            cursors.push(b_cur);
            sessions.extend(b_sess);
            events.extend(b_evs);
            scores.extend(b_sc);
        }
    }

    let sessions_upserted = sessions.len();
    let events_inserted = events.len();
    let high_value_sessions = sessions
        .iter()
        .filter(|s| s.triage_bucket == core_model::TriageBucket::HighValue)
        .count();
    let candidate_sessions = sessions
        .iter()
        .filter(|s| s.triage_bucket == core_model::TriageBucket::Candidate)
        .count();
    let noise_sessions = sessions
        .iter()
        .filter(|s| s.triage_bucket == core_model::TriageBucket::Noise)
        .count();

    if !cursors.is_empty() || !sessions.is_empty() {
        store.upsert_ingest_batch(&cursors, &sessions, &events, &scores)?;
    }
    if force_rederive && (files_discovered > 0 || bridge_traces_ingested > 0) {
        store.set_meta("derive_version", &CURRENT_DERIVE_VERSION.to_string())?;
    }

    Ok(IngestReport {
        elapsed_ms: (t0.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0,
        files_discovered,
        files_skipped_unchanged,
        files_parsed,
        sessions_upserted,
        events_inserted,
        high_value_sessions,
        candidate_sessions,
        noise_sessions,
        bridge_traces_ingested,
        db_size_bytes: store.db_size_bytes(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_model::new_id;

    #[test]
    fn empty_scan_does_not_stamp_derive_version_and_stale_sessions_rederive_on_next_scan() {
        let root = std::env::temp_dir().join(format!("trace-derive-guard-{}", new_id()));
        let empty_home = root.join("empty-home");
        let real_home = root.join("real-home");
        let cc_dir = real_home.join(".claude/projects/demo");
        std::fs::create_dir_all(&empty_home).unwrap();
        std::fs::create_dir_all(&cc_dir).unwrap();

        let jsonl_path = cc_dir.join("s1.jsonl");
        let lines = [
            r#"{"type":"user","sessionId":"s1","cwd":"/tmp/demo","timestamp":"2026-12-10T01:00:00Z","message":{"role":"user","content":"帮我修复端口占用问题"}}"#,
            r#"{"type":"assistant","sessionId":"s1","isSidechain":false,"timestamp":"2026-12-10T01:00:10Z","message":{"id":"m1","role":"assistant","content":[{"type":"text","text":"已定位并释放端口"}],"usage":{"input_tokens":120,"output_tokens":340,"cache_read_input_tokens":500,"cache_creation_input_tokens":0}}}"#,
            r#"{"type":"user","sessionId":"s1","timestamp":"2026-12-10T01:00:20Z","message":{"role":"user","content":"搞定了谢谢"}}"#,
        ];
        std::fs::write(&jsonl_path, lines.join("\n")).unwrap();
        let meta = std::fs::metadata(&jsonl_path).unwrap();
        let mtime_ns = meta.mtime() * 1_000_000_000 + meta.mtime_nsec();

        // Seed a store with a stale v1 session AND an already-matching cursor (simulating a migrated old DB)
        let mut store = Store::open_in_memory().unwrap();
        let stale_sess = SessionRecord {
            session_id: "claude:s1".into(),
            agent_id: "claude-code".into(),
            source_path: jsonl_path.to_string_lossy().into_owned(),
            clean_goal: "<command-name>/clear</command-name>".into(),
            turn_count: 0,
            real_output_tokens: 0,
            token_source: "none".into(),
            derive_version: 1,
            updated_at_ms: 1000,
            ..Default::default()
        };
        let matching_cursor = IngestCursor {
            source_path: jsonl_path.to_string_lossy().into_owned(),
            agent_id: "claude-code".into(),
            inode: meta.ino(),
            byte_offset: meta.len(),
            last_rowid: 0,
            mtime_ns,
            updated_at_ms: 1000,
        };
        store
            .upsert_ingest_batch(&[matching_cursor], &[stale_sess], &[], &[])
            .unwrap();

        // 1. Running ingest against an empty/restricted home (0 files discovered) MUST NOT stamp derive_version=2!
        let r_empty = run_incremental_ingest(
            &mut store,
            &IngestConfig {
                home_dir: empty_home,
                include_traces_db_bridge: false,
                include_subagents: false,
            },
        )
        .unwrap();
        assert_eq!(r_empty.files_discovered, 0);
        assert!(
            store.get_meta("derive_version").unwrap().is_none(),
            "empty scan must NOT prematurely stamp meta.derive_version"
        );

        // 2. Subsequent scan against the real home MUST re-derive the stale v1 session even though inode/mtime matched!
        let r_real = run_incremental_ingest(
            &mut store,
            &IngestConfig {
                home_dir: real_home.clone(),
                include_traces_db_bridge: false,
                include_subagents: false,
            },
        )
        .unwrap();
        assert_eq!(r_real.files_discovered, 1);
        assert_eq!(r_real.files_parsed, 1);
        assert_eq!(
            store.get_meta("derive_version").unwrap().as_deref(),
            Some(CURRENT_DERIVE_VERSION.to_string().as_str())
        );
        let upgraded = store.get_session("claude:s1").unwrap().unwrap();
        assert_eq!(upgraded.derive_version, CURRENT_DERIVE_VERSION);
        assert_eq!(upgraded.clean_goal, "帮我修复端口占用问题");
        assert_eq!(upgraded.real_output_tokens, 340);
        assert_eq!(upgraded.verdict_label, "smooth");

        // 3. Third scan with no file changes MUST skip the upgraded file in microseconds!
        let r_skip = run_incremental_ingest(
            &mut store,
            &IngestConfig {
                home_dir: real_home,
                include_traces_db_bridge: false,
                include_subagents: false,
            },
        )
        .unwrap();
        assert_eq!(r_skip.files_skipped_unchanged, 1);
        assert_eq!(r_skip.files_parsed, 0);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn d4_cross_batch_fork_dedup_keeps_events_and_dedups_at_query_time() {
        let root = std::env::temp_dir().join(format!("trace-d4-{}", new_id()));
        let parent_logs = root.join(".gemini/antigravity/brain/aaa-parent/.system_generated/logs");
        let fork_logs = root.join(".gemini/antigravity/brain/bbb-fork/.system_generated/logs");
        std::fs::create_dir_all(&parent_logs).unwrap();
        let parent_file = parent_logs.join("transcript.jsonl");
        let shared_turn = r#"{"type":"USER_INPUT","created_at":"2026-12-10T01:00:00Z","content":"帮我分析这个项目的核心问题"}"#;
        let parent_turn2 = r#"{"type":"USER_INPUT","created_at":"2026-12-10T01:05:00Z","content":"很好，先按这个方案做"}"#;
        std::fs::write(&parent_file, format!("{}\n{}\n", shared_turn, parent_turn2)).unwrap();

        let mut store = Store::open_in_memory().unwrap();
        let cfg = IngestConfig {
            home_dir: root.clone(),
            include_traces_db_bridge: false,
            include_subagents: false,
        };
        // Batch 1: only parent exists
        let r1 = run_incremental_ingest(&mut store, &cfg).unwrap();
        assert_eq!(r1.files_parsed, 1);

        // Batch 2: fork arrives in a SEPARATE incremental scan carrying the inherited shared_turn + 1 new turn
        std::fs::create_dir_all(&fork_logs).unwrap();
        let fork_file = fork_logs.join("transcript.jsonl");
        let fork_turn2 = r#"{"type":"USER_INPUT","created_at":"2026-12-10T01:10:00Z","content":"在这个分叉里试试另一种方案"}"#;
        std::fs::write(&fork_file, format!("{}\n{}\n", shared_turn, fork_turn2)).unwrap();
        let r2 = run_incremental_ingest(&mut store, &cfg).unwrap();
        assert_eq!(r2.files_parsed, 1);

        // Fork's raw events MUST remain intact in events_core (no destructive delete shifting IDs)
        let fork_evs = store
            .get_session_events("antigravity:bbb-fork", None, 50, 0)
            .unwrap();
        assert_eq!(
            fork_evs.len(),
            2,
            "fork must keep its raw events in events_core"
        );

        // Query-time analytics across BOTH batches must count only 3 unique human messages (NOT 4!)
        let all = store.list_all_sessions(None, true).unwrap();
        let bundle = store.compute_window_analytics(30, &all, &[]).unwrap();
        assert_eq!(
            bundle.presence.total_msgs, 3,
            "cross-batch fork duplicate must be excluded at query time"
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn d9_deleted_source_session_survives_rederive() {
        let root = std::env::temp_dir().join(format!("trace-d9-{}", new_id()));
        let cc_dir = root.join(".claude/projects/demo");
        std::fs::create_dir_all(&cc_dir).unwrap();
        let old_file = cc_dir.join("old-gone.jsonl");
        let live_file = cc_dir.join("live.jsonl");
        std::fs::write(
            &old_file,
            r#"{"type":"user","sessionId":"old-gone","cwd":"/tmp/demo","timestamp":"2026-11-15T01:00:00Z","message":{"role":"user","content":"一个月前的老会话"}}"#,
        )
        .unwrap();
        std::fs::write(
            &live_file,
            r#"{"type":"user","sessionId":"live","cwd":"/tmp/demo","timestamp":"2026-12-10T01:00:00Z","message":{"role":"user","content":"今天的新会话"}}"#,
        )
        .unwrap();

        let mut store = Store::open_in_memory().unwrap();
        let cfg = IngestConfig {
            home_dir: root.clone(),
            include_traces_db_bridge: false,
            include_subagents: false,
        };
        run_incremental_ingest(&mut store, &cfg).unwrap();
        assert!(store.get_session("claude:old-gone").unwrap().is_some());

        // Delete old source file (simulating Claude Code 30-day retention cleanup) & force re-derive
        std::fs::remove_file(&old_file).unwrap();
        store.set_meta("derive_version", "1").unwrap();
        run_incremental_ingest(&mut store, &cfg).unwrap();

        assert!(
            store.get_session("claude:old-gone").unwrap().is_some(),
            "D9: deleted-source session must survive re-derive"
        );
        let old_evs = store
            .get_session_events("claude:old-gone", None, 20, 0)
            .unwrap();
        assert_eq!(old_evs.len(), 1);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    #[ignore]
    fn verify_local_golden_2300() {
        use chrono::{Local, TimeZone};
        let tmp = std::env::temp_dir().join(format!("tv-golden-verify-{}", new_id()));
        std::fs::create_dir_all(&tmp).unwrap();
        let db_path = tmp.join("engine.sqlite3");
        let mut store = Store::open(&db_path).unwrap();
        let cfg = IngestConfig::default_macos();
        let report = run_incremental_ingest(&mut store, &cfg).unwrap();
        println!(
            "[ingest] discovered={} parsed={} skipped={} sessions={} events={} ms={}",
            report.files_discovered,
            report.files_parsed,
            report.files_skipped_unchanged,
            report.sessions_upserted,
            report.events_inserted,
            report.elapsed_ms
        );

        let win_start = Local
            .with_ymd_and_hms(2026, 12, 4, 0, 0, 0)
            .single()
            .unwrap()
            .timestamp_millis();
        let win_end = Local
            .with_ymd_and_hms(2026, 12, 10, 23, 0, 0)
            .single()
            .unwrap()
            .timestamp_millis();

        let all = store.list_all_sessions(None, true).unwrap();
        let bundle = store
            .compute_window_analytics_range(win_start, win_end, 7, &all, &[])
            .unwrap();
        let p = &bundle.presence;
        println!("=== GOLDEN 2300 COMPARISON ===");
        println!(
            "sessions:   got={:<4} target=69  by_agent={:?}",
            p.interactive_sessions, p.by_agent
        );
        println!(
            "human_msgs: got={:<4} target=855 (typed={} target=779, queued={} target=76)",
            p.total_msgs, p.typed_msgs, p.queued_msgs
        );
        println!(
            "presence:   you_h={:.1} (target 44.7) ai_h={:.1} (target 84.3) conc_avg={:.1} (target 2.4) conc_max={} (target 11)",
            p.you_hours, p.ai_hours, p.concurrency_avg, p.concurrency_max
        );
        println!(
            "excluded:   dup={:?} (target ag=39 cc=1) injected={:?} (target cc=34 ag=7) auto={}",
            p.notes.excluded.duplicate, p.notes.excluded.injected, p.notes.excluded.auto
        );
        println!(
            "auto_runs:  total={} (target 44) cross_review={} (ag_tmp={} codex_exec={}) guardian={} subagent={} scheduled={} other={} by_kind={:?} derived_by={:?}",
            p.auto_breakdown.total,
            p.auto_breakdown.cross_review,
            p.auto_breakdown.cross_review_ag_tmp,
            p.auto_breakdown.cross_review_codex_exec,
            p.auto_breakdown.guardian,
            p.auto_breakdown.subagent,
            p.auto_breakdown.scheduled,
            p.auto_breakdown.other,
            p.auto_breakdown.by_kind,
            p.auto_breakdown.derived_by
        );
        println!(
            "checkup:    agents={} findings={:?}",
            bundle.baseline.agent_cards.len(),
            bundle
                .baseline
                .findings
                .iter()
                .map(|f| format!("{}:{}", f.detector, f.title))
                .collect::<Vec<_>>()
        );
        for c in &bundle.baseline.agent_cards {
            println!(
                "  agent {:<12} sessions={:<2} msgs={:<3} typed={:<3} queued={:<2} corr={:<2} intr={:<2} vitals={:?}",
                c.agent_id,
                c.sessions,
                c.msgs,
                c.typed_msgs,
                c.queued_msgs,
                c.corr_count,
                c.intr_count,
                c.vitals
                    .iter()
                    .map(|v| format!("{}={:?}({})", v.key, v.value, v.flag))
                    .collect::<Vec<_>>()
            );
        }
        if let Some(ref cp) = bundle.featured_contrast {
            println!(
                "contrast:   bad={} ({} msgs, {} corr, {} intr) vs good={} ({} msgs, {} corr, {} intr)",
                cp.bad.session_id,
                cp.bad.human_msgs,
                cp.bad.corr_count,
                cp.bad.intr_count,
                cp.good.session_id,
                cp.good.human_msgs,
                cp.good.corr_count,
                cp.good.intr_count
            );
        } else {
            println!("contrast:   NONE");
        }
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
