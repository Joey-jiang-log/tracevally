use std::collections::HashMap;
use std::path::Path;

use core_model::{make_dotted_order, EventCore, EventKind, PayloadPointer};
use rusqlite::{Connection, OptionalExtension};
use serde_json::Value;

use crate::triage::{
    clean_user_text, is_automated_prompt, is_user_interrupt_text, looks_like_error, truncate_chars,
    ExtraSignals,
};

use super::{extract_text_from_content, json_i64, parse_ts_ms, stream_jsonl_lines};

// ============================================================================
// 5. Cursor parsers (`~/.cursor/projects/*/agent-transcripts/*.jsonl` +
//    indexed read-only `state.vscdb` composerData/bubbleId bridge)
// ============================================================================

pub struct CursorParsedData {
    pub events: Vec<EventCore>,
    pub first_goal: String,
    pub is_subagent: bool,
    pub extra: ExtraSignals,
}

/// Parse a Cursor agent-transcript JSONL file (`{"role":"user","message":{"content":[...]}}`).
pub fn parse_cursor_jsonl_events(
    path: &Path,
    session_id: &str,
    start_offset: u64,
) -> std::io::Result<(CursorParsedData, u64)> {
    let sp = path.to_string_lossy().into_owned();
    let mut events = Vec::new();
    let mut first_goal = String::new();
    let mut extra = ExtraSignals::default();
    let mut seq = 0i64;
    let mut turn = 0u32;

    let end_offset = stream_jsonl_lines(path, start_offset, |offset, len, line| {
        let Ok(obj) = serde_json::from_str::<Value>(line) else {
            return;
        };
        let ts_ms = parse_ts_ms(obj.get("timestamp").or_else(|| obj.get("createdAt")));
        let top_type = obj.get("type").and_then(|v| v.as_str()).unwrap_or("");
        if top_type == "turn_ended" {
            let status = obj.get("status").and_then(|v| v.as_str()).unwrap_or("");
            let err_txt = obj.get("error").and_then(|v| v.as_str()).unwrap_or("");
            if status == "error" && is_user_interrupt_text(err_txt) {
                extra.user_interrupt_count += 1;
                extra.last_event_was_interrupt = true;
                seq += 1;
                events.push(EventCore {
                    event_id: format!("{}:{}", session_id, seq),
                    session_id: session_id.to_string(),
                    agent_id: "cursor".into(),
                    dotted_order: make_dotted_order(turn.max(1), None, seq as u64),
                    seq,
                    ts_ms,
                    kind: EventKind::System,
                    tool_name: None,
                    is_error: false,
                    short_summary: truncate_chars(err_txt, 160),
                    pointer: PayloadPointer {
                        source_path: sp.clone(),
                        byte_offset: offset,
                        byte_len: len,
                        external_ref: None,
                    },
                    user_origin: None,
                });
            } else if status == "error" && !err_txt.is_empty() {
                seq += 1;
                events.push(EventCore {
                    event_id: format!("{}:{}", session_id, seq),
                    session_id: session_id.to_string(),
                    agent_id: "cursor".into(),
                    dotted_order: make_dotted_order(turn.max(1), None, seq as u64),
                    seq,
                    ts_ms,
                    kind: EventKind::Error,
                    tool_name: None,
                    is_error: true,
                    short_summary: truncate_chars(err_txt, 220),
                    pointer: PayloadPointer {
                        source_path: sp.clone(),
                        byte_offset: offset,
                        byte_len: len,
                        external_ref: None,
                    },
                    user_origin: None,
                });
            }
            return;
        }

        let role = obj
            .get("role")
            .and_then(|v| v.as_str())
            .or_else(|| {
                obj.get("message")
                    .and_then(|m| m.get("role"))
                    .and_then(|v| v.as_str())
            })
            .unwrap_or("");
        let content = obj
            .get("message")
            .and_then(|m| m.get("content"))
            .or_else(|| obj.get("content"));

        match role {
            "user" => {
                if let Some(c) = content {
                    let raw = extract_text_from_content(c);
                    if is_user_interrupt_text(&raw) {
                        extra.user_interrupt_count += 1;
                        extra.last_event_was_interrupt = true;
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
                            event_id: format!("{}:{}", session_id, seq),
                            session_id: session_id.to_string(),
                            agent_id: "cursor".into(),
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
                            let hint = item
                                .get("input")
                                .and_then(|v| {
                                    v.get("path")
                                        .or_else(|| v.get("pattern"))
                                        .or_else(|| v.get("command"))
                                        .or_else(|| v.get("glob_pattern"))
                                        .and_then(|s| s.as_str())
                                })
                                .unwrap_or("");
                            events.push(EventCore {
                                event_id: format!("{}:{}", session_id, seq),
                                session_id: session_id.to_string(),
                                agent_id: "cursor".into(),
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
                                    session_id: session_id.to_string(),
                                    agent_id: "cursor".into(),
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
                    }
                } else if let Some(c) = content {
                    let raw = extract_text_from_content(c);
                    extra.est_output_bytes += raw.len() as i64;
                    let compact: String = raw.split_whitespace().collect::<Vec<_>>().join(" ");
                    if !compact.is_empty() {
                        seq += 1;
                        extra.last_event_was_interrupt = false;
                        events.push(EventCore {
                            event_id: format!("{}:{}", session_id, seq),
                            session_id: session_id.to_string(),
                            agent_id: "cursor".into(),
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
            }
            _ => {}
        }
    })?;

    Ok((
        CursorParsedData {
            events,
            first_goal,
            is_subagent: sp.contains("/subagents/"),
            extra,
        },
        end_offset,
    ))
}

fn read_kv_string(val: rusqlite::types::ValueRef<'_>) -> Option<String> {
    match val {
        rusqlite::types::ValueRef::Text(b) => Some(String::from_utf8_lossy(b).into_owned()),
        rusqlite::types::ValueRef::Blob(b) => Some(String::from_utf8_lossy(b).into_owned()),
        _ => None,
    }
}

/// Extract plain text from Cursor's Lexical `richText` JSON fallback when `text` is empty.
fn extract_cursor_richtext(raw: &str) -> String {
    let Ok(val) = serde_json::from_str::<Value>(raw) else {
        return String::new();
    };
    let mut parts = Vec::new();
    fn walk(v: &Value, out: &mut Vec<String>) {
        match v {
            Value::Object(map) => {
                if let Some(t) = map.get("text").and_then(|x| x.as_str()) {
                    if !t.is_empty() {
                        out.push(t.to_string());
                    }
                }
                if let Some(children) = map.get("children") {
                    walk(children, out);
                }
                if let Some(root) = map.get("root") {
                    walk(root, out);
                }
            }
            Value::Array(arr) => {
                for x in arr {
                    walk(x, out);
                }
            }
            _ => {}
        }
    }
    walk(&val, &mut parts);
    parts.join(" ")
}

/// Read a single Cursor composer session from `state.vscdb` via O(log N) primary-key lookups.
/// Uses `cursorDiskKV` (`composerData:<id>` + indexed range `bubbleId:<id>:*`) without ever
/// full-scanning the 600MB database!
pub fn parse_cursor_composer_from_vscdb(
    conn: &Connection,
    vscdb_path_str: &str,
    composer_id: &str,
    session_id: &str,
) -> Option<CursorParsedData> {
    let cd_key = format!("composerData:{}", composer_id);
    let cd_raw: Option<String> = conn
        .query_row(
            "SELECT value FROM cursorDiskKV WHERE key = ?1",
            [&cd_key],
            |r| Ok(read_kv_string(r.get_ref(0)?)),
        )
        .optional()
        .ok()
        .flatten()
        .flatten();
    let cd_str = cd_raw?;
    let cd: Value = serde_json::from_str(&cd_str).ok()?;

    let mut is_subagent = cd
        .get("isBestOfNSubcomposer")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if !is_subagent {
        if let Ok(Some(flag)) = conn
            .query_row(
                "SELECT isSubagent FROM composerHeaders WHERE composerId = ?1",
                [composer_id],
                |r| r.get::<_, i64>(0),
            )
            .optional()
        {
            if flag != 0 {
                is_subagent = true;
            }
        }
    }

    // Indexed range scan on `key` for all bubbles belonging to this composer
    let prefix_start = format!("bubbleId:{}:", composer_id);
    let prefix_end = format!("bubbleId:{};", composer_id);
    let mut bubbles_map: HashMap<String, String> = HashMap::new();
    if let Ok(mut stmt) =
        conn.prepare_cached("SELECT key, value FROM cursorDiskKV WHERE key >= ?1 AND key < ?2")
    {
        if let Ok(rows) = stmt.query_map([&prefix_start, &prefix_end], |r| {
            let k: String = r.get(0)?;
            let v = read_kv_string(r.get_ref(1)?);
            Ok((k, v))
        }) {
            for row in rows.flatten() {
                if let (k, Some(v)) = row {
                    if let Some(bid) = k.strip_prefix(&prefix_start) {
                        bubbles_map.insert(bid.to_string(), v);
                    }
                }
            }
        }
    }

    let mut events = Vec::new();
    let mut first_goal = String::new();
    let mut extra = ExtraSignals::default();
    let mut seq = 0i64;
    let mut turn = 0u32;

    let headers = cd
        .get("fullConversationHeadersOnly")
        .and_then(|v| v.as_array());
    let inline_conv = cd.get("conversation").and_then(|v| v.as_array());

    // Build ordered (bubble_key, header_ts_ms, bubble_value) sequence
    let mut ordered_bubbles: Vec<(String, i64, Value)> = Vec::new();
    if let Some(hdrs) = headers {
        for h in hdrs {
            let Some(bid) = h.get("bubbleId").and_then(|v| v.as_str()) else {
                continue;
            };
            let h_ts = parse_ts_ms(h.get("startedAtMs").or_else(|| h.get("createdAt")));
            if let Some(raw_b) = bubbles_map.get(bid) {
                if let Ok(bval) = serde_json::from_str::<Value>(raw_b) {
                    ordered_bubbles.push((format!("bubbleId:{}:{}", composer_id, bid), h_ts, bval));
                }
            }
        }
    } else if let Some(conv) = inline_conv {
        for (i, bval) in conv.iter().enumerate() {
            let bid = bval
                .get("bubbleId")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .unwrap_or_else(|| format!("inline-{}", i));
            let b_ts = parse_ts_ms(bval.get("createdAt").or_else(|| bval.get("timestamp")));
            ordered_bubbles.push((
                format!("bubbleId:{}:{}", composer_id, bid),
                b_ts,
                bval.clone(),
            ));
        }
    }

    for (bkey, header_ts, b) in ordered_bubbles {
        let btype = b.get("type").and_then(|v| v.as_i64()).unwrap_or(0);
        let ts_ms = {
            let bt = parse_ts_ms(b.get("createdAt").or_else(|| b.get("timestamp")));
            if bt > 0 {
                bt
            } else {
                header_ts
            }
        };

        if let Some(tc) = b.get("tokenCount").filter(|v| v.is_object()) {
            let in_t = json_i64(tc, "inputTokens");
            let out_t = json_i64(tc, "outputTokens");
            if in_t > 0 || out_t > 0 {
                extra.has_real_usage = true;
                extra.real_input_tokens += in_t;
                extra.real_output_tokens += out_t;
            }
        }

        let mut text = b
            .get("text")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if text.trim().is_empty() {
            if let Some(rt) = b.get("richText").and_then(|v| v.as_str()) {
                if !rt.is_empty() {
                    text = extract_cursor_richtext(rt);
                }
            }
        }

        if btype == 1 {
            // User bubble
            if is_user_interrupt_text(&text) {
                extra.user_interrupt_count += 1;
                extra.last_event_was_interrupt = true;
                seq += 1;
                events.push(EventCore {
                    event_id: format!("{}@kv:{}:intr", session_id, bkey),
                    session_id: session_id.to_string(),
                    agent_id: "cursor".into(),
                    dotted_order: make_dotted_order(turn.max(1), None, seq as u64),
                    seq,
                    ts_ms,
                    kind: EventKind::System,
                    tool_name: None,
                    is_error: false,
                    short_summary: "[Request interrupted by user]".into(),
                    pointer: PayloadPointer {
                        source_path: vscdb_path_str.to_string(),
                        byte_offset: 0,
                        byte_len: text.len() as u32,
                        external_ref: Some(format!("cursor_kv:{}", bkey)),
                    },
                    user_origin: None,
                });
                continue;
            }
            if is_automated_prompt(&text) {
                extra.is_automated = true;
                continue;
            }
            extra.est_input_bytes += text.len() as i64;
            let cleaned = clean_user_text(&text, 220);
            if !cleaned.is_empty() {
                turn += 1;
                seq += 1;
                extra.last_event_was_interrupt = false;
                if first_goal.is_empty() {
                    first_goal = cleaned.clone();
                }
                events.push(EventCore {
                    event_id: format!("{}@kv:{}", session_id, bkey),
                    session_id: session_id.to_string(),
                    agent_id: "cursor".into(),
                    dotted_order: make_dotted_order(turn, None, seq as u64),
                    seq,
                    ts_ms,
                    kind: EventKind::User,
                    tool_name: None,
                    is_error: false,
                    short_summary: cleaned,
                    pointer: PayloadPointer {
                        source_path: vscdb_path_str.to_string(),
                        byte_offset: 0,
                        byte_len: text.len() as u32,
                        external_ref: Some(format!("cursor_kv:{}", bkey)),
                    },
                    user_origin: Some("typed".into()),
                });
            }
        } else if btype == 2 {
            // Assistant bubble (may contain text and/or toolFormerData)
            let compact: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
            if !compact.is_empty() {
                extra.est_output_bytes += text.len() as i64;
                seq += 1;
                extra.last_event_was_interrupt = false;
                events.push(EventCore {
                    event_id: format!("{}@kv:{}:asst", session_id, bkey),
                    session_id: session_id.to_string(),
                    agent_id: "cursor".into(),
                    dotted_order: make_dotted_order(turn.max(1), None, seq as u64),
                    seq,
                    ts_ms,
                    kind: EventKind::Assistant,
                    tool_name: None,
                    is_error: false,
                    short_summary: truncate_chars(&compact, 220),
                    pointer: PayloadPointer {
                        source_path: vscdb_path_str.to_string(),
                        byte_offset: 0,
                        byte_len: text.len() as u32,
                        external_ref: Some(format!("cursor_kv:{}", bkey)),
                    },
                    user_origin: None,
                });
            }

            if let Some(tfd) = b.get("toolFormerData").filter(|v| v.is_object()) {
                if let Some(tname) = tfd
                    .get("name")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                {
                    let raw_args = tfd.get("rawArgs").and_then(|v| v.as_str()).unwrap_or("");
                    extra.est_output_bytes += raw_args.len() as i64;
                    seq += 1;
                    extra.last_event_was_interrupt = false;
                    events.push(EventCore {
                        event_id: format!("{}@kv:{}:tc", session_id, bkey),
                        session_id: session_id.to_string(),
                        agent_id: "cursor".into(),
                        dotted_order: make_dotted_order(turn.max(1), None, seq as u64),
                        seq,
                        ts_ms,
                        kind: EventKind::ToolCall,
                        tool_name: Some(tname.to_string()),
                        is_error: false,
                        short_summary: truncate_chars(&format!("{} {}", tname, raw_args), 200),
                        pointer: PayloadPointer {
                            source_path: vscdb_path_str.to_string(),
                            byte_offset: 0,
                            byte_len: raw_args.len() as u32,
                            external_ref: Some(format!("cursor_kv:{}", bkey)),
                        },
                        user_origin: None,
                    });

                    let status = tfd.get("status").and_then(|v| v.as_str()).unwrap_or("");
                    let result_str = tfd.get("result").and_then(|v| v.as_str()).unwrap_or("");
                    let is_err = matches!(status, "error" | "failed" | "rejected")
                        || looks_like_error(result_str);
                    if !result_str.is_empty() || is_err {
                        extra.est_input_bytes += result_str.len() as i64;
                        seq += 1;
                        let summary_src = if result_str.is_empty() {
                            format!("{} {}", tname, status)
                        } else {
                            result_str.split_whitespace().collect::<Vec<_>>().join(" ")
                        };
                        events.push(EventCore {
                            event_id: format!("{}@kv:{}:tr", session_id, bkey),
                            session_id: session_id.to_string(),
                            agent_id: "cursor".into(),
                            dotted_order: make_dotted_order(turn.max(1), None, seq as u64),
                            seq,
                            ts_ms,
                            kind: EventKind::ToolResult,
                            tool_name: Some(tname.to_string()),
                            is_error: is_err,
                            short_summary: truncate_chars(&summary_src, 220),
                            pointer: PayloadPointer {
                                source_path: vscdb_path_str.to_string(),
                                byte_offset: 0,
                                byte_len: result_str.len() as u32,
                                external_ref: Some(format!("cursor_kv:{}", bkey)),
                            },
                            user_origin: None,
                        });
                    }
                }
            }
        }
    }

    if events.is_empty() {
        return None;
    }

    Some(CursorParsedData {
        events,
        first_goal,
        is_subagent,
        extra,
    })
}
