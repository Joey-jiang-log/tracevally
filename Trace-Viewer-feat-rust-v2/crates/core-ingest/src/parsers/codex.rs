use std::collections::HashMap;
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

/// 2. Codex rollout JSONL parser (`~/.codex/sessions/YYYY/MM/DD/rollout-*.jsonl`).
///
/// Extracts real `token_count` (`total_token_usage` / `last_token_usage`) & `token_usage_record`.
pub fn parse_codex_file(
    path: &Path,
    start_offset: u64,
) -> std::io::Result<Option<ParsedSessionBatch>> {
    parse_codex_file_with_rules(path, start_offset, &AutoPromptRules::default())
}

pub fn parse_codex_file_with_rules(
    path: &Path,
    start_offset: u64,
    rules: &AutoPromptRules,
) -> std::io::Result<Option<ParsedSessionBatch>> {
    let sp = path.to_string_lossy().into_owned();
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("codex");
    let mut session_id = format!("codex:{}", stem);
    let mut directory: Option<String> = None;
    let mut is_subagent = false;
    let mut first_goal = String::new();
    let mut events = Vec::new();
    let mut seq = 0i64;
    let mut turn = 0u32;
    let mut extra = ExtraSignals::default();

    // Token tracking: prefer cumulative `total_token_usage`, else `token_usage_record`, else `last_token_usage`.
    let mut max_total_usage: Option<(i64, i64, i64)> = None;
    let mut tur_by_resp_id: HashMap<String, (i64, i64, i64)> = HashMap::new();
    let mut last_usage_sum: (i64, i64, i64) = (0, 0, 0);
    let mut has_last_usage = false;

    // Deduplicate consecutive identical user messages emitted by both `event_msg` and `response_item`
    let mut last_user_dedup: Option<(String, i64)> = None;

    let end_offset = stream_jsonl_lines(path, start_offset, |offset, len, line| {
        let Ok(obj) = serde_json::from_str::<Value>(line) else {
            return;
        };
        let ts_ms = parse_ts_ms(obj.get("timestamp"));
        let top_type = obj.get("type").and_then(|v| v.as_str()).unwrap_or("");
        let payload = obj.get("payload");

        let record_user_msg =
            |raw: &str,
             turn: &mut u32,
             seq: &mut i64,
             first_goal: &mut String,
             events: &mut Vec<EventCore>,
             extra: &mut ExtraSignals,
             last_user_dedup: &mut Option<(String, i64)>| {
                if is_user_interrupt_text(raw) {
                    extra.user_interrupt_count += 1;
                    extra.last_event_was_interrupt = true;
                    *seq += 1;
                    events.push(EventCore {
                        event_id: format!("{}:{}", session_id, *seq),
                        session_id: session_id.clone(),
                        agent_id: "codex".into(),
                        dotted_order: make_dotted_order((*turn).max(1), None, *seq as u64),
                        seq: *seq,
                        ts_ms,
                        kind: EventKind::System,
                        tool_name: None,
                        is_error: false,
                        short_summary: "<turn_aborted>".into(),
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
                            agent_id: "codex".into(),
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
                if is_automated_prompt(raw) {
                    extra.is_automated = true;
                    return;
                }
                extra.est_input_bytes += raw.len() as i64;
                let cleaned = clean_user_text(raw, 220);
                if cleaned.is_empty() {
                    return;
                }
                if let Some((prev_txt, prev_ts)) = last_user_dedup.as_ref() {
                    if *prev_txt == cleaned && (ts_ms - *prev_ts).abs() <= 2000 {
                        return;
                    }
                }
                *last_user_dedup = Some((cleaned.clone(), ts_ms));
                *turn += 1;
                *seq += 1;
                extra.last_event_was_interrupt = false;
                if first_goal.is_empty() {
                    *first_goal = cleaned.clone();
                }
                events.push(EventCore {
                    event_id: format!("{}:{}", session_id, *seq),
                    session_id: session_id.clone(),
                    agent_id: "codex".into(),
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
            };

        let parse_codex_usage_obj = |u: &Value| -> (i64, i64, i64) {
            let total_in = json_i64(u, "input_tokens");
            let cached_in =
                json_i64(u, "cached_input_tokens").max(json_i64(u, "cache_read_input_tokens"));
            let cache_write = json_i64(u, "cache_write_input_tokens")
                .max(json_i64(u, "cache_creation_input_tokens"));
            let out = json_i64(u, "output_tokens");
            let uncached_in = total_in.saturating_sub(cached_in);
            let cache_tok = cached_in + cache_write;
            (uncached_in, out, cache_tok)
        };

        match top_type {
            "session_meta" => {
                if let Some(p) = payload {
                    if let Some(id) = p
                        .get("id")
                        .or_else(|| p.get("session_id"))
                        .and_then(|v| v.as_str())
                    {
                        if !id.is_empty() {
                            session_id = format!("codex:{}", id);
                        }
                    }
                    if let Some(cwd) = p.get("cwd").and_then(|v| v.as_str()) {
                        directory = Some(cwd.to_string());
                    }
                    // Classify Codex automated / subagent runs via official `payload.source` field:
                    // - `"cli"`, `"vscode"`, `"desktop"`, `"app"`, `"tui"` -> interactive human
                    // - `"exec"` -> automated non-interactive run (`codex exec`)
                    // - `{"subagent": "review"}` -> cross_review subagent
                    // - `{"subagent": {"other": "guardian"}}` -> guardian subagent
                    // - `{"subagent": {"thread_spawn": ...}}` -> spawned subagent
                    match p.get("source") {
                        Some(Value::String(src)) => {
                            let sl = src.trim().to_ascii_lowercase();
                            if sl == "exec" {
                                extra.force_automated = true;
                                extra.auto_kind = "exec".into();
                            } else if !sl.is_empty()
                                && !matches!(
                                    sl.as_str(),
                                    "cli" | "vscode" | "desktop" | "app" | "tui"
                                )
                            {
                                extra.force_automated = true;
                                extra.auto_kind = "other".into();
                            }
                        }
                        Some(Value::Object(map)) => {
                            if let Some(sub) = map.get("subagent") {
                                is_subagent = true;
                                extra.auto_kind = match sub {
                                    Value::String(s)
                                        if s.to_ascii_lowercase().contains("review") =>
                                    {
                                        "cross_review".into()
                                    }
                                    Value::Object(sm) => {
                                        if let Some(other) =
                                            sm.get("other").and_then(|v| v.as_str())
                                        {
                                            let ol = other.to_ascii_lowercase();
                                            if ol.contains("guardian") {
                                                "guardian".into()
                                            } else if ol.contains("review") {
                                                "cross_review".into()
                                            } else {
                                                "subagent".into()
                                            }
                                        } else {
                                            "subagent".into()
                                        }
                                    }
                                    _ => "subagent".into(),
                                };
                            }
                        }
                        _ => {}
                    }
                }
            }
            "token_usage_record" => {
                if let Some(p) = payload {
                    if let Some(u) = p.get("usage").filter(|v| v.is_object()) {
                        let triple = parse_codex_usage_obj(u);
                        if triple.0 > 0 || triple.1 > 0 || triple.2 > 0 {
                            let key = p
                                .get("response_id")
                                .and_then(|v| v.as_str())
                                .filter(|s| !s.is_empty())
                                .map(|s| s.to_string())
                                .unwrap_or_else(|| format!("line:{}", offset));
                            let entry = tur_by_resp_id.entry(key).or_insert((0, 0, 0));
                            entry.0 = entry.0.max(triple.0);
                            entry.1 = entry.1.max(triple.1);
                            entry.2 = entry.2.max(triple.2);
                        }
                    }
                }
            }
            "event_msg" => {
                if let Some(p) = payload {
                    let pt = p.get("type").and_then(|v| v.as_str()).unwrap_or("");
                    if pt == "token_count" {
                        if let Some(info) = p.get("info").filter(|v| v.is_object()) {
                            if let Some(tot) =
                                info.get("total_token_usage").filter(|v| v.is_object())
                            {
                                let t = parse_codex_usage_obj(tot);
                                if t.0 > 0 || t.1 > 0 || t.2 > 0 {
                                    let cur = max_total_usage.unwrap_or((0, 0, 0));
                                    max_total_usage =
                                        Some((cur.0.max(t.0), cur.1.max(t.1), cur.2.max(t.2)));
                                }
                            } else if let Some(last_u) =
                                info.get("last_token_usage").filter(|v| v.is_object())
                            {
                                let t = parse_codex_usage_obj(last_u);
                                if t.0 > 0 || t.1 > 0 || t.2 > 0 {
                                    last_usage_sum.0 += t.0;
                                    last_usage_sum.1 += t.1;
                                    last_usage_sum.2 += t.2;
                                    has_last_usage = true;
                                }
                            }
                        } else if let Some(u) = p.get("usage").filter(|v| v.is_object()) {
                            let t = parse_codex_usage_obj(u);
                            if t.0 > 0 || t.1 > 0 || t.2 > 0 {
                                last_usage_sum.0 += t.0;
                                last_usage_sum.1 += t.1;
                                last_usage_sum.2 += t.2;
                                has_last_usage = true;
                            }
                        }
                    } else if pt == "turn_aborted" {
                        extra.user_interrupt_count += 1;
                        extra.last_event_was_interrupt = true;
                        seq += 1;
                        events.push(EventCore {
                            event_id: format!("{}:{}", session_id, seq),
                            session_id: session_id.clone(),
                            agent_id: "codex".into(),
                            dotted_order: make_dotted_order(turn.max(1), None, seq as u64),
                            seq,
                            ts_ms,
                            kind: EventKind::System,
                            tool_name: None,
                            is_error: false,
                            short_summary: "<turn_aborted>".into(),
                            pointer: PayloadPointer {
                                source_path: sp.clone(),
                                byte_offset: offset,
                                byte_len: len,
                                external_ref: None,
                            },
                            user_origin: None,
                        });
                    } else if pt == "user_message" {
                        let raw = p
                            .get("message")
                            .or_else(|| p.get("text"))
                            .and_then(|v| v.as_str())
                            .unwrap_or("");
                        record_user_msg(
                            raw,
                            &mut turn,
                            &mut seq,
                            &mut first_goal,
                            &mut events,
                            &mut extra,
                            &mut last_user_dedup,
                        );
                    } else if pt == "agent_message" {
                        let raw = p
                            .get("message")
                            .or_else(|| p.get("text"))
                            .and_then(|v| v.as_str())
                            .unwrap_or("");
                        extra.est_output_bytes += raw.len() as i64;
                        let compact: String = raw.split_whitespace().collect::<Vec<_>>().join(" ");
                        if !compact.is_empty() {
                            seq += 1;
                            extra.last_event_was_interrupt = false;
                            events.push(EventCore {
                                event_id: format!("{}:{}", session_id, seq),
                                session_id: session_id.clone(),
                                agent_id: "codex".into(),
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
            }
            "response_item" => {
                if let Some(p) = payload {
                    let pt = p.get("type").and_then(|v| v.as_str()).unwrap_or("");
                    match pt {
                        "message" => {
                            let role = p.get("role").and_then(|v| v.as_str()).unwrap_or("");
                            if role == "user" {
                                let txt = extract_text_from_content(
                                    p.get("content").unwrap_or(&Value::Null),
                                );
                                record_user_msg(
                                    &txt,
                                    &mut turn,
                                    &mut seq,
                                    &mut first_goal,
                                    &mut events,
                                    &mut extra,
                                    &mut last_user_dedup,
                                );
                            } else if role == "assistant" {
                                let txt = extract_text_from_content(
                                    p.get("content").unwrap_or(&Value::Null),
                                );
                                extra.est_output_bytes += txt.len() as i64;
                                let compact: String =
                                    txt.split_whitespace().collect::<Vec<_>>().join(" ");
                                if !compact.is_empty() {
                                    seq += 1;
                                    extra.last_event_was_interrupt = false;
                                    events.push(EventCore {
                                        event_id: format!("{}:{}", session_id, seq),
                                        session_id: session_id.clone(),
                                        agent_id: "codex".into(),
                                        dotted_order: make_dotted_order(
                                            turn.max(1),
                                            None,
                                            seq as u64,
                                        ),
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
                        "function_call" | "custom_tool_call" => {
                            seq += 1;
                            extra.last_event_was_interrupt = false;
                            let tname = p
                                .get("name")
                                .and_then(|v| v.as_str())
                                .unwrap_or("tool")
                                .to_string();
                            let args = p
                                .get("arguments")
                                .or_else(|| p.get("input"))
                                .and_then(|v| v.as_str())
                                .unwrap_or("");
                            extra.est_output_bytes += args.len() as i64;
                            events.push(EventCore {
                                event_id: format!("{}:{}", session_id, seq),
                                session_id: session_id.clone(),
                                agent_id: "codex".into(),
                                dotted_order: make_dotted_order(turn.max(1), None, seq as u64),
                                seq,
                                ts_ms,
                                kind: EventKind::ToolCall,
                                tool_name: Some(tname.clone()),
                                is_error: false,
                                short_summary: truncate_chars(&format!("{} {}", tname, args), 200),
                                pointer: PayloadPointer {
                                    source_path: sp.clone(),
                                    byte_offset: offset,
                                    byte_len: len,
                                    external_ref: None,
                                },
                                user_origin: None,
                            });
                        }
                        "function_call_output" | "custom_tool_call_output" => {
                            seq += 1;
                            let out = p.get("output").and_then(|v| v.as_str()).unwrap_or("");
                            extra.est_input_bytes += out.len() as i64;
                            let err = looks_like_error(out);
                            let compact: String =
                                out.split_whitespace().collect::<Vec<_>>().join(" ");
                            events.push(EventCore {
                                event_id: format!("{}:{}", session_id, seq),
                                session_id: session_id.clone(),
                                agent_id: "codex".into(),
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
                }
            }
            _ => {}
        }
    })?;

    if let Some((in_t, out_t, cache_t)) = max_total_usage {
        extra.has_real_usage = true;
        extra.real_input_tokens = in_t;
        extra.real_output_tokens = out_t;
        extra.real_cache_tokens = cache_t;
    } else if !tur_by_resp_id.is_empty() {
        extra.has_real_usage = true;
        for (in_t, out_t, cache_t) in tur_by_resp_id.values() {
            extra.real_input_tokens += *in_t;
            extra.real_output_tokens += *out_t;
            extra.real_cache_tokens += *cache_t;
        }
    } else if has_last_usage {
        extra.has_real_usage = true;
        extra.real_input_tokens = last_usage_sum.0;
        extra.real_output_tokens = last_usage_sum.1;
        extra.real_cache_tokens = last_usage_sum.2;
    }

    if events.is_empty() && start_offset == 0 {
        return Ok(None);
    }
    let meta = std::fs::metadata(path)?;
    let fallback_ts = meta.mtime() * 1000;
    let cursor = file_meta_cursor(path, "codex", end_offset)?;
    Ok(Some(finalize_session_batch(
        session_id,
        "codex",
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
