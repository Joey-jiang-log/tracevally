use std::collections::HashMap;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

use core_model::{
    is_tmp_workspace_dir, make_dotted_order, new_id, AutoPromptRules, EventCore, EventKind,
    PayloadPointer,
};
use rusqlite::{Connection, OpenFlags};
use serde_json::Value;

use crate::triage::{
    clean_user_text, is_automated_prompt, is_user_interrupt_text, looks_like_error, truncate_chars,
    ExtraSignals,
};

use super::{
    extract_text_from_content, file_meta_cursor, finalize_session_batch, json_i64, parse_ts_ms,
    stream_jsonl_lines, ParsedSessionBatch,
};

#[derive(Debug, Clone, Default)]
pub struct AgConvMeta {
    pub directory: Option<String>,
    pub is_subagent: bool,
    pub is_fork: bool,
    pub agent_name: String,
    pub parent_session_id: Option<String>,
}

fn percent_decode_uri(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(h), Some(l)) = (
                (bytes[i + 1] as char).to_digit(16),
                (bytes[i + 2] as char).to_digit(16),
            ) {
                out.push(((h << 4) | l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn parse_workspace_uris_first_dir(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "[]" {
        return None;
    }
    let arr: Vec<String> = serde_json::from_str(trimmed).ok()?;
    for uri in arr {
        let u = uri.trim();
        let path_part = if let Some(rest) = u.strip_prefix("file://") {
            rest
        } else if u.starts_with('/') {
            u
        } else {
            continue;
        };
        let decoded = percent_decode_uri(path_part);
        let clean = decoded.trim().trim_end_matches('/');
        if !clean.is_empty() && clean != "/" {
            return Some(clean.to_string());
        }
    }
    None
}

/// D5 & D7 (SPEC §3.3, §4): Read workspace directory & parent/fork display metadata from
/// Antigravity's `conversation_summaries.db` via a SAFE temporary copy (`db` + `-wal` + `-shm`)
/// so we never lock or read a live DB being written by Antigravity.
/// D7: `parent_conversation_id`, `nesting_depth`, and `agent_name` are recorded for display ONLY
/// and NEVER used to mark a conversation as `is_subagent = true`.
pub fn load_antigravity_workspace_index(home_dir: &Path) -> HashMap<String, AgConvMeta> {
    let mut map: HashMap<String, AgConvMeta> = HashMap::new();
    for sub in [
        ".gemini/antigravity/conversation_summaries.db",
        ".gemini/antigravity-cli/conversation_summaries.db",
    ] {
        let db_path = home_dir.join(sub);
        if !db_path.is_file() {
            continue;
        }
        let tmp_dir = std::env::temp_dir().join(format!("tv-ag-copy-{}", new_id()));
        if std::fs::create_dir_all(&tmp_dir).is_err() {
            continue;
        }
        let copied_db = tmp_dir.join("conversation_summaries.db");
        if std::fs::copy(&db_path, &copied_db).is_err() {
            let _ = std::fs::remove_dir_all(&tmp_dir);
            continue;
        }
        for suffix in ["-wal", "-shm"] {
            let src_side =
                Path::new(&format!("{}{}", db_path.to_string_lossy(), suffix)).to_path_buf();
            if src_side.is_file() {
                let dst_side = tmp_dir.join(format!("conversation_summaries.db{}", suffix));
                let _ = std::fs::copy(&src_side, &dst_side);
            }
        }

        if let Ok(conn) = Connection::open_with_flags(
            &copied_db,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        ) {
            let _ = conn.busy_timeout(std::time::Duration::from_millis(1500));

            let mut parent_table: HashMap<String, String> = HashMap::new();
            if let Ok(mut pst) = conn.prepare(
                "SELECT conversation_id, COALESCE(parent_id, '') FROM conversation_parents",
            ) {
                if let Ok(rows) =
                    pst.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
                {
                    for (cid, pid) in rows.flatten() {
                        if !pid.trim().is_empty() {
                            parent_table.insert(cid, pid);
                        }
                    }
                }
            }

            if let Ok(mut stmt) = conn.prepare(
                "SELECT conversation_id, COALESCE(workspace_uris, ''), COALESCE(parent_conversation_id, ''),
                        COALESCE(nesting_depth, 0), COALESCE(agent_name, '')
                 FROM conversation_summaries",
            ) {
                if let Ok(rows) = stmt.query_map([], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, i64>(3)?,
                        r.get::<_, String>(4)?,
                    ))
                }) {
                    for row in rows.flatten() {
                        let (cid, ws_raw, parent_id, _nesting_depth, agent_name) = row;
                        let directory = parse_workspace_uris_first_dir(&ws_raw);
                        let fork_parent = parent_table.get(&cid).cloned();
                        let is_fork = fork_parent.is_some();
                        let resolved_parent = if !parent_id.trim().is_empty() {
                            Some(format!("antigravity:{}", parent_id.trim()))
                        } else {
                            fork_parent.map(|p| format!("antigravity:{}", p.trim()))
                        };

                        let entry = map.entry(cid).or_default();
                        if entry.directory.is_none() && directory.is_some() {
                            entry.directory = directory;
                        }
                        // D7: NEVER mark is_subagent from parent_conversation_id / nesting_depth / agent_name!
                        entry.is_subagent = false;
                        if is_fork {
                            entry.is_fork = true;
                        }
                        if entry.parent_session_id.is_none() && resolved_parent.is_some() {
                            entry.parent_session_id = resolved_parent;
                        }
                        if entry.agent_name.is_empty() && !agent_name.trim().is_empty() {
                            entry.agent_name = agent_name;
                        }
                    }
                }
            }
        }
        let _ = std::fs::remove_dir_all(&tmp_dir);
    }
    map
}

/// 3. Antigravity transcript JSONL parser (`~/.gemini/antigravity*/brain/<id>/.system_generated/logs/transcript*.jsonl`)
pub fn parse_antigravity_file(
    path: &Path,
    start_offset: u64,
    conv_meta: Option<&AgConvMeta>,
) -> std::io::Result<Option<ParsedSessionBatch>> {
    parse_antigravity_file_with_rules(path, start_offset, conv_meta, &AutoPromptRules::default())
}

pub fn parse_antigravity_file_with_rules(
    path: &Path,
    start_offset: u64,
    conv_meta: Option<&AgConvMeta>,
    rules: &AutoPromptRules,
) -> std::io::Result<Option<ParsedSessionBatch>> {
    let sp = path.to_string_lossy().into_owned();
    let conv_id = path
        .ancestors()
        .nth(3)
        .and_then(|p| p.file_name())
        .and_then(|s| s.to_str())
        .unwrap_or("unknown");
    let session_id = format!("antigravity:{}", conv_id);
    let directory = conv_meta.and_then(|m| m.directory.clone());
    let parent_session_id = conv_meta.and_then(|m| m.parent_session_id.clone());
    let is_subagent = false; // D7: Antigravity subagent fields are display-only
    let mut first_goal = String::new();
    let mut events = Vec::new();
    let mut seq = 0i64;
    let mut turn = 0u32;
    let mut extra = ExtraSignals::default();
    // D6 (SPEC §3.3): Antigravity workspace under `/private/tmp/` or `/tmp/` -> automated `cross_review`
    if directory
        .as_deref()
        .map(is_tmp_workspace_dir)
        .unwrap_or(false)
    {
        extra.force_automated = true;
        extra.auto_kind = "cross_review".to_string();
    }

    let end_offset = stream_jsonl_lines(path, start_offset, |offset, len, line| {
        let Ok(obj) = serde_json::from_str::<Value>(line) else {
            return;
        };
        let ts_ms = parse_ts_ms(obj.get("created_at"));
        let ev_type = obj.get("type").and_then(|v| v.as_str()).unwrap_or("");
        let source = obj.get("source").and_then(|v| v.as_str()).unwrap_or("");
        let content = obj.get("content").and_then(|v| v.as_str()).unwrap_or("");

        if let Some(u) = obj.get("usage").filter(|v| v.is_object()) {
            let i = json_i64(u, "input_tokens").max(json_i64(u, "prompt_tokens"));
            let o = json_i64(u, "output_tokens").max(json_i64(u, "completion_tokens"));
            let c = json_i64(u, "cached_tokens").max(json_i64(u, "cache_read_input_tokens"));
            if i > 0 || o > 0 || c > 0 {
                extra.has_real_usage = true;
                extra.real_input_tokens += i;
                extra.real_output_tokens += o;
                extra.real_cache_tokens += c;
            }
        }

        match ev_type {
            "USER_INPUT" => {
                if is_user_interrupt_text(content) {
                    extra.user_interrupt_count += 1;
                    extra.last_event_was_interrupt = true;
                    seq += 1;
                    events.push(EventCore {
                        event_id: format!("{}:{}", session_id, seq),
                        session_id: session_id.clone(),
                        agent_id: "antigravity".into(),
                        dotted_order: make_dotted_order(turn.max(1), None, seq as u64),
                        seq,
                        ts_ms,
                        kind: EventKind::System,
                        tool_name: None,
                        is_error: false,
                        short_summary: "[Request interrupted by user]".into(),
                        pointer: PayloadPointer {
                            source_path: sp.clone(),
                            byte_offset: offset,
                            byte_len: len,
                            external_ref: None,
                        },
                        user_origin: None,
                    });
                    return;
                }
                // D3: Injected non-human messages stay in events_core for drawer inspection
                // with `user_origin = "injected"`, excluded from human turns/stats.
                if rules.is_injected_user_text(content) {
                    let compact: String = content.split_whitespace().collect::<Vec<_>>().join(" ");
                    if !compact.is_empty() {
                        seq += 1;
                        events.push(EventCore {
                            event_id: format!("{}@{}", session_id, offset),
                            session_id: session_id.clone(),
                            agent_id: "antigravity".into(),
                            dotted_order: make_dotted_order(turn.max(1), None, seq as u64),
                            seq,
                            ts_ms,
                            kind: EventKind::User,
                            tool_name: None,
                            is_error: false,
                            short_summary: truncate_chars(&compact, 220),
                            pointer: PayloadPointer {
                                source_path: sp.clone(),
                                byte_offset: offset,
                                byte_len: len,
                                external_ref: None,
                            },
                            user_origin: Some("injected".into()),
                        });
                    }
                    return;
                }
                if is_automated_prompt(content) {
                    extra.is_automated = true;
                    return;
                }
                extra.est_input_bytes += content.len() as i64;
                let cleaned = clean_user_text(content, 220);
                if !cleaned.is_empty() {
                    turn += 1;
                    seq += 1;
                    extra.last_event_was_interrupt = false;
                    if first_goal.is_empty() {
                        first_goal = cleaned.clone();
                    }
                    events.push(EventCore {
                        event_id: format!("{}@{}", session_id, offset),
                        session_id: session_id.clone(),
                        agent_id: "antigravity".into(),
                        dotted_order: make_dotted_order(turn, None, seq as u64),
                        seq,
                        ts_ms,
                        kind: EventKind::User,
                        tool_name: None,
                        is_error: false,
                        short_summary: cleaned,
                        pointer: PayloadPointer {
                            source_path: sp.clone(),
                            byte_offset: offset,
                            byte_len: len,
                            external_ref: None,
                        },
                        user_origin: Some("typed".into()),
                    });
                }
            }
            "PLANNER_RESPONSE" => {
                extra.est_output_bytes += content.len() as i64;
                if let Some(tcs) = obj.get("tool_calls").and_then(|v| v.as_array()) {
                    for tc in tcs {
                        seq += 1;
                        extra.last_event_was_interrupt = false;
                        let tname = tc
                            .get("name")
                            .and_then(|v| v.as_str())
                            .unwrap_or("tool")
                            .to_string();
                        events.push(EventCore {
                            event_id: format!("{}:{}", session_id, seq),
                            session_id: session_id.clone(),
                            agent_id: "antigravity".into(),
                            dotted_order: make_dotted_order(turn.max(1), None, seq as u64),
                            seq,
                            ts_ms,
                            kind: EventKind::ToolCall,
                            tool_name: Some(tname.clone()),
                            is_error: false,
                            short_summary: tname,
                            pointer: PayloadPointer {
                                source_path: sp.clone(),
                                byte_offset: offset,
                                byte_len: len,
                                external_ref: None,
                            },
                            user_origin: None,
                        });
                    }
                }
                let compact: String = content.split_whitespace().collect::<Vec<_>>().join(" ");
                if !compact.is_empty() {
                    seq += 1;
                    extra.last_event_was_interrupt = false;
                    events.push(EventCore {
                        event_id: format!("{}:{}", session_id, seq),
                        session_id: session_id.clone(),
                        agent_id: "antigravity".into(),
                        dotted_order: make_dotted_order(turn.max(1), None, seq as u64),
                        seq,
                        ts_ms,
                        kind: EventKind::Assistant,
                        tool_name: None,
                        is_error: false,
                        short_summary: truncate_chars(&compact, 220),
                        pointer: PayloadPointer {
                            source_path: sp.clone(),
                            byte_offset: offset,
                            byte_len: len,
                            external_ref: None,
                        },
                        user_origin: None,
                    });
                }
            }
            "GENERIC" if source == "MODEL" => {
                extra.est_input_bytes += content.len() as i64;
                let compact: String = content.split_whitespace().collect::<Vec<_>>().join(" ");
                if !compact.is_empty() {
                    seq += 1;
                    let is_err = looks_like_error(&compact);
                    events.push(EventCore {
                        event_id: format!("{}:{}", session_id, seq),
                        session_id: session_id.clone(),
                        agent_id: "antigravity".into(),
                        dotted_order: make_dotted_order(turn.max(1), None, seq as u64),
                        seq,
                        ts_ms,
                        kind: EventKind::ToolResult,
                        tool_name: None,
                        is_error: is_err,
                        short_summary: truncate_chars(&compact, 220),
                        pointer: PayloadPointer {
                            source_path: sp.clone(),
                            byte_offset: offset,
                            byte_len: len,
                            external_ref: None,
                        },
                        user_origin: None,
                    });
                }
            }
            _ => {}
        }
    })?;

    if events.is_empty() && start_offset == 0 {
        return Ok(None);
    }
    let meta = std::fs::metadata(path)?;
    let fallback_ts = meta.mtime() * 1000;
    let cursor = file_meta_cursor(path, "antigravity", end_offset)?;
    Ok(Some(finalize_session_batch(
        session_id,
        "antigravity",
        sp,
        directory,
        parent_session_id,
        is_subagent,
        events,
        first_goal,
        fallback_ts,
        cursor,
        &extra,
        rules,
    )))
}

/// 4. Grok session directory parser (`~/.grok/sessions/<dir>/<session_id>/`)
pub fn parse_grok_session_dir(
    dir: &Path,
    start_offset: u64,
) -> std::io::Result<Option<ParsedSessionBatch>> {
    parse_grok_session_dir_with_rules(dir, start_offset, &AutoPromptRules::default())
}

pub fn parse_grok_session_dir_with_rules(
    dir: &Path,
    start_offset: u64,
    rules: &AutoPromptRules,
) -> std::io::Result<Option<ParsedSessionBatch>> {
    let chat_path = dir.join("chat_history.jsonl");
    if !chat_path.is_file() {
        return Ok(None);
    }
    let sp = chat_path.to_string_lossy().into_owned();
    let sess_name = dir
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("unknown");
    let session_id = format!("grok:{}", sess_name);

    let mut extra = ExtraSignals::default();
    if let Ok(sig_raw) = std::fs::read_to_string(dir.join("signals.json")) {
        if let Ok(sig) = serde_json::from_str::<Value>(&sig_raw) {
            extra.grok_turns = sig.get("turnCount").and_then(|v| v.as_i64()).unwrap_or(0);
            extra.grok_errors = sig.get("errorCount").and_then(|v| v.as_i64()).unwrap_or(0);
            extra.grok_tool_failures = sig
                .get("toolFailureCount")
                .and_then(|v| v.as_i64())
                .unwrap_or(0);
            extra.grok_cancellations = sig
                .get("cancellationCount")
                .and_then(|v| v.as_i64())
                .unwrap_or(0);
            extra.grok_regenerations = sig
                .get("regenerationCount")
                .and_then(|v| v.as_i64())
                .unwrap_or(0);
            extra.grok_reverted = sig
                .get("hasReverted")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
        }
    }

    let mut summary_title = String::new();
    let mut summary_ts = 0i64;
    if let Ok(sum_raw) = std::fs::read_to_string(dir.join("summary.json")) {
        if let Ok(sum) = serde_json::from_str::<Value>(&sum_raw) {
            summary_ts = parse_ts_ms(sum.get("updated_at").or_else(|| sum.get("created_at")));
            if let Some(t) = sum
                .get("session_summary")
                .or_else(|| sum.get("info").and_then(|i| i.get("title")))
                .and_then(|v| v.as_str())
            {
                summary_title = clean_user_text(t, 200);
            }
        }
    }

    let mut first_goal = summary_title;
    let mut events = Vec::new();
    let mut seq = 0i64;
    let mut turn = 0u32;

    let end_offset = stream_jsonl_lines(&chat_path, start_offset, |offset, len, line| {
        let Ok(obj) = serde_json::from_str::<Value>(line) else {
            return;
        };
        let t = obj.get("type").and_then(|v| v.as_str()).unwrap_or("");
        let ts_ms = parse_ts_ms(obj.get("timestamp")).max(summary_ts);
        if let Some(u) = obj.get("usage").filter(|v| v.is_object()) {
            let i = json_i64(u, "input_tokens").max(json_i64(u, "prompt_tokens"));
            let o = json_i64(u, "output_tokens").max(json_i64(u, "completion_tokens"));
            let c = json_i64(u, "cached_tokens").max(json_i64(u, "cache_read_input_tokens"));
            if i > 0 || o > 0 || c > 0 {
                extra.has_real_usage = true;
                extra.real_input_tokens += i;
                extra.real_output_tokens += o;
                extra.real_cache_tokens += c;
            }
        }
        match t {
            "user" => {
                if obj.get("synthetic_reason").is_some() {
                    return;
                }
                let raw = extract_text_from_content(obj.get("content").unwrap_or(&Value::Null));
                if is_user_interrupt_text(&raw) {
                    extra.user_interrupt_count += 1;
                    extra.last_event_was_interrupt = true;
                    return;
                }
                if rules.is_injected_user_text(&raw) {
                    let compact: String = raw.split_whitespace().collect::<Vec<_>>().join(" ");
                    if !compact.is_empty() {
                        seq += 1;
                        events.push(EventCore {
                            event_id: format!("{}@{}", session_id, offset),
                            session_id: session_id.clone(),
                            agent_id: "grok".into(),
                            dotted_order: make_dotted_order(turn.max(1), None, seq as u64),
                            seq,
                            ts_ms,
                            kind: EventKind::User,
                            tool_name: None,
                            is_error: false,
                            short_summary: truncate_chars(&compact, 220),
                            pointer: PayloadPointer {
                                source_path: sp.clone(),
                                byte_offset: offset,
                                byte_len: len,
                                external_ref: None,
                            },
                            user_origin: Some("injected".into()),
                        });
                    }
                    return;
                }
                if is_automated_prompt(&raw) {
                    extra.is_automated = true;
                    return;
                }
                extra.est_input_bytes += raw.len() as i64;
                let cleaned = clean_user_text(&raw, 220);
                if !cleaned.is_empty() {
                    turn += 1;
                    seq += 1;
                    extra.last_event_was_interrupt = false;
                    if first_goal.is_empty() {
                        first_goal = cleaned.clone();
                    }
                    events.push(EventCore {
                        event_id: format!("{}@{}", session_id, offset),
                        session_id: session_id.clone(),
                        agent_id: "grok".into(),
                        dotted_order: make_dotted_order(turn, None, seq as u64),
                        seq,
                        ts_ms,
                        kind: EventKind::User,
                        tool_name: None,
                        is_error: false,
                        short_summary: cleaned,
                        pointer: PayloadPointer {
                            source_path: sp.clone(),
                            byte_offset: offset,
                            byte_len: len,
                            external_ref: None,
                        },
                        user_origin: Some("typed".into()),
                    });
                }
            }
            "assistant" => {
                let raw = extract_text_from_content(obj.get("content").unwrap_or(&Value::Null));
                extra.est_output_bytes += raw.len() as i64;
                let compact: String = raw.split_whitespace().collect::<Vec<_>>().join(" ");
                if !compact.is_empty() {
                    seq += 1;
                    extra.last_event_was_interrupt = false;
                    events.push(EventCore {
                        event_id: format!("{}:{}", session_id, seq),
                        session_id: session_id.clone(),
                        agent_id: "grok".into(),
                        dotted_order: make_dotted_order(turn.max(1), None, seq as u64),
                        seq,
                        ts_ms,
                        kind: EventKind::Assistant,
                        tool_name: None,
                        is_error: false,
                        short_summary: truncate_chars(&compact, 220),
                        pointer: PayloadPointer {
                            source_path: sp.clone(),
                            byte_offset: offset,
                            byte_len: len,
                            external_ref: None,
                        },
                        user_origin: None,
                    });
                }
            }
            "tool_call" | "tool_use" => {
                seq += 1;
                extra.last_event_was_interrupt = false;
                let tname = obj
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("tool")
                    .to_string();
                events.push(EventCore {
                    event_id: format!("{}:{}", session_id, seq),
                    session_id: session_id.clone(),
                    agent_id: "grok".into(),
                    dotted_order: make_dotted_order(turn.max(1), None, seq as u64),
                    seq,
                    ts_ms,
                    kind: EventKind::ToolCall,
                    tool_name: Some(tname.clone()),
                    is_error: false,
                    short_summary: tname,
                    pointer: PayloadPointer {
                        source_path: sp.clone(),
                        byte_offset: offset,
                        byte_len: len,
                        external_ref: None,
                    },
                    user_origin: None,
                });
            }
            "tool_result" | "tool" => {
                seq += 1;
                let raw = extract_text_from_content(obj.get("content").unwrap_or(&Value::Null));
                extra.est_input_bytes += raw.len() as i64;
                let compact: String = raw.split_whitespace().collect::<Vec<_>>().join(" ");
                let err = looks_like_error(&compact);
                events.push(EventCore {
                    event_id: format!("{}:{}", session_id, seq),
                    session_id: session_id.clone(),
                    agent_id: "grok".into(),
                    dotted_order: make_dotted_order(turn.max(1), None, seq as u64),
                    seq,
                    ts_ms,
                    kind: EventKind::ToolResult,
                    tool_name: None,
                    is_error: err,
                    short_summary: truncate_chars(&compact, 220),
                    pointer: PayloadPointer {
                        source_path: sp.clone(),
                        byte_offset: offset,
                        byte_len: len,
                        external_ref: None,
                    },
                    user_origin: None,
                });
            }
            _ => {}
        }
    })?;

    if events.is_empty() && start_offset == 0 {
        return Ok(None);
    }
    let meta = std::fs::metadata(&chat_path)?;
    let fallback_ts = summary_ts.max(meta.mtime() * 1000);
    let cursor = file_meta_cursor(&chat_path, "grok", end_offset)?;
    Ok(Some(finalize_session_batch(
        session_id,
        "grok",
        sp,
        None,
        None,
        false,
        events,
        first_goal,
        fallback_ts,
        cursor,
        &extra,
        rules,
    )))
}
