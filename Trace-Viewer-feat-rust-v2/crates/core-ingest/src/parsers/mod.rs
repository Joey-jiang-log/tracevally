use std::collections::HashMap;
use std::fs::File;
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::os::unix::fs::MetadataExt;
use std::path::Path;

use chrono::DateTime;
use core_model::{
    now_ms, AutoPromptRules, EventCore, EventKind, IngestCursor, ScoreRecord, ScoreSource,
    SessionDigest, SessionRecord, CURRENT_DERIVE_VERSION,
};
use serde_json::Value;

use crate::triage::{clean_goal_text, evaluate_session_triage, truncate_chars, ExtraSignals};

pub struct ParsedSessionBatch {
    pub cursor: IngestCursor,
    pub session: SessionRecord,
    pub events: Vec<EventCore>,
    pub scores: Vec<ScoreRecord>,
}

/// Read line-by-line from a JSONL file starting at `start_offset`, yielding `(byte_offset, byte_len, line)`.
/// Uses zero whole-file allocation so even 76MB Claude subagent logs stream in ~1MB RAM.
pub(super) fn stream_jsonl_lines<F>(
    path: &Path,
    start_offset: u64,
    mut on_line: F,
) -> std::io::Result<u64>
where
    F: FnMut(u64, u32, &str),
{
    let file = File::open(path)?;
    let mut reader = BufReader::with_capacity(64 * 1024, file);
    if start_offset > 0 {
        reader.seek(SeekFrom::Start(start_offset))?;
    }
    let mut offset = start_offset;
    let mut buf = String::new();
    loop {
        buf.clear();
        let bytes = reader.read_line(&mut buf)?;
        if bytes == 0 {
            break;
        }
        let line_trimmed = buf.trim_end_matches(['\r', '\n']);
        if !line_trimmed.is_empty() {
            on_line(offset, bytes as u32, line_trimmed);
        }
        offset += bytes as u64;
    }
    Ok(offset)
}

pub(crate) fn parse_ts_ms(val: Option<&Value>) -> i64 {
    match val {
        Some(Value::Number(n)) => {
            if let Some(i) = n.as_i64() {
                if i < 10_000_000_000 {
                    i * 1000
                } else {
                    i
                }
            } else if let Some(f) = n.as_f64() {
                let i = f as i64;
                if i < 10_000_000_000 {
                    i * 1000
                } else {
                    i
                }
            } else {
                0
            }
        }
        Some(Value::String(s)) => DateTime::parse_from_rfc3339(s)
            .map(|dt| dt.timestamp_millis())
            .unwrap_or(0),
        _ => 0,
    }
}

pub(super) fn extract_text_from_content(val: &Value) -> String {
    match val {
        Value::String(s) => s.clone(),
        Value::Array(arr) => {
            let mut parts = Vec::new();
            for item in arr {
                if let Some(s) = item.as_str() {
                    parts.push(s.to_string());
                } else if let Some(obj) = item.as_object() {
                    if let Some(t) = obj.get("text").and_then(|v| v.as_str()) {
                        parts.push(t.to_string());
                    } else if let Some(c) = obj.get("content").and_then(|v| v.as_str()) {
                        parts.push(c.to_string());
                    }
                }
            }
            parts.join(" ")
        }
        Value::Object(obj) => obj
            .get("text")
            .or_else(|| obj.get("content"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        _ => String::new(),
    }
}

pub(super) fn file_meta_cursor(
    path: &Path,
    agent_id: &str,
    new_offset: u64,
) -> std::io::Result<IngestCursor> {
    let meta = std::fs::metadata(path)?;
    let mtime_ns = meta.mtime() * 1_000_000_000 + meta.mtime_nsec();
    Ok(IngestCursor {
        source_path: path.to_string_lossy().into_owned(),
        agent_id: agent_id.to_string(),
        inode: meta.ino(),
        byte_offset: new_offset,
        last_rowid: 0,
        mtime_ns,
        updated_at_ms: now_ms(),
    })
}

/// D1 (SPEC §4): Assign deterministic, append-stable `event_id`s for file-backed events:
/// `{session_id}@{byte_offset}` when 1 event comes from that JSONL line, or
/// `{session_id}@{byte_offset}.{sub_idx}` when multiple events come from the same line.
/// SQLite/KV-backed events (`external_ref.is_some()`) keep their own stable external IDs.
pub(crate) fn normalize_file_event_ids(session_id: &str, events: &mut [EventCore]) {
    let mut counts: HashMap<u64, usize> = HashMap::new();
    for ev in events.iter() {
        if ev.pointer.external_ref.is_none() {
            *counts.entry(ev.pointer.byte_offset).or_insert(0) += 1;
        }
    }
    let mut seen: HashMap<u64, usize> = HashMap::new();
    for ev in events.iter_mut() {
        ev.session_id = session_id.to_string();
        if ev.pointer.external_ref.is_none() {
            let off = ev.pointer.byte_offset;
            let total = counts.get(&off).copied().unwrap_or(1);
            if total <= 1 {
                ev.event_id = format!("{}@{}", session_id, off);
            } else {
                let idx = seen.entry(off).or_insert(0);
                ev.event_id = format!("{}@{}.{}", session_id, off, *idx);
                *idx += 1;
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn finalize_session_batch(
    session_id: String,
    agent_id: &str,
    source_path: String,
    directory: Option<String>,
    parent_session_id: Option<String>,
    is_subagent: bool,
    mut events: Vec<EventCore>,
    first_user_goal: String,
    fallback_ts_ms: i64,
    cursor: IngestCursor,
    extra: &ExtraSignals,
    rules: &AutoPromptRules,
) -> ParsedSessionBatch {
    let started_at_ms = events
        .iter()
        .map(|e| e.ts_ms)
        .filter(|&t| t > 0)
        .min()
        .unwrap_or(fallback_ts_ms);
    let ended_at_ms = events
        .iter()
        .map(|e| e.ts_ms)
        .filter(|&t| t > 0)
        .max()
        .unwrap_or(fallback_ts_ms);

    let cleaned_first = clean_goal_text(&first_user_goal, 220);
    let clean_goal = if crate::triage::is_substantive_goal(&cleaned_first) {
        cleaned_first
    } else {
        events
            .iter()
            .filter(|e| e.kind == EventKind::User && e.user_origin.as_deref() != Some("injected"))
            .map(|e| clean_goal_text(&e.short_summary, 220))
            .find(|g| crate::triage::is_substantive_goal(g))
            .or_else(|| {
                events
                    .iter()
                    .filter(|e| {
                        e.kind == EventKind::User && e.user_origin.as_deref() != Some("injected")
                    })
                    .map(|e| clean_goal_text(&e.short_summary, 220))
                    .find(|g| !g.is_empty())
            })
            .unwrap_or(cleaned_first)
    };

    let raw_event_count = events.len() as i64;
    // Compute triage, active duration (120s cap, >180s idle break), error attribution, and 4-class verdict
    // on the FULL event list BEFORE hot-table ToolResult compaction!
    let triage = evaluate_session_triage(
        agent_id,
        &events,
        &clean_goal,
        directory.as_deref(),
        is_subagent,
        extra,
        rules,
    );
    let now = now_ms();

    // Extract zero-LLM baseline errors_and_fixes for instant recall even before running LLM miner!
    let mut errors_and_fixes = Vec::new();
    for (i, ev) in events.iter().enumerate() {
        if ev.is_error && !ev.short_summary.is_empty() && errors_and_fixes.len() < 5 {
            let fix = events[i + 1..]
                .iter()
                .take(8)
                .find(|n| {
                    !n.is_error && matches!(n.kind, EventKind::Assistant | EventKind::ToolResult)
                })
                .map(|n| n.short_summary.clone())
                .unwrap_or_default();
            errors_and_fixes.push(core_model::ErrorFixEntry {
                error_signal: truncate_chars(&ev.short_summary, 140),
                fix_action: truncate_chars(&fix, 140),
                event_seq: Some(ev.seq),
            });
        }
    }

    // Langfuse v4 lean hot-table compaction:
    // 1. Keep every User (including injected for drawer), Assistant, Error, System (interrupts), error ToolResult, and ToolCall.
    // 2. Drop routine non-error ToolResult rows (raw payload stays untouched on disk).
    // 3. Omit redundant source_path when identical to sessions.source_path (resolved via JOIN on read).
    events.retain(|ev| !(ev.kind == EventKind::ToolResult && !ev.is_error));
    normalize_file_event_ids(&session_id, &mut events);
    for ev in &mut events {
        if ev.pointer.source_path == source_path {
            ev.pointer.source_path.clear();
        }
        if ev.kind == EventKind::ToolCall {
            ev.short_summary = truncate_chars(&ev.short_summary, 80);
        }
    }

    let initial_digest = if !errors_and_fixes.is_empty() || !clean_goal.is_empty() {
        let mut human_seen = 0usize;
        let key_turn = events
            .iter()
            .find(|e| {
                if e.kind == EventKind::User && e.user_origin.as_deref() != Some("injected") {
                    human_seen += 1;
                    human_seen > 1 && crate::triage::is_correction_message(&e.short_summary)
                } else {
                    false
                }
            })
            .map(|e| format!("中途纠偏：{}", truncate_chars(&e.short_summary, 110)))
            .or_else(|| {
                errors_and_fixes
                    .first()
                    .map(|ef| format!("报错定位：{}", truncate_chars(&ef.error_signal, 110)))
            })
            .unwrap_or_default();
        Some(SessionDigest {
            goal: clean_goal.clone(),
            summary: triage.reasons.join(" · "),
            key_turning_point: key_turn,
            errors_and_fixes,
            workstream_label: core_store::db::workstream_display_label(&triage.cluster_id)
                .to_string(),
            user_corrections: triage.user_correction_count as u32,
            tool_errors: triage.tool_error_count as u32,
        })
    } else {
        None
    };

    let mut scores = Vec::new();
    if triage.score > 0.0 {
        scores.push(ScoreRecord {
            id: format!("rule:{}:triage", session_id),
            target_type: "session".into(),
            target_id: session_id.clone(),
            source: ScoreSource::LocalRule,
            name: "triage_value".into(),
            value: triage.score,
            label: Some(triage.bucket.as_str().into()),
            note: Some(triage.reasons.join("；")),
            created_at_ms: now,
        });
    }
    if triage.session_kind == "interactive" {
        scores.push(ScoreRecord {
            id: format!("rule:{}:verdict", session_id),
            target_type: "session".into(),
            target_id: session_id.clone(),
            source: ScoreSource::LocalRule,
            name: "verdict".into(),
            value: triage.verdict_confidence,
            label: Some(triage.verdict_label.clone()),
            note: if triage.reasons.is_empty() {
                None
            } else {
                Some(triage.reasons.join("；"))
            },
            created_at_ms: now,
        });
    }

    let session = SessionRecord {
        session_id,
        agent_id: agent_id.to_string(),
        source_path,
        directory,
        started_at_ms,
        ended_at_ms,
        event_count: raw_event_count,
        turn_count: triage.turn_count,
        error_count: triage.error_count,
        user_correction_count: triage.user_correction_count,
        is_subagent,
        triage_score: triage.score,
        triage_bucket: triage.bucket,
        triage_reasons: triage.reasons,
        cluster_id: Some(triage.cluster_id),
        clean_goal,
        outcome: triage.outcome,
        digest: initial_digest,
        updated_at_ms: now,
        session_kind: triage.session_kind,
        real_input_tokens: triage.real_input_tokens,
        real_output_tokens: triage.real_output_tokens,
        real_cache_tokens: triage.real_cache_tokens,
        token_source: triage.token_source,
        active_duration_secs: triage.active_duration_secs,
        user_interrupt_count: triage.user_interrupt_count,
        agent_error_count: triage.agent_error_count,
        tool_error_count: triage.tool_error_count,
        verdict_label: triage.verdict_label,
        verdict_source: triage.verdict_source,
        verdict_confidence: triage.verdict_confidence,
        derive_version: CURRENT_DERIVE_VERSION,
        queued_count: triage.queued_count,
        auto_kind: triage.auto_kind,
        parent_session_id,
    };

    ParsedSessionBatch {
        cursor,
        session,
        events,
        scores,
    }
}

/// Helper to read non-negative i64 token field from JSON object.
pub(super) fn json_i64(obj: &Value, key: &str) -> i64 {
    obj.get(key)
        .and_then(|v| v.as_i64().or_else(|| v.as_u64().map(|u| u as i64)))
        .unwrap_or(0)
        .max(0)
}

mod antigravity;
mod claude;
mod codex;
mod cursor;

pub use antigravity::{
    load_antigravity_workspace_index, parse_antigravity_file, parse_antigravity_file_with_rules,
    parse_grok_session_dir, parse_grok_session_dir_with_rules, parse_workspace_uris_first_dir,
    AgConvMeta,
};
pub use claude::{parse_claude_code_file, parse_claude_code_file_with_rules};
pub use codex::{parse_codex_file, parse_codex_file_with_rules};
pub use cursor::{parse_cursor_composer_from_vscdb, parse_cursor_jsonl_events, CursorParsedData};

#[cfg(test)]
mod tests {
    use super::*;
    use core_model::new_id;
    use rusqlite::Connection;

    #[test]
    fn claude_code_usage_dedups_chunks_excludes_sidechain_and_cleans_shells() {
        let dir = std::env::temp_dir().join(format!("trace-cc-test-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("sess-cc.jsonl");
        let lines = [
            // Slash command shell -> must NOT count as user turn or pollute goal
            r#"{"type":"user","sessionId":"s-cc","cwd":"/tmp/proj","timestamp":"2026-12-10T01:00:00Z","message":{"role":"user","content":"<command-name>/clear</command-name>\n<command-message>clear</command-message>\n<command-args></command-args>"}}"#,
            // Real user message #1
            r#"{"type":"user","sessionId":"s-cc","cwd":"/tmp/proj","timestamp":"2026-12-10T01:00:05Z","message":{"role":"user","content":"帮我修复登录接口 500 错误"}}"#,
            // Streamed assistant chunk 1 (same msg_id)
            r#"{"type":"assistant","sessionId":"s-cc","isSidechain":false,"timestamp":"2026-12-10T01:00:10Z","message":{"id":"msg_1","role":"assistant","content":[{"type":"thinking","thinking":"let me inspect"}],"usage":{"input_tokens":100,"output_tokens":400,"cache_read_input_tokens":5000,"cache_creation_input_tokens":1000}}}"#,
            // Streamed assistant chunk 2 (same msg_id -> must NOT double count!)
            r#"{"type":"assistant","sessionId":"s-cc","isSidechain":false,"timestamp":"2026-12-10T01:00:12Z","message":{"id":"msg_1","role":"assistant","content":[{"type":"text","text":"我先查一下登录代码"}],"usage":{"input_tokens":100,"output_tokens":450,"cache_read_input_tokens":5000,"cache_creation_input_tokens":1000}}}"#,
            // Sidechain entry -> MUST be excluded from usage & turns!
            r#"{"type":"assistant","sessionId":"s-cc","isSidechain":true,"timestamp":"2026-12-10T01:00:15Z","message":{"id":"msg_side","role":"assistant","content":[{"type":"text","text":"subagent work"}],"usage":{"input_tokens":9999,"output_tokens":9999,"cache_read_input_tokens":9999,"cache_creation_input_tokens":0}}}"#,
            // User interrupt -> user_interrupt_count = 1, NOT a user turn!
            r#"{"type":"user","sessionId":"s-cc","timestamp":"2026-12-10T01:00:20Z","message":{"role":"user","content":"[Request interrupted by user]"}}"#,
            // Second assistant message (different msg_id -> added!)
            r#"{"type":"assistant","sessionId":"s-cc","isSidechain":false,"timestamp":"2026-12-10T01:00:30Z","message":{"id":"msg_2","role":"assistant","content":[{"type":"text","text":"已修复登录空指针并跑通测试"}],"usage":{"input_tokens":50,"output_tokens":300,"cache_read_input_tokens":2000,"cache_creation_input_tokens":0}}}"#,
            // Real user message #2 (approval after interrupt -> recovered!)
            r#"{"type":"user","sessionId":"s-cc","timestamp":"2026-12-10T01:00:40Z","message":{"role":"user","content":"太好了，搞定了谢谢"}}"#,
        ];
        std::fs::write(&file, lines.join("\n")).unwrap();

        let batch = parse_claude_code_file(&file, 0).unwrap().unwrap();
        let s = &batch.session;
        assert_eq!(s.clean_goal, "帮我修复登录接口 500 错误");
        assert_eq!(s.turn_count, 2);
        assert_eq!(s.user_interrupt_count, 1);
        assert_eq!(s.token_source, "usage");
        assert_eq!(s.real_input_tokens, 150); // 100 + 50 (msg_1 deduped, msg_side excluded)
        assert_eq!(s.real_output_tokens, 750); // 450 + 300
        assert_eq!(s.real_cache_tokens, 8000); // (5000 + 1000) + 2000
        assert_eq!(s.session_kind, "interactive");
        assert_eq!(s.verdict_label, "recovered");
        assert_eq!(s.active_duration_secs, 35); // 01:00:05 .. 01:00:40

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn codex_parses_real_token_count_and_excludes_boilerplate_turns() {
        let dir = std::env::temp_dir().join(format!("trace-cx-test-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("rollout-test.jsonl");
        let lines = [
            r#"{"timestamp":"2026-12-10T02:00:00Z","type":"session_meta","payload":{"id":"cx-1","cwd":"/tmp/repo"}}"#,
            // Boilerplate user-role injection -> NOT a turn
            r##"{"timestamp":"2026-12-10T02:00:01Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"# AGENTS.md instructions\n<INSTRUCTIONS>rules</INSTRUCTIONS>"}]}}"##,
            r#"{"timestamp":"2026-12-10T02:00:02Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"<environment_context><cwd>/tmp/repo</cwd></environment_context>"}]}}"#,
            // Real turn 1
            r#"{"timestamp":"2026-12-10T02:00:05Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"帮我给 SQLite 加索引"}]}}"#,
            r#"{"timestamp":"2026-12-10T02:00:10Z","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":10000,"cached_input_tokens":8000,"cache_write_input_tokens":500,"output_tokens":600,"total_tokens":10600}}}}"#,
            // Turn aborted -> interrupt
            r#"{"timestamp":"2026-12-10T02:00:15Z","type":"event_msg","payload":{"type":"turn_aborted"}}"#,
            // Cumulative token_count later in session (must take MAX, not sum!)
            r#"{"timestamp":"2026-12-10T02:00:25Z","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":25000,"cached_input_tokens":20000,"cache_write_input_tokens":500,"output_tokens":1800,"total_tokens":26800}}}}"#,
            r#"{"timestamp":"2026-12-10T02:00:30Z","type":"response_item","payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":"已补齐索引并验证通过"}]}}"#,
            // Real turn 2 (approval)
            r#"{"timestamp":"2026-12-10T02:00:35Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"没问题，可以了"}]}}"#,
        ];
        std::fs::write(&file, lines.join("\n")).unwrap();

        let batch = parse_codex_file(&file, 0).unwrap().unwrap();
        let s = &batch.session;
        assert_eq!(s.session_id, "codex:cx-1");
        assert_eq!(s.turn_count, 2);
        assert_eq!(s.user_interrupt_count, 1);
        assert_eq!(s.token_source, "usage");
        assert_eq!(s.real_input_tokens, 5000); // 25000 - 20000
        assert_eq!(s.real_cache_tokens, 20500); // 20000 + 500
        assert_eq!(s.real_output_tokens, 1800);
        assert_eq!(s.verdict_label, "recovered");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cursor_vscdb_and_jsonl_parse_real_user_turns() {
        // 1. Mock state.vscdb in-memory SQLite
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE cursorDiskKV (key TEXT UNIQUE, value BLOB);
             CREATE TABLE composerHeaders (composerId TEXT PRIMARY KEY, isSubagent INTEGER);",
        )
        .unwrap();
        let cid = "comp-123";
        conn.execute("INSERT INTO composerHeaders VALUES(?1, 0)", [cid])
            .unwrap();
        conn.execute(
            "INSERT INTO cursorDiskKV VALUES(?1, ?2)",
            [
                format!("composerData:{}", cid),
                r#"{"composerId":"comp-123","fullConversationHeadersOnly":[{"bubbleId":"b1","type":1,"startedAtMs":1700000000000},{"bubbleId":"b2","type":2,"startedAtMs":1700000010000},{"bubbleId":"b3","type":1,"startedAtMs":1700000025000}]}"#.to_string(),
            ],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO cursorDiskKV VALUES(?1, ?2)",
            [
                format!("bubbleId:{}:b1", cid),
                r#"{"type":1,"text":"帮我看一下 Cursor 为什么轮次是 0","createdAt":"2026-12-10T01:00:00Z"}"#.to_string(),
            ],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO cursorDiskKV VALUES(?1, ?2)",
            [
                format!("bubbleId:{}:b2", cid),
                r#"{"type":2,"text":"已定位到 traces.db 缺少 events 行，改为直读 state.vscdb 索引","toolFormerData":{"name":"ripgrep","status":"completed","rawArgs":"cursor","result":"ok"},"createdAt":"2026-12-10T01:00:10Z"}"#.to_string(),
            ],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO cursorDiskKV VALUES(?1, ?2)",
            [
                format!("bubbleId:{}:b3", cid),
                r#"{"type":1,"text":"太好了，完美解决了","createdAt":"2026-12-10T01:00:25Z"}"#
                    .to_string(),
            ],
        )
        .unwrap();

        let parsed =
            parse_cursor_composer_from_vscdb(&conn, "/tmp/state.vscdb", cid, "cursor:comp-123")
                .unwrap();
        assert!(!parsed.is_subagent);
        assert_eq!(parsed.first_goal, "帮我看一下 Cursor 为什么轮次是 0");
        let user_cnt = parsed
            .events
            .iter()
            .filter(|e| e.kind == EventKind::User)
            .count();
        assert_eq!(user_cnt, 2);

        // 2. Cursor JSONL transcript
        let dir = std::env::temp_dir().join(format!("trace-cur-test-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let jf = dir.join("cur.jsonl");
        std::fs::write(
            &jf,
            "{\"role\":\"user\",\"message\":{\"content\":[{\"type\":\"text\",\"text\":\"<timestamp>Sat</timestamp>\\n<user_query>\\n检查这个项目的状态\\n</user_query>\"}]}}\n\
             {\"role\":\"assistant\",\"message\":{\"content\":[{\"type\":\"text\",\"text\":\"我先查看 README\"}]}}\n",
        )
        .unwrap();
        let (jp, _) = parse_cursor_jsonl_events(&jf, "cursor:j1", 0).unwrap();
        assert_eq!(jp.first_goal, "检查这个项目的状态");
        assert_eq!(
            jp.events
                .iter()
                .filter(|e| e.kind == EventKind::User)
                .count(),
            1
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn claude_code_skips_api_request_blob_and_strips_leading_url_goal() {
        let dir = std::env::temp_dir().join(format!("trace-cc-blob-test-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("sess-blob.jsonl");
        let lines = [
            // Auto usage-limit reset -> NOT a turn
            r#"{"type":"user","sessionId":"s-blob","cwd":"/tmp/web","timestamp":"2026-12-10T01:00:00Z","message":{"role":"user","content":"Your claude.ai usage limit has reset. Continue the task you were working on."}}"#,
            // Real user message #1 with leading localhost URL
            r#"{"type":"user","sessionId":"s-blob","cwd":"/tmp/web","timestamp":"2026-12-10T01:00:05Z","message":{"role":"user","content":"http://127.0.0.1:18765/mingrui-b/index.html 你来看一下这个我们现在做的官网，但我觉得太丑了"}}"#,
            // api-request-blob duplicating user message -> MUST BE IGNORED!
            r#"{"type":"api-request-blob","sessionId":"s-blob","message":{"role":"user","content":[{"type":"text","text":"http://127.0.0.1:18765/mingrui-b/index.html 你来看一下这个我们现在做的官网，但我觉得太丑了"},{"type":"text","text":"Tool loaded."}]}}"#,
            r#"{"type":"api-request-blob","sessionId":"s-blob","message":{"role":"user","content":[{"type":"text","text":"The user sent a new message while you were working:\n不要乱改"}]}}"#,
            r#"{"type":"assistant","sessionId":"s-blob","isSidechain":false,"timestamp":"2026-12-10T01:00:25Z","message":{"id":"m1","role":"assistant","content":[{"type":"text","text":"已重新调整官网版式与视觉层级"}],"usage":{"input_tokens":80,"output_tokens":200,"cache_read_input_tokens":0,"cache_creation_input_tokens":0}}}"#,
            // Real user message #2 with 2 text blocks in 1 array -> counts as 1 turn!
            r#"{"type":"user","sessionId":"s-blob","timestamp":"2026-12-10T01:00:45Z","message":{"role":"user","content":[{"type":"text","text":"[Image #1]"},{"type":"text","text":"这次好看多了，搞定了谢谢"}]}}"#,
        ];
        std::fs::write(&file, lines.join("\n")).unwrap();

        let batch = parse_claude_code_file(&file, 0).unwrap().unwrap();
        let s = &batch.session;
        assert_eq!(
            s.turn_count, 2,
            "api-request-blob and multi-block array must not inflate turns"
        );
        assert_eq!(
            s.clean_goal, "你来看一下这个我们现在做的官网，但我觉得太丑了",
            "leading localhost URL must be stripped when natural intent follows"
        );
        assert_eq!(s.active_duration_secs, 40);
        assert_eq!(s.verdict_label, "smooth");
        assert_eq!(s.derive_version, CURRENT_DERIVE_VERSION);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn claude_code_parses_queued_interjections_and_filters_compaction_and_task_notifs() {
        let dir = std::env::temp_dir().join(format!("trace-cc-queued-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("sess-q.jsonl");
        let lines = [
            // Compaction dump -> MUST be ignored!
            r#"{"type":"user","sessionId":"s-q","cwd":"/tmp/app","isCompactSummary":true,"isVisibleInTranscriptOnly":true,"timestamp":"2026-12-10T01:00:00Z","message":{"role":"user","content":"This session is being continued from a previous conversation"}}"#,
            // Real typed turn 1
            r#"{"type":"user","sessionId":"s-q","cwd":"/tmp/app","timestamp":"2026-12-10T01:00:05Z","message":{"role":"user","content":"帮我重构首页卡片排版"}}"#,
            // Queued mid-turn human interjection (string prompt, with correction signal!)
            r#"{"type":"attachment","isSidechain":false,"sessionId":"s-q","timestamp":"2026-12-10T01:00:15Z","attachment":{"type":"queued_command","prompt":"不对，字体太小了，重新调大到 15px","source_uuid":"u-1","commandMode":"prompt","origin":{"kind":"human"},"humanTurn":true}}"#,
            // Duplicate delivery of same source_uuid -> MUST be deduped!
            r#"{"type":"attachment","isSidechain":false,"sessionId":"s-q","timestamp":"2026-12-10T01:00:16Z","attachment":{"type":"queued_command","prompt":"不对，字体太小了，重新调大到 15px","source_uuid":"u-1","commandMode":"prompt","origin":{"kind":"human"},"humanTurn":true}}"#,
            // Queued mid-turn human interjection (array prompt!)
            r#"{"type":"attachment","isSidechain":false,"sessionId":"s-q","timestamp":"2026-12-10T01:00:25Z","attachment":{"type":"queued_command","prompt":[{"type":"text","text":"把农田卡片也保留在顶部"}],"source_uuid":"u-2","commandMode":"prompt","origin":{"kind":"human"},"humanTurn":true}}"#,
            // Background task-notification queued_command -> MUST be ignored!
            r#"{"type":"attachment","isSidechain":false,"sessionId":"s-q","timestamp":"2026-12-10T01:00:30Z","attachment":{"type":"queued_command","prompt":"<task-notification><summary>done</summary></task-notification>","source_uuid":"u-bg","commandMode":"task-notification","origin":{"kind":"task-notification"}}}"#,
            r#"{"type":"assistant","sessionId":"s-q","isSidechain":false,"timestamp":"2026-12-10T01:00:40Z","message":{"id":"m1","role":"assistant","content":[{"type":"text","text":"已调大字号并保留顶部农田"}],"usage":{"input_tokens":100,"output_tokens":200,"cache_read_input_tokens":4000,"cache_creation_input_tokens":0}}}"#,
            r#"{"type":"user","sessionId":"s-q","timestamp":"2026-12-10T01:00:50Z","message":{"role":"user","content":"完美，搞定了谢谢"}}"#,
        ];
        std::fs::write(&file, lines.join("\n")).unwrap();

        let batch = parse_claude_code_file(&file, 0).unwrap().unwrap();
        let s = &batch.session;
        assert_eq!(s.turn_count, 2, "typed user turns = 2");
        assert_eq!(s.queued_count, 2, "human queued interjections = 2");
        assert_eq!(
            s.user_correction_count, 1,
            "correction inside queued interjection must count"
        );
        assert_eq!(s.verdict_label, "recovered");
        let queued_evs = batch
            .events
            .iter()
            .filter(|e| e.kind == EventKind::User && e.tool_name.as_deref() == Some("queued"))
            .count();
        assert_eq!(queued_evs, 2);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn codex_classifies_exec_guardian_review_and_spawned_subagents() {
        let dir = std::env::temp_dir().join(format!("trace-cx-src-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();

        let cases: &[(&str, &str, &str, bool, &str, &str)] = &[
            (
                "exec.jsonl",
                r#""exec""#,
                "定时巡检每日科技股汇总",
                false,
                "automated",
                "exec",
            ),
            (
                "guardian.jsonl",
                r#"{"subagent":{"other":"guardian"}}"#,
                "Check safety policy",
                true,
                "subagent",
                "guardian",
            ),
            (
                "review.jsonl",
                r#"{"subagent":"review"}"#,
                "Review PR diff",
                true,
                "subagent",
                "cross_review",
            ),
            (
                "spawn.jsonl",
                r#"{"subagent":{"thread_spawn":{"agent_nickname":"Bohr","depth":1}}}"#,
                "Research semiconductor disclosures",
                true,
                "subagent",
                "subagent",
            ),
        ];

        for (fname, src_json, prompt, exp_sub, exp_kind, exp_auto) in cases {
            let file = dir.join(fname);
            let lines = [
                format!(
                    r#"{{"timestamp":"2026-12-10T02:00:00Z","type":"session_meta","payload":{{"id":"{}","cwd":"/tmp/r","source":{}}}}}"#,
                    fname, src_json
                ),
                format!(
                    r#"{{"timestamp":"2026-12-10T02:00:05Z","type":"event_msg","payload":{{"type":"user_message","message":"{}"}}}}"#,
                    prompt
                ),
                r#"{"timestamp":"2026-12-10T02:00:10Z","type":"event_msg","payload":{"type":"agent_message","message":"Done."}}"#.to_string(),
            ];
            std::fs::write(&file, lines.join("\n")).unwrap();
            let batch = parse_codex_file(&file, 0).unwrap().unwrap();
            assert_eq!(batch.session.is_subagent, *exp_sub, "case {}", fname);
            assert_eq!(batch.session.session_kind, *exp_kind, "case {}", fname);
            assert_eq!(batch.session.auto_kind, *exp_auto, "case {}", fname);
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn antigravity_reads_workspace_uris_and_percent_decodes_cjk_paths() {
        assert_eq!(
            parse_workspace_uris_first_dir(
                r#"["file:///Users/demo/Desktop/%E5%B0%8F%E7%BA%A2%E4%B9%A6%E6%9D%90%E6%96%99"]"#
            ),
            Some("/Users/demo/Desktop/小红书材料".to_string())
        );
        assert_eq!(parse_workspace_uris_first_dir("[]"), None);

        let dir = std::env::temp_dir().join(format!("trace-ag-ws-{}", new_id()));
        let ag_dir = dir.join(".gemini/antigravity");
        std::fs::create_dir_all(&ag_dir).unwrap();
        let db = ag_dir.join("conversation_summaries.db");
        let conn = Connection::open(&db).unwrap();
        conn.execute_batch(
            "CREATE TABLE conversation_summaries (
                conversation_id TEXT PRIMARY KEY,
                workspace_uris TEXT,
                parent_conversation_id TEXT,
                nesting_depth INTEGER,
                agent_name TEXT
            );
            CREATE TABLE conversation_parents (conversation_id TEXT, parent_id TEXT);
            INSERT INTO conversation_summaries VALUES ('c1', '[\"file:///Users/demo/Traces\"]', '', 0, '');
            INSERT INTO conversation_summaries VALUES ('c2', '[\"file:///Users/demo/Traces\"]', 'c1', 1, 'research');",
        )
        .unwrap();
        drop(conn);

        let idx = load_antigravity_workspace_index(&dir);
        assert_eq!(
            idx.get("c1").and_then(|m| m.directory.as_deref()),
            Some("/Users/demo/Traces")
        );
        assert!(!idx.get("c1").unwrap().is_subagent);
        assert!(!idx.get("c2").unwrap().is_subagent);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn d1_stable_event_id_uses_byte_offset_and_survives_append() {
        let dir = std::env::temp_dir().join(format!("trace-d1-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("s-d1.jsonl");
        let l1 = r#"{"type":"user","sessionId":"s-d1","cwd":"/tmp/app","timestamp":"2026-12-10T01:00:00Z","message":{"role":"user","content":"检查首页布局"}}"#;
        let l2 = r#"{"type":"assistant","sessionId":"s-d1","isSidechain":false,"timestamp":"2026-12-10T01:00:10Z","message":{"id":"m1","role":"assistant","content":[{"type":"tool_use","name":"read_file","input":{"path":"a.rs"}},{"type":"text","text":"我先读文件"}]}}"#;
        std::fs::write(&file, format!("{}\n{}\n", l1, l2)).unwrap();

        let b1 = parse_claude_code_file(&file, 0).unwrap().unwrap();
        let ids1: Vec<String> = b1.events.iter().map(|e| e.event_id.clone()).collect();
        assert_eq!(ids1.len(), 3);
        assert!(ids1[0].starts_with("claude:s-d1@0"), "got {}", ids1[0]);
        assert!(
            ids1[1].contains('@') && ids1[1].ends_with(".0"),
            "got {}",
            ids1[1]
        );
        assert!(
            ids1[2].contains('@') && ids1[2].ends_with(".1"),
            "got {}",
            ids1[2]
        );

        let l3 = r#"{"type":"user","sessionId":"s-d1","cwd":"/tmp/app","timestamp":"2026-12-10T01:00:20Z","message":{"role":"user","content":"可以了谢谢"}}"#;
        std::fs::write(&file, format!("{}\n{}\n{}\n", l1, l2, l3)).unwrap();
        let b2 = parse_claude_code_file(&file, 0).unwrap().unwrap();
        let ids2: Vec<String> = b2.events.iter().map(|e| e.event_id.clone()).collect();
        assert_eq!(ids2.len(), 4);
        assert_eq!(
            &ids2[..3],
            &ids1[..3],
            "existing event_ids must remain stable after append"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn d2_queued_command_requires_human_origin_or_human_turn() {
        let dir = std::env::temp_dir().join(format!("trace-d2-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("s-d2.jsonl");
        let lines = [
            r#"{"type":"user","sessionId":"s-d2","cwd":"/tmp/app","timestamp":"2026-12-10T01:00:00Z","message":{"role":"user","content":"开始重构"}}"#,
            r#"{"type":"attachment","isSidechain":false,"sessionId":"s-d2","timestamp":"2026-12-10T01:00:10Z","attachment":{"type":"queued_command","prompt":"顺便修一下标题","source_uuid":"u-human","commandMode":"prompt","origin":{"kind":"human"},"humanTurn":true}}"#,
            r#"{"type":"attachment","isSidechain":false,"sessionId":"s-d2","timestamp":"2026-12-10T01:00:12Z","attachment":{"type":"queued_command","prompt":"system injected prompt","source_uuid":"u-sys","commandMode":"prompt","origin":{"kind":"system"},"humanTurn":false}}"#,
            r#"{"type":"attachment","isSidechain":false,"sessionId":"s-d2","timestamp":"2026-12-10T01:00:15Z","attachment":{"type":"queued_command","prompt":"<task-notification>done</task-notification>","source_uuid":"u-bg","commandMode":"task-notification","origin":{"kind":"task-notification"}}}"#,
        ];
        std::fs::write(&file, lines.join("\n")).unwrap();
        let batch = parse_claude_code_file(&file, 0).unwrap().unwrap();
        assert_eq!(batch.session.queued_count, 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn d3_nonhuman_injected_messages_stored_but_excluded_from_turns() {
        let dir = std::env::temp_dir().join(format!("trace-d3-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();

        // 1) Claude Code: isCompactSummary stored in events_core (for drawer), excluded from turn_count
        let cc_file = dir.join("s-d3-cc.jsonl");
        let cc_lines = [
            r#"{"type":"user","sessionId":"s-d3-cc","cwd":"/tmp/app","isCompactSummary":true,"timestamp":"2026-12-10T01:00:00Z","message":{"role":"user","content":"This session is being continued from a previous conversation that ran out of context."}}"#,
            r#"{"type":"user","sessionId":"s-d3-cc","cwd":"/tmp/app","timestamp":"2026-12-10T01:00:10Z","message":{"role":"user","content":"继续修复测试"}}"#,
        ];
        std::fs::write(&cc_file, cc_lines.join("\n")).unwrap();
        let cc = parse_claude_code_file(&cc_file, 0).unwrap().unwrap();
        assert_eq!(cc.session.turn_count, 1);
        assert_eq!(cc.session.clean_goal, "继续修复测试");
        let cc_user_evs = cc
            .events
            .iter()
            .filter(|e| e.kind == EventKind::User)
            .count();
        assert_eq!(
            cc_user_evs, 2,
            "injected message must stay in events_core for drawer inspection"
        );

        // 2) Antigravity: <artifact-content-authored-by-others + 【来自 + This session is being continued
        let ag_dir = dir.join("ag-d3/.system_generated/logs");
        std::fs::create_dir_all(&ag_dir).unwrap();
        let ag_file = ag_dir.join("transcript.jsonl");
        let ag_lines = [
            r#"{"type":"USER_INPUT","created_at":"2026-12-10T01:00:00Z","content":"<artifact-content-authored-by-others path=\"a.md\">review comment</artifact-content-authored-by-others>"}"#,
            r#"{"type":"USER_INPUT","created_at":"2026-12-10T01:00:05Z","content":"【来自另一个会话】同步进展"}"#,
            r#"{"type":"USER_INPUT","created_at":"2026-12-10T01:00:10Z","content":"This session is being continued from a previous conversation"}"#,
            r#"{"type":"USER_INPUT","created_at":"2026-12-10T01:00:20Z","content":"把导航栏间距再调大一点"}"#,
        ];
        std::fs::write(&ag_file, ag_lines.join("\n")).unwrap();
        let ag = parse_antigravity_file(&ag_file, 0, None).unwrap().unwrap();
        assert_eq!(ag.session.session_kind, "interactive");
        assert_eq!(ag.session.turn_count, 1);
        assert_eq!(ag.session.clean_goal, "把导航栏间距再调大一点");
        let ag_user_evs = ag
            .events
            .iter()
            .filter(|e| e.kind == EventKind::User)
            .count();
        assert_eq!(
            ag_user_evs, 4,
            "all 3 injected + 1 typed user event should be stored"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn d6_d7_codex_exec_scheduled_ag_tmpdir_and_monitor_human_session() {
        let dir = std::env::temp_dir().join(format!("trace-d67-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();

        // Codex exec -> auto_kind = "exec"
        let cx_exec = dir.join("cx-exec.jsonl");
        std::fs::write(
            &cx_exec,
            "{\"timestamp\":\"2026-12-10T02:00:00Z\",\"type\":\"session_meta\",\"payload\":{\"id\":\"cx-e\",\"cwd\":\"/tmp/r\",\"source\":\"exec\"}}\n\
             {\"timestamp\":\"2026-12-10T02:00:05Z\",\"type\":\"event_msg\",\"payload\":{\"type\":\"user_message\",\"message\":\"Run check\"}}\n",
        )
        .unwrap();
        let b_exec = parse_codex_file(&cx_exec, 0).unwrap().unwrap();
        assert_eq!(b_exec.session.session_kind, "automated");
        assert_eq!(b_exec.session.auto_kind, "exec");

        // Codex cli <= 2 turns with scheduled prefix -> auto_kind = "scheduled"
        let cx_sched = dir.join("cx-sched.jsonl");
        std::fs::write(
            &cx_sched,
            "{\"timestamp\":\"2026-12-10T02:00:00Z\",\"type\":\"session_meta\",\"payload\":{\"id\":\"cx-s\",\"cwd\":\"/Users/demo/daily\",\"source\":\"cli\"}}\n\
             {\"timestamp\":\"2026-12-10T02:00:05Z\",\"type\":\"event_msg\",\"payload\":{\"type\":\"user_message\",\"message\":\"请严格按照 /Users/demo/daily/run.md 执行今日日报\"}}\n",
        )
        .unwrap();
        let b_sched = parse_codex_file(&cx_sched, 0).unwrap().unwrap();
        assert_eq!(b_sched.session.session_kind, "automated");
        assert_eq!(b_sched.session.auto_kind, "scheduled");

        // Antigravity in /private/tmp/ -> automated cross_review
        let ag_tmp_dir = dir.join("ag-tmp/.system_generated/logs");
        std::fs::create_dir_all(&ag_tmp_dir).unwrap();
        let ag_tmp = ag_tmp_dir.join("transcript.jsonl");
        std::fs::write(
            &ag_tmp,
            "{\"type\":\"USER_INPUT\",\"created_at\":\"2026-12-10T02:00:00Z\",\"content\":\"检查这个补丁\"}\n",
        )
        .unwrap();
        let tmp_meta = AgConvMeta {
            directory: Some("/private/tmp/review-4a5edfbd/repo".into()),
            is_subagent: false,
            is_fork: false,
            agent_name: String::new(),
            parent_session_id: None,
        };
        let b_tmp = parse_antigravity_file(&ag_tmp, 0, Some(&tmp_meta))
            .unwrap()
            .unwrap();
        assert_eq!(b_tmp.session.session_kind, "automated");
        assert_eq!(b_tmp.session.auto_kind, "cross_review");

        // D7: Antigravity with parent_conversation_id, nesting_depth=1, agent_name="monitor" & real human msgs -> interactive!
        let ag_root = dir.join("home");
        let ag_db_dir = ag_root.join(".gemini/antigravity");
        std::fs::create_dir_all(&ag_db_dir).unwrap();
        let conn = Connection::open(ag_db_dir.join("conversation_summaries.db")).unwrap();
        conn.execute_batch(
            "CREATE TABLE conversation_summaries (
                conversation_id TEXT PRIMARY KEY,
                workspace_uris TEXT,
                parent_conversation_id TEXT,
                nesting_depth INTEGER,
                agent_name TEXT
            );
            CREATE TABLE conversation_parents (conversation_id TEXT, parent_id TEXT);
            INSERT INTO conversation_summaries VALUES ('e8e60325', '[\"file:///Users/demo/site\"]', '162b3332', 1, 'monitor');",
        )
        .unwrap();
        drop(conn);

        let idx = load_antigravity_workspace_index(&ag_root);
        let m = idx.get("e8e60325").unwrap();
        assert!(
            !m.is_subagent,
            "D7: monitor with parent/depth must NOT be marked subagent"
        );

        let ag_mon_dir = dir.join("e8e60325/.system_generated/logs");
        std::fs::create_dir_all(&ag_mon_dir).unwrap();
        let ag_mon = ag_mon_dir.join("transcript.jsonl");
        std::fs::write(
            &ag_mon,
            "{\"type\":\"USER_INPUT\",\"created_at\":\"2026-12-10T02:00:00Z\",\"content\":\"做好了吗\"}\n\
             {\"type\":\"USER_INPUT\",\"created_at\":\"2026-12-10T02:05:00Z\",\"content\":\"哎，难看死了\"}\n",
        )
        .unwrap();
        let b_mon = parse_antigravity_file(&ag_mon, 0, Some(m))
            .unwrap()
            .unwrap();
        assert!(!b_mon.session.is_subagent);
        assert_eq!(b_mon.session.session_kind, "interactive");
        assert_eq!(b_mon.session.turn_count, 2);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
