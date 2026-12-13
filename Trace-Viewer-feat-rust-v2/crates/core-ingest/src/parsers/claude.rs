use std::collections::{HashMap, HashSet};
use std::os::unix::fs::MetadataExt;
use std::path::Path;

use core_model::{make_dotted_order, AutoPromptRules, EventCore, EventKind, PayloadPointer};
use serde_json::Value;

use crate::triage::{
    clean_user_text, is_automated_prompt, is_user_interrupt_text, looks_like_error, truncate_chars,
    ExtraSignals,
};

use super::{
    extract_text_from_content, file_meta_cursor, finalize_session_batch, json_i64, parse_ts_ms,
    stream_jsonl_lines, ParsedSessionBatch,
};

/// 1. Claude Code JSONL parser (`~/.claude/projects/*/*.jsonl`).
///
/// Extracts real `message.usage` deduplicated by `message.id` and excludes `isSidechain == true`.
pub fn parse_claude_code_file(
    path: &Path,
    start_offset: u64,
) -> std::io::Result<Option<ParsedSessionBatch>> {
    parse_claude_code_file_with_rules(path, start_offset, &AutoPromptRules::default())
}

pub fn parse_claude_code_file_with_rules(
    path: &Path,
    start_offset: u64,
    rules: &AutoPromptRules,
) -> std::io::Result<Option<ParsedSessionBatch>> {
    let sp = path.to_string_lossy().into_owned();
    let is_subagent = sp.contains("/subagents/");
    let file_stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("unknown")
        .to_string();
    let mut session_id = format!("claude:{}", file_stem);
    let mut directory: Option<String> = None;
    let mut first_goal = String::new();
    let mut events = Vec::new();
    let mut seq = 0i64;
    let mut turn = 0u32;
    let mut extra = ExtraSignals::default();

    // Deduplicate streaming assistant chunks by `message.id` -> (input, output, cache)
    let mut usage_by_msg_id: HashMap<String, (i64, i64, i64)> = HashMap::new();
    // Deduplicate queued_command interjections by source_uuid/delivery_id and against adjacent user turns
    let mut seen_queued_ids: HashSet<String> = HashSet::new();
    let mut recent_user_texts: Vec<(String, i64)> = Vec::new();

    let end_offset = stream_jsonl_lines(path, start_offset, |offset, len, line| {
        if !line.contains("\"user\"")
            && !line.contains("\"assistant\"")
            && !line.contains("\"tool_result\"")
            && !line.contains("\"tool_use\"")
            && !line.contains("\"usage\"")
            && !line.contains("\"queued_command\"")
        {
            return;
        }
        let Ok(obj) = serde_json::from_str::<Value>(line) else {
            return;
        };

        // Exclude sidechain subagent traces embedded in parent JSONL from token & turn counts!
        if !is_subagent && obj.get("isSidechain").and_then(|v| v.as_bool()) == Some(true) {
            return;
        }

        if directory.is_none() {
            directory = obj
                .get("cwd")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string());
        }
        if !is_subagent {
            if let Some(sid) = obj.get("sessionId").and_then(|v| v.as_str()) {
                if !sid.is_empty() {
                    session_id = format!("claude:{}", sid);
                }
            }
        }

        let ts_ms = parse_ts_ms(obj.get("timestamp"));
        let top_type = obj.get("type").and_then(|v| v.as_str()).unwrap_or("");

        // Capture human mid-turn queued interjections (`type: "attachment"` + `attachment.type == "queued_command"`).
        // Excludes background `task-notification` injections and deduplicates by source_uuid/delivery_id.
        if top_type == "attachment" {
            if let Some(att) = obj.get("attachment").filter(|v| v.is_object()) {
                if att.get("type").and_then(|v| v.as_str()) == Some("queued_command") {
                    let cmd_mode = att
                        .get("commandMode")
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    let origin_kind = att
                        .get("origin")
                        .and_then(|o| o.get("kind"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("");
                    let human_turn = att
                        .get("humanTurn")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    // D2 (SPEC §4): strictly require humanTurn == true OR origin.kind == "human"
                    // and exclude task-notification background deliveries.
                    if cmd_mode == "task-notification"
                        || origin_kind == "task-notification"
                        || !(human_turn || origin_kind == "human")
                    {
                        return;
                    }
                    let dedup_key = att
                        .get("source_uuid")
                        .or_else(|| att.get("delivery_id"))
                        .and_then(|v| v.as_str())
                        .filter(|s| !s.is_empty())
                        .map(|s| s.to_string());
                    if let Some(k) = dedup_key {
                        if !seen_queued_ids.insert(k) {
                            return;
                        }
                    }
                    let raw = extract_text_from_content(att.get("prompt").unwrap_or(&Value::Null));
                    if is_user_interrupt_text(&raw) || is_automated_prompt(&raw) {
                        return;
                    }
                    let cleaned = clean_user_text(&raw, 220);
                    let summary = if cleaned.is_empty() {
                        let c: String = raw.split_whitespace().collect::<Vec<_>>().join(" ");
                        if c.is_empty() {
                            return;
                        }
                        truncate_chars(&c, 220)
                    } else {
                        cleaned
                    };
                    extra.est_input_bytes += raw.len() as i64;
                    extra.queued_count += 1;
                    extra.last_event_was_interrupt = false;
                    seq += 1;
                    if first_goal.is_empty() {
                        first_goal = summary.clone();
                    }
                    events.push(EventCore {
                        event_id: format!("{}@{}", session_id, offset),
                        session_id: session_id.clone(),
                        agent_id: "claude-code".into(),
                        dotted_order: make_dotted_order(turn.max(1), None, seq as u64),
                        seq,
                        ts_ms,
                        kind: EventKind::User,
                        tool_name: Some("queued".into()),
                        is_error: false,
                        short_summary: summary,
                        pointer: PayloadPointer {
                            source_path: sp.clone(),
                            byte_offset: offset,
                            byte_len: len,
                            external_ref: None,
                        },
                        user_origin: Some("queued".into()),
                    });
                }
            }
            return;
        }

        // Strictly process canonical `user` / `assistant` entries ONLY.
        // Skips `api-request-blob`, `api-request`, `queue-operation`, `system`, etc.,
        // which re-embed full prompt histories / tool outputs and otherwise inflate turns 2x-5x.
        if !matches!(top_type, "user" | "assistant") {
            return;
        }
        // D3 (SPEC §3.2, §4): Claude Code `isCompactSummary` non-human messages are STILL stored
        // in `events_core` with `user_origin = "injected"` (so trace drawer shows them), but
        // excluded from all human counts, goals, presence, and corrections.
        let is_compact = obj
            .get("isCompactSummary")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let is_transcript_only = obj
            .get("isVisibleInTranscriptOnly")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        if top_type == "user" && (is_compact || is_transcript_only) {
            if is_compact {
                let raw = obj
                    .get("message")
                    .and_then(|m| m.get("content"))
                    .map(extract_text_from_content)
                    .unwrap_or_default();
                let compact: String = raw.split_whitespace().collect::<Vec<_>>().join(" ");
                let summary = if compact.is_empty() {
                    "[上下文压缩续接]".to_string()
                } else {
                    truncate_chars(&compact, 220)
                };
                seq += 1;
                events.push(EventCore {
                    event_id: format!("{}@{}", session_id, offset),
                    session_id: session_id.clone(),
                    agent_id: "claude-code".into(),
                    dotted_order: make_dotted_order(turn.max(1), None, seq as u64),
                    seq,
                    ts_ms,
                    kind: EventKind::User,
                    tool_name: None,
                    is_error: false,
                    short_summary: summary,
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
        let is_meta = obj.get("isMeta").and_then(|v| v.as_bool()).unwrap_or(false);
        let msg = obj.get("message");

        // Parse real `message.usage` (deduplicated by `message.id` across streamed content blocks)
        if let Some(usage) = msg.and_then(|m| m.get("usage")).filter(|u| u.is_object()) {
            let in_tok = json_i64(usage, "input_tokens");
            let out_tok = json_i64(usage, "output_tokens");
            let cache_read = json_i64(usage, "cache_read_input_tokens");
            let cache_create = json_i64(usage, "cache_creation_input_tokens");
            let cache_tok = cache_read + cache_create;
            if in_tok > 0 || out_tok > 0 || cache_tok > 0 {
                let msg_key = msg
                    .and_then(|m| m.get("id"))
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| format!("line:{}", offset));
                let entry = usage_by_msg_id.entry(msg_key).or_insert((0, 0, 0));
                entry.0 = entry.0.max(in_tok);
                entry.1 = entry.1.max(out_tok);
                entry.2 = entry.2.max(cache_tok);
            }
        }

        let role = msg
            .and_then(|m| m.get("role"))
            .and_then(|v| v.as_str())
            .unwrap_or(top_type);
        let content = msg.and_then(|m| m.get("content"));

        let push_user_text =
            |raw: &str,
             turn: &mut u32,
             seq: &mut i64,
             first_goal: &mut String,
             events: &mut Vec<EventCore>,
             extra: &mut ExtraSignals,
             recent_user_texts: &mut Vec<(String, i64)>| {
                if is_user_interrupt_text(raw) {
                    extra.user_interrupt_count += 1;
                    extra.last_event_was_interrupt = true;
                    *seq += 1;
                    events.push(EventCore {
                        event_id: format!("{}:{}", session_id, *seq),
                        session_id: session_id.clone(),
                        agent_id: "claude-code".into(),
                        dotted_order: make_dotted_order((*turn).max(1), None, *seq as u64),
                        seq: *seq,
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
                if rules.is_injected_user_text(raw) {
                    let compact: String = raw.split_whitespace().collect::<Vec<_>>().join(" ");
                    if !compact.is_empty() {
                        *seq += 1;
                        events.push(EventCore {
                            event_id: format!("{}@{}", session_id, offset),
                            session_id: session_id.clone(),
                            agent_id: "claude-code".into(),
                            dotted_order: make_dotted_order((*turn).max(1), None, *seq as u64),
                            seq: *seq,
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
                if is_meta || is_automated_prompt(raw) {
                    if is_automated_prompt(raw) {
                        extra.is_automated = true;
                    }
                    return;
                }
                extra.est_input_bytes += raw.len() as i64;
                let cleaned = clean_user_text(raw, 220);
                if !cleaned.is_empty() {
                    if recent_user_texts
                        .iter()
                        .rev()
                        .take(6)
                        .any(|(t, prev_ts)| *t == cleaned && (ts_ms - *prev_ts).abs() <= 10_000)
                    {
                        return;
                    }
                    recent_user_texts.push((cleaned.clone(), ts_ms));
                    *turn += 1;
                    *seq += 1;
                    extra.last_event_was_interrupt = false;
                    if first_goal.is_empty() {
                        *first_goal = cleaned.clone();
                    }
                    events.push(EventCore {
                        event_id: format!("{}:{}", session_id, *seq),
                        session_id: session_id.clone(),
                        agent_id: "claude-code".into(),
                        dotted_order: make_dotted_order(*turn, None, *seq as u64),
                        seq: *seq,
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
            };

        match role {
            "user" => {
                if let Some(Value::Array(items)) = content {
                    let mut text_blocks: Vec<&str> = Vec::new();
                    for item in items {
                        let itype = item.get("type").and_then(|v| v.as_str()).unwrap_or("");
                        if itype == "tool_result" {
                            seq += 1;
                            let is_err = item
                                .get("is_error")
                                .and_then(|v| v.as_bool())
                                .unwrap_or(false);
                            let txt = extract_text_from_content(
                                item.get("content").unwrap_or(&Value::Null),
                            );
                            extra.est_input_bytes += txt.len() as i64;
                            if is_user_interrupt_text(&txt) {
                                extra.user_interrupt_count += 1;
                                extra.last_event_was_interrupt = true;
                                events.push(EventCore {
                                    event_id: format!("{}:{}", session_id, seq),
                                    session_id: session_id.clone(),
                                    agent_id: "claude-code".into(),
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
                            } else {
                                let err_flag = is_err || looks_like_error(&txt);
                                events.push(EventCore {
                                    event_id: format!("{}:{}", session_id, seq),
                                    session_id: session_id.clone(),
                                    agent_id: "claude-code".into(),
                                    dotted_order: make_dotted_order(turn.max(1), None, seq as u64),
                                    seq,
                                    ts_ms,
                                    kind: EventKind::ToolResult,
                                    tool_name: None,
                                    is_error: err_flag,
                                    short_summary: truncate_chars(
                                        &txt.split_whitespace().collect::<Vec<_>>().join(" "),
                                        220,
                                    ),
                                    pointer: PayloadPointer {
                                        source_path: sp.clone(),
                                        byte_offset: offset,
                                        byte_len: len,
                                        external_ref: None,
                                    },
                                    user_origin: None,
                                });
                            }
                        } else if itype == "text" {
                            let raw = item.get("text").and_then(|v| v.as_str()).unwrap_or("");
                            if is_user_interrupt_text(raw) {
                                push_user_text(
                                    raw,
                                    &mut turn,
                                    &mut seq,
                                    &mut first_goal,
                                    &mut events,
                                    &mut extra,
                                    &mut recent_user_texts,
                                );
                            } else if !raw.trim().is_empty() {
                                text_blocks.push(raw);
                            }
                        }
                    }
                    // Combine multiple text blocks in a single user JSONL message into at most 1 turn
                    if !text_blocks.is_empty() {
                        let joined = text_blocks.join("\n");
                        push_user_text(
                            &joined,
                            &mut turn,
                            &mut seq,
                            &mut first_goal,
                            &mut events,
                            &mut extra,
                            &mut recent_user_texts,
                        );
                    }
                } else if let Some(c) = content {
                    let raw = extract_text_from_content(c);
                    push_user_text(
                        &raw,
                        &mut turn,
                        &mut seq,
                        &mut first_goal,
                        &mut events,
                        &mut extra,
                        &mut recent_user_texts,
                    );
                }
            }
            "assistant" => {
                if let Some(Value::Array(items)) = content {
                    for item in items {
                        let itype = item.get("type").and_then(|v| v.as_str()).unwrap_or("");
                        if itype == "tool_use" {
                            seq += 1;
                            extra.last_event_was_interrupt = false;
                            let tname = item
                                .get("name")
                                .and_then(|v| v.as_str())
                                .unwrap_or("tool")
                                .to_string();
                            let input_val = item.get("input");
                            if let Some(iv) = input_val {
                                extra.est_output_bytes += iv.to_string().len() as i64;
                            }
                            let hint = input_val
                                .and_then(|v| {
                                    v.get("command")
                                        .or_else(|| v.get("file_path"))
                                        .or_else(|| v.get("path"))
                                        .or_else(|| v.get("pattern"))
                                        .and_then(|s| s.as_str())
                                })
                                .unwrap_or("");
                            events.push(EventCore {
                                event_id: format!("{}:{}", session_id, seq),
                                session_id: session_id.clone(),
                                agent_id: "claude-code".into(),
                                dotted_order: make_dotted_order(turn.max(1), None, seq as u64),
                                seq,
                                ts_ms,
                                kind: EventKind::ToolCall,
                                tool_name: Some(tname.clone()),
                                is_error: false,
                                short_summary: truncate_chars(
                                    format!("{} {}", tname, hint).trim(),
                                    200,
                                ),
                                pointer: PayloadPointer {
                                    source_path: sp.clone(),
                                    byte_offset: offset,
                                    byte_len: len,
                                    external_ref: None,
                                },
                                user_origin: None,
                            });
                        } else if itype == "text" {
                            let raw = item.get("text").and_then(|v| v.as_str()).unwrap_or("");
                            extra.est_output_bytes += raw.len() as i64;
                            let compact: String =
                                raw.split_whitespace().collect::<Vec<_>>().join(" ");
                            if !compact.is_empty() {
                                seq += 1;
                                extra.last_event_was_interrupt = false;
                                events.push(EventCore {
                                    event_id: format!("{}:{}", session_id, seq),
                                    session_id: session_id.clone(),
                                    agent_id: "claude-code".into(),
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
                        } else if itype == "thinking" {
                            let raw = item.get("thinking").and_then(|v| v.as_str()).unwrap_or("");
                            extra.est_output_bytes += raw.len() as i64;
                        }
                    }
                }
            }
            _ => {}
        }
    })?;

    if !usage_by_msg_id.is_empty() {
        extra.has_real_usage = true;
        for (in_t, out_t, cache_t) in usage_by_msg_id.values() {
            extra.real_input_tokens += *in_t;
            extra.real_output_tokens += *out_t;
            extra.real_cache_tokens += *cache_t;
        }
    }

    if events.is_empty() && start_offset == 0 {
        return Ok(None);
    }
    let meta = std::fs::metadata(path)?;
    let fallback_ts = meta.mtime() * 1000;
    let cursor = file_meta_cursor(path, "claude-code", end_offset)?;
    Ok(Some(finalize_session_batch(
        session_id,
        "claude-code",
        sp,
        directory,
        None,
        is_subagent,
        events,
        first_goal,
        fallback_ts,
        cursor,
        &extra,
        rules,
    )))
}
