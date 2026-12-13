use std::collections::{HashMap, HashSet};
use std::path::Path;

use chrono::{Datelike, Local};
use core_model::{
    now_ms, redact_text, EventKind, PayloadPointer, ScoreSource, SessionRecord, TriageBucket,
};
use rusqlite::params;

use crate::analytics::local_midnight_ms;
use crate::db::{Store, StoreError};
use crate::payload::read_raw_payload;
use crate::recall::wilson_interval_pct;

use super::skill::{compute_feature_comparisons, deterministic_hex_hash};
use super::text::{
    clamp_chars, classify_execution_mode, clean_display_text, clean_natural_quote,
    clean_session_duration_secs, derive_task_folder, effective_active_secs,
    effective_verdict_label, effective_verdict_source, factual_verdict_reason,
    is_interactive_session, is_noisy_quote, is_quote_echoing_goal, is_readonly_tool, is_write_tool,
    looks_like_correction_text, percentile_f64_1dp, percentile_i64, percentile_u64,
    short_session_tag, written_paths,
};
use super::{
    AiTaskCardRecord, AiVerdict, EvidenceEventSample, EvidencePacket, EvidencePacketSession,
    EvidenceTaskReview, FarmBoard, FarmSession, FarmTask, FeatureStatRow, JudgeDigest, JudgeLine,
    RepresentativeCase, SubtaskItem, TaskGroupDetail, TaskGroupSummary, TaskSettings, WrittenFile,
    DEFAULT_WINDOW_DAYS, EVIDENCE_JUDGE_VERSION, TASK_ENERGIES, TASK_POSTURES, TASK_STAGES,
};

impl Store {
    /// Extract concrete deliverable, touched file names, first-tool read-only flag,
    /// and a verbatim redacted turning-point quote for a session in <1ms.
    pub fn session_deliverable_and_artifacts(
        &self,
        session_id: &str,
    ) -> Result<(String, Vec<String>), StoreError> {
        let last_assistant = self.session_last_assistant_line(session_id)?;

        let mut stmt = self.conn_ref().prepare(
            "SELECT tool_name, short_summary FROM events_core
             WHERE session_id = ?1 AND kind = 'tool_call'
             ORDER BY seq DESC LIMIT 40",
        )?;
        let rows = stmt.query_map(params![session_id], |r| {
            Ok((r.get::<_, Option<String>>(0)?, r.get::<_, String>(1)?))
        })?;

        let mut artifacts = Vec::new();
        let mut seen = HashSet::new();
        for row in rows.flatten() {
            let (tname_opt, summary) = row;
            let tname = tname_opt.unwrap_or_default();
            if !is_write_tool(&tname) {
                continue;
            }
            for tok in summary.split_whitespace() {
                if tok.contains('/') || tok.contains('.') {
                    let clean =
                        tok.trim_matches(|c: char| matches!(c, '"' | '\'' | ',' | ':' | '(' | ')'));
                    if let Some(fname) = Path::new(clean).file_name().and_then(|x| x.to_str()) {
                        if fname.contains('.')
                            && fname.len() <= 48
                            && seen.insert(fname.to_string())
                            && artifacts.len() < 4
                        {
                            artifacts.push(fname.to_string());
                        }
                    }
                }
            }
        }

        let deliverable = last_assistant.unwrap_or_else(|| "暂无明确最终产出摘要".into());
        Ok((deliverable, artifacts))
    }

    /// The Agent's last meaningful line in a session, cleaned; `None` when it never said one.
    /// Files the Agent wrote in a session, newest first (at most `cap`), read from the raw records: the
    /// summaries cut long paths, and Antigravity's carry none (`session_deliverable_and_artifacts` keeps
    /// the cheap summary read for bulk use).
    /// ponytail: only the last 40 write calls among the last 400 tool calls, and 64 KB of each record.
    pub fn session_written_files(
        &self,
        session_id: &str,
        cap: usize,
    ) -> Result<Vec<WrittenFile>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT e.event_id, COALESCE(e.tool_name, ''), e.short_summary,
                    CASE WHEN length(e.source_path) > 0 THEN e.source_path ELSE s.source_path END,
                    e.byte_offset, e.byte_len, e.external_ref
             FROM events_core e
             JOIN sessions s ON s.session_id = e.session_id
             WHERE e.session_id = ?1 AND e.kind = 'tool_call'
             ORDER BY e.seq DESC
             LIMIT 400",
        )?;
        let rows: Vec<(String, PayloadPointer)> = stmt
            .query_map([session_id], |r| {
                let tool: String = r.get(1)?;
                let summary: String = r.get(2)?;
                let writes =
                    is_write_tool(&tool) || (tool == "exec" && summary.contains("apply_patch"));
                Ok(
                    writes.then(|| -> rusqlite::Result<(String, PayloadPointer)> {
                        Ok((
                            r.get::<_, String>(0)?,
                            PayloadPointer {
                                source_path: r.get(3)?,
                                byte_offset: r.get::<_, i64>(4)?.max(0) as u64,
                                byte_len: r.get::<_, i64>(5)?.clamp(0, 64 * 1024) as u32,
                                external_ref: r.get(6)?,
                            },
                        ))
                    }),
                )
            })?
            .flatten()
            .flatten()
            .flatten()
            .take(40)
            .collect();
        let mut out: Vec<WrittenFile> = Vec::new();
        for (event_id, ptr) in rows {
            let Ok(raw) = read_raw_payload(&ptr) else {
                continue; // the log was rotated away: that call's file stays unknown
            };
            for path in written_paths(&raw) {
                if out.len() < cap && !out.iter().any(|f| f.path == path) {
                    out.push(WrittenFile {
                        path,
                        event_id: event_id.clone(),
                    });
                }
            }
        }
        Ok(out)
    }

    pub(crate) fn session_last_assistant_line(
        &self,
        session_id: &str,
    ) -> Result<Option<String>, StoreError> {
        let mut a_stmt = self.conn_ref().prepare(
            "SELECT short_summary FROM events_core
             WHERE session_id = ?1 AND kind = 'assistant' AND length(trim(short_summary)) >= 8
             ORDER BY seq DESC LIMIT 8",
        )?;
        let assistant_rows: Vec<String> = a_stmt
            .query_map([session_id], |r| r.get::<_, String>(0))?
            .flatten()
            .collect();
        Ok(assistant_rows
            .iter()
            .find_map(|raw| {
                let cleaned = clean_display_text(raw, 140);
                if !cleaned.is_empty() && !is_noisy_quote(&cleaned) {
                    Some(cleaned)
                } else {
                    None
                }
            })
            .or_else(|| {
                assistant_rows
                    .first()
                    .map(|raw| clean_display_text(raw, 140))
                    .filter(|s| !s.is_empty())
            }))
    }

    /// What the fast AI judge reads per session: your key lines (the strip's pins, each with its event),
    /// the Agent's last line and the counts, redacted, since they go to the model. Unknown ids are skipped.
    pub fn judge_digests(&self, session_ids: &[String]) -> Result<Vec<JudgeDigest>, StoreError> {
        let mut out = Vec::new();
        for id in session_ids {
            let Some(sess) = self.get_session(id)? else {
                continue;
            };
            let key = format!("S{}", out.len() + 1);
            let strip = self.build_session_strip(&sess, "", "")?;
            let lines = strip
                .pins
                .iter()
                .filter(|p| !p.quote.trim().is_empty())
                .enumerate()
                .map(|(i, p)| JudgeLine {
                    key: format!("{key}.{}", i + 1),
                    kind: p.label.clone(),
                    text: clamp_chars(&redact_text(&p.quote).redacted, 200),
                    event_id: p.event_id.clone().unwrap_or_default(),
                })
                .collect();
            out.push(JudgeDigest {
                agent: sess.agent_id.clone(),
                folder: derive_task_folder(&sess).1,
                said: sess.turn_count + sess.queued_count,
                corrections: sess.user_correction_count,
                interrupts: sess.user_interrupt_count,
                minutes: effective_active_secs(&sess) / 60,
                agent_last: redact_text(
                    &self
                        .session_last_assistant_line(&sess.session_id)?
                        .unwrap_or_default(),
                )
                .redacted,
                lines,
                key,
                session_id: sess.session_id,
            });
        }
        Ok(out)
    }

    /// Writes the AI judge's calls (`set_llm_verdict`): your own calls stay; the reason, score and quote
    /// ride in the score note, which the farm reads back (`latest_ai_verdict_notes`).
    pub fn save_ai_verdicts(
        &mut self,
        verdicts: &[AiVerdict],
        model: &str,
    ) -> Result<usize, StoreError> {
        for v in verdicts {
            let note = serde_json::json!({
                "score": v.score,
                "reason": v.reason,
                "quote": v.quote,
                "event_id": v.event_id,
                "model": model,
            })
            .to_string();
            // ponytail: the fast judge reports no confidence of its own; 0.75 only marks the call as AI's.
            self.set_llm_verdict(&v.session_id, &v.label, 0.75, Some(&note))?;
        }
        Ok(verdicts.len())
    }

    /// The newest AI judge note per session, parsed.
    // ponytail: reads every AI verdict note (one per judged session per run); filter by window if it grows.
    fn latest_ai_verdict_notes(&self) -> Result<HashMap<String, serde_json::Value>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT target_id, note FROM scores
             WHERE target_type = 'session' AND source = ?1 AND name = 'verdict' AND note IS NOT NULL
             ORDER BY created_at_ms",
        )?;
        let rows = stmt.query_map([ScoreSource::LocalLlm.as_str()], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?;
        let mut out = HashMap::new();
        for (id, note) in rows.flatten() {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&note) {
                out.insert(id, v);
            }
        }
        Ok(out)
    }

    /// The home farm (`GET /api/farm`): every interactive session since the earlier of
    /// 30 days ago and the 1st of this month, with the same per-session facts as `task_report`.
    pub fn farm_board(&self) -> Result<FarmBoard, StoreError> {
        let now = now_ms();
        let today = Local::now().date_naive();
        let month_start = local_midnight_ms(today.with_day(1).unwrap_or(today));
        let since_ms = month_start.min(now - DEFAULT_WINDOW_DAYS * 24 * 3600 * 1000);

        let cards = self.list_ai_task_card_records()?;
        let mut card_of: HashMap<&str, &str> = HashMap::new();
        for c in &cards {
            for sid in &c.session_ids {
                card_of.entry(sid.as_str()).or_insert(c.card_id.as_str());
            }
        }

        let ai_notes = self.latest_ai_verdict_notes()?;
        let mut sessions = Vec::new();
        for s in self.list_all_sessions(Some(since_ms), false)? {
            if !is_interactive_session(&s) {
                continue;
            }
            let (folder_id, folder_name, _) = derive_task_folder(&s);
            let ai = (effective_verdict_source(&s) == "llm")
                .then(|| ai_notes.get(&s.session_id))
                .flatten();
            let note = |k: &str| {
                ai.and_then(|n| n.get(k))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string()
            };
            let ai_reason = note("reason");
            sessions.push(FarmSession {
                ai_score: ai.and_then(|n| n.get("score")).and_then(|v| v.as_i64()),
                ai_quote: note("quote"),
                ai_event: note("event_id"),
                deliverable: self
                    .session_last_assistant_line(&s.session_id)?
                    .unwrap_or_default(),
                task_id: card_of.get(s.session_id.as_str()).map(|c| c.to_string()),
                verdict: if s.verdict_label == "ongoing" {
                    "ongoing".to_string()
                } else {
                    effective_verdict_label(&s).to_string()
                },
                verdict_source: effective_verdict_source(&s).to_string(),
                verdict_reason: if ai_reason.is_empty() {
                    factual_verdict_reason(&s)
                } else {
                    ai_reason
                },
                active_secs: effective_active_secs(&s),
                goal: clean_display_text(&s.clean_goal, 140),
                tokens: s.real_input_tokens.max(0) + s.real_output_tokens.max(0),
                turns: s.turn_count,
                queued: s.queued_count,
                interrupts: s.user_interrupt_count,
                corrections: s.user_correction_count,
                ended_at_ms: s.ended_at_ms,
                folder_id,
                folder_name,
                session_id: s.session_id,
                agent_id: s.agent_id,
            });
        }

        let tasks = cards
            .iter()
            .map(|c| FarmTask {
                task_id: c.card_id.clone(),
                title: c.title.clone(),
                summary: if c.summary.trim().is_empty() {
                    c.latest_deliverable.clone()
                } else {
                    c.summary.clone()
                },
                provider: c.provider.clone(),
            })
            .collect();

        let mut stmt = self.conn_ref().prepare(
            "SELECT created_at_ms FROM scores
             WHERE target_type = 'session' AND source = ?1 AND name = 'verdict' AND created_at_ms >= ?2
             ORDER BY created_at_ms",
        )?;
        let harvested_at_ms = stmt
            .query_map(params![ScoreSource::LocalHuman.as_str(), since_ms], |r| {
                r.get::<_, i64>(0)
            })?
            .collect::<Result<Vec<_>, _>>()?;

        Ok(FarmBoard {
            now_ms: now,
            since_ms,
            sessions,
            tasks,
            harvested_at_ms,
        })
    }

    fn first_tool_readonly_map(
        &self,
        session_ids: &[String],
    ) -> Result<HashMap<String, bool>, StoreError> {
        let mut map = HashMap::new();
        if session_ids.is_empty() {
            return Ok(map);
        }
        for chunk in session_ids.chunks(200) {
            let placeholders = vec!["?"; chunk.len()].join(",");
            let sql = format!(
                "SELECT e.session_id, e.tool_name
                 FROM events_core e
                 INNER JOIN (
                   SELECT session_id, MIN(seq) AS first_seq
                   FROM events_core
                   WHERE session_id IN ({}) AND kind = 'tool_call' AND tool_name IS NOT NULL
                   GROUP BY session_id
                 ) f ON e.session_id = f.session_id AND e.seq = f.first_seq",
                placeholders
            );
            let mut stmt = self.conn_ref().prepare(&sql)?;
            let params_vec: Vec<&dyn rusqlite::ToSql> =
                chunk.iter().map(|s| s as &dyn rusqlite::ToSql).collect();
            let rows = stmt.query_map(params_vec.as_slice(), |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))
            })?;
            for row in rows.flatten() {
                let ro = row.1.as_deref().map(is_readonly_tool).unwrap_or(false);
                map.insert(row.0, ro);
            }
        }
        Ok(map)
    }

    /// Extract verified turning-point / error / recovery event excerpts for a single session.
    pub fn extract_session_turning_events(
        &self,
        session_id: &str,
    ) -> Result<Vec<EvidenceEventSample>, StoreError> {
        let events = self.get_session_events(session_id, None, 200, 0)?;
        if events.is_empty() {
            return Ok(Vec::new());
        }

        let mut picked: Vec<EvidenceEventSample> = Vec::new();
        let mut seen_ids: HashSet<String> = HashSet::new();
        let mut push_ev = |ev: &core_model::EventCore, role_hint: &str| {
            if seen_ids.insert(ev.event_id.clone()) {
                let text = redact_text(&ev.short_summary).redacted;
                if !text.trim().is_empty() {
                    picked.push(EvidenceEventSample {
                        event_id: ev.event_id.clone(),
                        event_seq: ev.seq,
                        kind: ev.kind.as_str().to_string(),
                        tool_name: ev.tool_name.clone(),
                        is_error: ev.is_error,
                        role_hint: role_hint.to_string(),
                        text: clamp_chars(&text, 220),
                    });
                }
            }
        };

        // 1. Initial user goal (first non-noisy non-correction user message, else very first user message)
        let first_user_idx_and_text = events
            .iter()
            .enumerate()
            .find(|(_, e)| {
                if e.kind != EventKind::User {
                    return false;
                }
                let cleaned = clean_display_text(&e.short_summary, 180);
                !is_noisy_quote(&e.short_summary)
                    && !is_noisy_quote(&cleaned)
                    && !looks_like_correction_text(&cleaned)
            })
            .or_else(|| {
                events
                    .iter()
                    .enumerate()
                    .find(|(_, e)| e.kind == EventKind::User)
            });
        let mut goal_clean = String::new();
        let mut goal_idx = 0usize;
        if let Some((idx, first_u)) = first_user_idx_and_text {
            goal_idx = idx;
            goal_clean = clean_display_text(&first_u.short_summary, 180);
            push_ev(first_u, "goal");
        }

        // 2. First clean natural-language user correction turning point AFTER goal (never echoing goal!)
        let corr_hit = events
            .iter()
            .enumerate()
            .skip(goal_idx + 1)
            .find(|(_, e)| {
                if e.kind != EventKind::User {
                    return false;
                }
                if is_noisy_quote(&e.short_summary) {
                    return false;
                }
                let cleaned = clean_display_text(&e.short_summary, 180);
                !is_noisy_quote(&cleaned)
                    && !is_quote_echoing_goal(&cleaned, &goal_clean)
                    && looks_like_correction_text(&cleaned)
            })
            .or_else(|| {
                events.iter().enumerate().skip(goal_idx + 1).find(|(_, e)| {
                    if e.kind != EventKind::User || is_noisy_quote(&e.short_summary) {
                        return false;
                    }
                    let cleaned = clean_display_text(&e.short_summary, 180);
                    !is_noisy_quote(&cleaned)
                        && !is_quote_echoing_goal(&cleaned, &goal_clean)
                        && cleaned.chars().count() >= 8
                })
            });
        if let Some((idx, corr_ev)) = corr_hit {
            if let Some(prev_act) = events[..idx].iter().rev().find(|e| {
                matches!(
                    e.kind,
                    EventKind::Assistant | EventKind::ToolCall | EventKind::Error
                )
            }) {
                push_ev(prev_act, "before_turn");
            }
            push_ev(corr_ev, "turning_point");
        }

        // 3. First error event (if any)
        if let Some(err_ev) = events
            .iter()
            .find(|e| e.is_error || e.kind == EventKind::Error)
        {
            push_ev(err_ev, "error");
        }

        // 4. Last clean substantive assistant or user confirmation turn (recovery/closing)
        if let Some(last_ev) = events.iter().rev().find(|e| {
            matches!(e.kind, EventKind::Assistant | EventKind::User)
                && !is_noisy_quote(&e.short_summary)
        }) {
            push_ev(last_ev, "recovery");
        }

        picked.sort_by_key(|e| e.event_seq);
        picked.truncate(5);
        Ok(picked)
    }

    #[allow(clippy::too_many_arguments)]
    fn summarize_task_window(
        &self,
        task_id: &str,
        raw_task_name: &str,
        folder_path: Option<String>,
        window_days: i64,
        interactive: &[SessionRecord],
        excluded_count: usize,
        prev_interactive: &[SessionRecord],
        tax_rows: &[crate::home::RoleTaxonomyItem],
    ) -> Result<TaskGroupSummary, StoreError> {
        let mut role_counts: HashMap<String, usize> = HashMap::new();
        let mut agent_counts: HashMap<String, usize> = HashMap::new();
        let mut hv_count = 0usize;
        let mut smooth_count = 0usize;
        let mut recovered_count = 0usize;
        let mut failed_count = 0usize;
        let mut unknown_count = 0usize;

        let mut turns_vec = Vec::with_capacity(interactive.len());
        let mut active_vec = Vec::with_capacity(interactive.len());
        let mut out_tok_vec = Vec::with_capacity(interactive.len());

        let mut total_turns = 0i64;
        let mut total_queued = 0i64;
        let mut active_secs_total = 0i64;
        let mut output_tokens_total = 0u64;
        let mut input_tokens_total = 0u64;
        let mut cache_tokens_total = 0u64;
        let mut usage_src_cnt = 0usize;
        let mut est_src_cnt = 0usize;

        let mut total_errors = 0i64;
        let mut total_agent_errors = 0i64;
        let mut total_tool_errors = 0i64;
        let mut total_corrections = 0i64;
        let mut total_interrupts = 0i64;

        for s in interactive {
            let cid = Self::effective_role_id_for_session(s, tax_rows);
            *role_counts.entry(cid).or_insert(0) += 1;
            *agent_counts.entry(s.agent_id.clone()).or_insert(0) += 1;
            if s.triage_bucket == TriageBucket::HighValue {
                hv_count += 1;
            }
            match effective_verdict_label(s) {
                "smooth" => smooth_count += 1,
                "recovered" => recovered_count += 1,
                "failed" => failed_count += 1,
                _ => unknown_count += 1,
            }

            let t = s.turn_count.max(1);
            turns_vec.push(t + s.queued_count);
            total_turns += s.turn_count;
            total_queued += s.queued_count;

            let act = effective_active_secs(s);
            if act > 0 {
                active_vec.push(act);
                active_secs_total += act;
            }

            let out_t = s.real_output_tokens.max(0) as u64;
            let in_t = s.real_input_tokens.max(0) as u64;
            let cache_t = s.real_cache_tokens.max(0) as u64;
            if out_t > 0 || in_t > 0 {
                out_tok_vec.push(out_t);
            }
            output_tokens_total += out_t;
            input_tokens_total += in_t;
            cache_tokens_total += cache_t;
            match s.token_source.as_str() {
                "usage" => usage_src_cnt += 1,
                "estimated" => est_src_cnt += 1,
                _ => {}
            }

            total_errors += s.error_count;
            total_agent_errors += s.agent_error_count;
            total_tool_errors += s.tool_error_count;
            total_corrections += s.user_correction_count;
            total_interrupts += s.user_interrupt_count;
        }

        let judged_count = smooth_count + recovered_count + failed_count;
        let success_count = smooth_count + recovered_count;
        let (success_rate_pct, success_ci_low_pct, success_ci_high_pct) = if judged_count > 0 {
            let pct = ((success_count as f64 / judged_count as f64) * 100.0).round() as u8;
            let (lo, hi) = wilson_interval_pct(success_count, judged_count);
            (Some(pct), Some(lo), Some(hi))
        } else {
            (None, None, None)
        };

        let prev_window_delta_pct = if window_days > 0 && judged_count >= 3 {
            let prev_ok = prev_interactive
                .iter()
                .filter(|s| matches!(effective_verdict_label(s), "smooth" | "recovered"))
                .count();
            let prev_fail = prev_interactive
                .iter()
                .filter(|s| effective_verdict_label(s) == "failed")
                .count();
            let prev_judged = prev_ok + prev_fail;
            if prev_judged >= 3 {
                let prev_pct = ((prev_ok as f64 / prev_judged as f64) * 100.0).round() as i16;
                success_rate_pct.map(|curr| curr as i16 - prev_pct)
            } else {
                None
            }
        } else {
            None
        };

        let token_source = if usage_src_cnt > 0 && est_src_cnt == 0 {
            "usage"
        } else if usage_src_cnt > 0 && est_src_cnt > 0 {
            "mixed"
        } else if est_src_cnt > 0 {
            "estimated"
        } else {
            "none"
        }
        .to_string();

        let role_id = role_counts
            .into_iter()
            .filter(|(k, _)| k != "general")
            .max_by_key(|(_, n)| *n)
            .map(|(k, _)| k)
            .unwrap_or_else(|| "general".into());
        let (role_title, _, _) = self.resolve_role_meta(&role_id);

        let mut agent_mix: Vec<(String, usize)> = agent_counts.into_iter().collect();
        agent_mix.sort_by_key(|a| std::cmp::Reverse(a.1));
        agent_mix.truncate(4);

        let is_folderless = task_id.starts_with("role:");
        let final_task_name = if let Some(rid) = task_id.strip_prefix("role:") {
            let (rt, _, _) = self.resolve_role_meta(rid);
            format!("{} · 无项目目录", rt)
        } else {
            raw_task_name.to_string()
        };

        let task_summary = interactive
            .iter()
            .find_map(|s| {
                if s.triage_bucket != TriageBucket::HighValue {
                    return None;
                }
                let cleaned = clean_display_text(&s.clean_goal, 100);
                if cleaned.chars().count() >= 6 && !is_noisy_quote(&cleaned) {
                    Some(cleaned)
                } else {
                    None
                }
            })
            .or_else(|| {
                interactive.iter().find_map(|s| {
                    let cleaned = clean_display_text(&s.clean_goal, 100);
                    if cleaned.chars().count() >= 6 {
                        Some(cleaned)
                    } else {
                        None
                    }
                })
            })
            .unwrap_or_else(|| format!("围绕「{}」的多轮协作记录", final_task_name));

        let mut latest_deliverable = String::new();
        let mut key_artifacts = Vec::new();
        let mut seen_art = HashSet::new();
        for s in interactive.iter().take(6) {
            let (deliv, arts) = self.session_deliverable_and_artifacts(&s.session_id)?;
            if latest_deliverable.is_empty()
                && !deliv.starts_with("暂无明确")
                && !is_noisy_quote(&deliv)
            {
                latest_deliverable = deliv;
            }
            for a in arts {
                if seen_art.insert(a.clone()) && key_artifacts.len() < 5 {
                    key_artifacts.push(a);
                }
            }
        }
        if latest_deliverable.is_empty() {
            latest_deliverable = "点开下方会话查看具体产出与修改记录".into();
        }

        let latest_ts_ms = interactive.iter().map(|s| s.ended_at_ms).max().unwrap_or(0);

        Ok(TaskGroupSummary {
            task_id: task_id.to_string(),
            task_name: final_task_name,
            folder_path,
            is_folderless,
            role_id,
            role_title,
            window_days,
            task_summary,
            latest_deliverable,
            key_artifacts,
            interactive_count: interactive.len(),
            excluded_non_interactive_count: excluded_count,
            subtask_count: interactive.len(),
            high_value_subtasks: hv_count,
            smooth_count,
            recovered_count,
            failed_count,
            unknown_count,
            judged_count,
            success_rate_pct,
            success_ci_low_pct,
            success_ci_high_pct,
            prev_window_delta_pct,
            turns_median: percentile_f64_1dp(&turns_vec, 0.50),
            turns_p90: percentile_f64_1dp(&turns_vec, 0.90),
            total_turns,
            total_queued,
            active_secs_median: percentile_i64(&active_vec, 0.50),
            active_secs_p90: percentile_i64(&active_vec, 0.90),
            active_secs_total,
            output_tokens_median: percentile_u64(&out_tok_vec, 0.50),
            output_tokens_p90: percentile_u64(&out_tok_vec, 0.90),
            output_tokens_total,
            input_tokens_total,
            cache_tokens_total,
            token_source,
            total_errors,
            total_agent_errors,
            total_tool_errors,
            total_corrections,
            total_interrupts,
            agent_mix,
            latest_ts_ms,
            is_ai_card: false,
            card_status: String::new(),
            source_folders: Vec::new(),
            card_provider: String::new(),
        })
    }

    /// Persist Agent-organized semantic task cards atomically (replaces prior set).
    /// Every organize path saves through here, and a new card keeps the id of the old card whose
    /// sessions it mostly took over (`carry_forward_card_ids`), so what you set on a task
    /// (`task_settings`) and its cached review stay attached when the model renames its slugs.
    pub fn save_ai_task_cards(&self, cards: &mut [AiTaskCardRecord]) -> Result<(), StoreError> {
        let ids = carry_forward_card_ids(&self.list_ai_task_card_records()?, cards);
        for (c, id) in cards.iter_mut().zip(ids) {
            c.card_id = id;
        }
        let tx = self.conn_ref().unchecked_transaction()?;
        tx.execute("DELETE FROM ai_task_cards", [])?;
        for (idx, c) in cards.iter().enumerate() {
            let folders_json = serde_json::to_string(&c.source_folders)?;
            let sids_json = serde_json::to_string(&c.session_ids)?;
            tx.execute(
                "INSERT INTO ai_task_cards(
                    card_id, title, summary, role_id, status, source_folders_json,
                    session_ids_json, latest_deliverable, provider, window_days,
                    sort_order, updated_at_ms
                 ) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)",
                params![
                    c.card_id,
                    c.title,
                    c.summary,
                    c.role_id,
                    c.status,
                    folders_json,
                    sids_json,
                    c.latest_deliverable,
                    c.provider,
                    c.window_days,
                    idx as i64,
                    c.updated_at_ms,
                ],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// List raw persisted Agent-organized semantic task card records.
    pub fn list_ai_task_card_records(&self) -> Result<Vec<AiTaskCardRecord>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT card_id, title, summary, role_id, status, source_folders_json,
                    session_ids_json, latest_deliverable, provider, window_days,
                    sort_order, updated_at_ms
             FROM ai_task_cards
             ORDER BY sort_order ASC, updated_at_ms DESC",
        )?;
        let rows = stmt.query_map([], |r| {
            let folders_str: String = r.get(5)?;
            let sids_str: String = r.get(6)?;
            Ok(AiTaskCardRecord {
                card_id: r.get(0)?,
                title: r.get(1)?,
                summary: r.get(2)?,
                role_id: r.get(3)?,
                status: r.get(4)?,
                source_folders: serde_json::from_str(&folders_str).unwrap_or_default(),
                session_ids: serde_json::from_str(&sids_str).unwrap_or_default(),
                latest_deliverable: r.get(7)?,
                provider: r.get(8)?,
                window_days: r.get(9)?,
                sort_order: r.get(10)?,
                updated_at_ms: r.get(11)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn get_ai_task_card(&self, card_id: &str) -> Result<Option<AiTaskCardRecord>, StoreError> {
        let all = self.list_ai_task_card_records()?;
        Ok(all.into_iter().find(|c| c.card_id == card_id))
    }

    /// Your answers on every task card that has any.
    pub fn list_task_settings(&self) -> Result<Vec<TaskSettings>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT task_id, stage, posture, energy, ack_sig, updated_at_ms FROM task_settings",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(TaskSettings {
                task_id: r.get(0)?,
                stage: r.get(1)?,
                posture: r.get(2)?,
                energy: r.get(3)?,
                ack_sig: r.get(4)?,
                updated_at_ms: r.get(5)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// Set some of your answers on a task card; `None` keeps the stored one, `Some("")` clears it.
    pub fn set_task_settings(
        &self,
        task_id: &str,
        stage: Option<&str>,
        posture: Option<&str>,
        energy: Option<&str>,
        ack_sig: Option<&str>,
    ) -> Result<TaskSettings, StoreError> {
        for (v, allowed, what) in [
            (stage, &TASK_STAGES[..], "stage"),
            (posture, &TASK_POSTURES[..], "posture"),
            (energy, &TASK_ENERGIES[..], "energy"),
        ] {
            if let Some(v) = v.filter(|v| !v.is_empty() && !allowed.contains(v)) {
                return Err(StoreError::Invalid(format!("{} 不认识：{}", what, v)));
            }
        }
        if task_id.trim().is_empty() {
            return Err(StoreError::Invalid("缺少 task_id".into()));
        }
        self.conn_ref().execute(
            "INSERT INTO task_settings(task_id, stage, posture, energy, ack_sig, updated_at_ms)
             VALUES(?1, COALESCE(?2, ''), COALESCE(?3, ''), COALESCE(?4, ''), COALESCE(?5, ''), ?6)
             ON CONFLICT(task_id) DO UPDATE SET
                stage = COALESCE(?2, stage), posture = COALESCE(?3, posture),
                energy = COALESCE(?4, energy), ack_sig = COALESCE(?5, ack_sig),
                updated_at_ms = ?6",
            params![task_id, stage, posture, energy, ack_sig, now_ms()],
        )?;
        Ok(self
            .list_task_settings()?
            .into_iter()
            .find(|t| t.task_id == task_id)
            .unwrap_or_default())
    }

    /// Returns `(count, latest_updated_at_ms, latest_provider)` for persisted AI task cards.
    pub fn ai_task_cards_meta(&self) -> Result<(usize, i64, String), StoreError> {
        let cards = self.list_ai_task_card_records()?;
        let count = cards.len();
        let latest_ts = cards.iter().map(|c| c.updated_at_ms).max().unwrap_or(0);
        let provider = cards
            .first()
            .map(|c| c.provider.clone())
            .unwrap_or_default();
        Ok((count, latest_ts, provider))
    }

    /// Single-truth list of Agent-organized semantic task cards hydrated with live session metrics.
    pub fn list_ai_task_groups_windowed(
        &self,
        role_filter: Option<&str>,
        window_days: i64,
        limit: usize,
    ) -> Result<Vec<TaskGroupSummary>, StoreError> {
        let cards = self.list_ai_task_card_records()?;
        if cards.is_empty() {
            return Ok(Vec::new());
        }
        let tax_rows = self.list_role_taxonomy()?;
        let all_sessions = self.list_all_sessions(None, false)?;
        let session_map: HashMap<String, SessionRecord> = all_sessions
            .into_iter()
            .map(|s| (s.session_id.clone(), s))
            .collect();

        let mut summaries = Vec::new();
        for card in cards {
            if let Some(rf) = role_filter {
                if !rf.is_empty() && card.role_id != rf {
                    continue;
                }
            }
            let mut interactive: Vec<SessionRecord> = card
                .session_ids
                .iter()
                .filter_map(|sid| session_map.get(sid))
                .filter(|s| is_interactive_session(s))
                .cloned()
                .collect();
            if interactive.is_empty() {
                continue;
            }
            interactive.sort_by_key(|a| std::cmp::Reverse(a.ended_at_ms));
            let first_folder_path = interactive.iter().find_map(|s| derive_task_folder(s).2);

            let mut sum = self.summarize_task_window(
                &card.card_id,
                &card.title,
                first_folder_path,
                window_days,
                &interactive,
                0,
                &[],
                &tax_rows,
            )?;
            sum.task_name = card.title.clone();
            if !card.summary.trim().is_empty() {
                sum.task_summary = card.summary.clone();
            }
            if !card.latest_deliverable.trim().is_empty() {
                sum.latest_deliverable = card.latest_deliverable.clone();
            }
            if !card.role_id.trim().is_empty() {
                let (rt, _, _) = self.resolve_role_meta(&card.role_id);
                sum.role_id = card.role_id.clone();
                sum.role_title = rt;
            }
            sum.is_folderless = false;
            sum.is_ai_card = true;
            sum.card_status = card.status.clone();
            sum.source_folders = card.source_folders.clone();
            sum.card_provider = card.provider.clone();
            summaries.push(sum);
        }
        summaries.truncate(if limit == 0 { 40 } else { limit });
        Ok(summaries)
    }

    /// Single-truth windowed list of folder-grouped Big Tasks.
    /// Uses `list_all_sessions` (no 1200/2000 truncation) and the EXACT same partitioning
    /// and aggregation logic as `task_report(task_id, window_days)`.
    /// Folderless (`role:*`) groups always sort to the end.
    pub fn list_task_groups_windowed(
        &self,
        role_filter: Option<&str>,
        window_days: i64,
        limit: usize,
    ) -> Result<Vec<TaskGroupSummary>, StoreError> {
        let now = now_ms();
        let day_ms = 24_i64 * 3600 * 1000;
        let curr_cutoff = if window_days > 0 {
            now - window_days * day_ms
        } else {
            0
        };
        let prev_cutoff = if window_days > 0 {
            curr_cutoff - window_days * day_ms
        } else {
            0
        };

        let tax_rows = self.list_role_taxonomy()?;
        let all_sessions = self.list_all_sessions(
            if window_days > 0 {
                Some(prev_cutoff)
            } else {
                None
            },
            false,
        )?;

        struct Bucket {
            name: String,
            folder_path: Option<String>,
            interactive: Vec<SessionRecord>,
            excluded: usize,
            prev_interactive: Vec<SessionRecord>,
        }

        let mut grouped: HashMap<String, Bucket> = HashMap::new();
        for s in all_sessions {
            if let Some(rf) = role_filter {
                if !rf.is_empty() && Self::effective_role_id_for_session(&s, &tax_rows) != rf {
                    continue;
                }
            }
            let (tid, tname, fpath) = derive_task_folder(&s);
            let entry = grouped.entry(tid).or_insert_with(|| Bucket {
                name: tname,
                folder_path: fpath,
                interactive: Vec::new(),
                excluded: 0,
                prev_interactive: Vec::new(),
            });
            if s.ended_at_ms >= curr_cutoff {
                if is_interactive_session(&s) {
                    entry.interactive.push(s);
                } else {
                    entry.excluded += 1;
                }
            } else if window_days > 0 && s.ended_at_ms >= prev_cutoff && is_interactive_session(&s)
            {
                entry.prev_interactive.push(s);
            }
        }

        let mut summaries = Vec::with_capacity(grouped.len());
        for (task_id, mut b) in grouped {
            if b.interactive.is_empty() {
                continue;
            }
            b.interactive
                .sort_by_key(|a| std::cmp::Reverse(a.ended_at_ms));
            let sum = self.summarize_task_window(
                &task_id,
                &b.name,
                b.folder_path,
                window_days,
                &b.interactive,
                b.excluded,
                &b.prev_interactive,
                &tax_rows,
            )?;
            summaries.push(sum);
        }

        // Real project folders first, folderless ("无项目目录") always at the bottom
        summaries.sort_by(|a, b| {
            a.is_folderless
                .cmp(&b.is_folderless)
                .then_with(|| b.interactive_count.cmp(&a.interactive_count))
                .then_with(|| b.latest_ts_ms.cmp(&a.latest_ts_ms))
        });
        summaries.truncate(if limit == 0 { 80 } else { limit });
        Ok(summaries)
    }

    /// Backward-compatible wrapper defaulting to 30-day window.
    pub fn list_task_groups(
        &self,
        role_filter: Option<&str>,
        _include_noise: bool,
        limit: usize,
    ) -> Result<Vec<TaskGroupSummary>, StoreError> {
        self.list_task_groups_windowed(role_filter, DEFAULT_WINDOW_DAYS, limit)
    }

    /// Single-truth `task_report(task_id, window_days)` — list, detail, verdict chips,
    /// and evidence review ALL read from this single canonical computation.
    pub fn task_report(
        &self,
        task_id: &str,
        window_days: i64,
    ) -> Result<Option<TaskGroupDetail>, StoreError> {
        let now = now_ms();
        let day_ms = 24_i64 * 3600 * 1000;
        let curr_cutoff = if window_days > 0 {
            now - window_days * day_ms
        } else {
            0
        };
        let prev_cutoff = if window_days > 0 {
            curr_cutoff - window_days * day_ms
        } else {
            0
        };

        let all_sessions = self.list_all_sessions(
            if window_days > 0 {
                Some(prev_cutoff)
            } else {
                None
            },
            false,
        )?;

        let mut matched_name = String::new();
        let mut matched_path = None;
        let mut interactive = Vec::new();
        let mut excluded_count = 0usize;
        let mut prev_interactive = Vec::new();
        let mut ai_card_opt: Option<AiTaskCardRecord> = None;

        if task_id.starts_with("ai-card:") {
            if let Some(card) = self.get_ai_task_card(task_id)? {
                let wanted: HashSet<&str> = card.session_ids.iter().map(|s| s.as_str()).collect();
                let full_sessions = self.list_all_sessions(None, false)?;
                matched_name = card.title.clone();
                for s in full_sessions {
                    if !wanted.contains(s.session_id.as_str()) {
                        continue;
                    }
                    if matched_path.is_none() {
                        matched_path = derive_task_folder(&s).2;
                    }
                    if is_interactive_session(&s) {
                        interactive.push(s);
                    } else {
                        excluded_count += 1;
                    }
                }
                ai_card_opt = Some(card);
            }
        } else {
            for s in all_sessions {
                let (tid, tname, fpath) = derive_task_folder(&s);
                if tid != task_id {
                    continue;
                }
                if matched_name.is_empty() {
                    matched_name = tname;
                    matched_path = fpath;
                }
                if s.ended_at_ms >= curr_cutoff {
                    if is_interactive_session(&s) {
                        interactive.push(s);
                    } else {
                        excluded_count += 1;
                    }
                } else if window_days > 0
                    && s.ended_at_ms >= prev_cutoff
                    && is_interactive_session(&s)
                {
                    prev_interactive.push(s);
                }
            }
        }

        if interactive.is_empty() {
            return Ok(None);
        }

        let tax_rows = self.list_role_taxonomy()?;
        interactive.sort_by_key(|a| std::cmp::Reverse(a.ended_at_ms));
        let mut summary = self.summarize_task_window(
            task_id,
            &matched_name,
            matched_path,
            window_days,
            &interactive,
            excluded_count,
            &prev_interactive,
            &tax_rows,
        )?;
        if let Some(card) = ai_card_opt {
            summary.task_name = card.title;
            if !card.summary.trim().is_empty() {
                summary.task_summary = card.summary;
            }
            if !card.latest_deliverable.trim().is_empty() {
                summary.latest_deliverable = card.latest_deliverable;
            }
            if !card.role_id.trim().is_empty() {
                let (rt, _, _) = self.resolve_role_meta(&card.role_id);
                summary.role_id = card.role_id;
                summary.role_title = rt;
            }
            summary.is_folderless = false;
            summary.is_ai_card = true;
            summary.card_status = card.status;
            summary.source_folders = card.source_folders;
            summary.card_provider = card.provider;
        }

        let inter_ids: Vec<String> = interactive.iter().map(|s| s.session_id.clone()).collect();
        let ro_map = self.first_tool_readonly_map(&inter_ids)?;
        let feature_comparisons = compute_feature_comparisons(&interactive, &ro_map);

        // Return ALL interactive sessions in the window (so `list == detail == chips` holds 100%)
        let mut subtasks = Vec::with_capacity(interactive.len());
        let mut representative_sessions = Vec::new();

        for s in &interactive {
            let mode = classify_execution_mode(s);
            let verdict_label = effective_verdict_label(s);
            let verdict_source = effective_verdict_source(s);
            let verdict_reason = factual_verdict_reason(s);
            let (deliverable, artifacts_touched) =
                self.session_deliverable_and_artifacts(&s.session_id)?;
            let active_secs = effective_active_secs(s);

            let cleaned_goal = clean_display_text(&s.clean_goal, 140);
            let mut tp_quote: Option<String> = None;
            let mut tp_ev_id: Option<String> = None;
            let mut tp_ev_seq: Option<i64> = None;

            if matches!(verdict_label, "recovered" | "failed") {
                if let Ok(evs) = self.extract_session_turning_events(&s.session_id) {
                    // Strictly require a real, clean turning point that does NOT echo the opening goal
                    let distinct_tp = evs.iter().find_map(|e| {
                        if e.role_hint != "turning_point" {
                            return None;
                        }
                        let clean_q = clean_natural_quote(&e.text, 96)?;
                        if is_quote_echoing_goal(&clean_q, &cleaned_goal) {
                            return None;
                        }
                        Some((e, clean_q))
                    });
                    if let Some((tp, clean_q)) = distinct_tp {
                        tp_quote = Some(clean_q.clone());
                        tp_ev_id = Some(tp.event_id.clone());
                        tp_ev_seq = Some(tp.event_seq);
                        if representative_sessions.len() < 4 {
                            representative_sessions.push(RepresentativeCase {
                                session_id: s.session_id.clone(),
                                short_id: short_session_tag(&s.session_id),
                                agent_id: s.agent_id.clone(),
                                verdict_label: verdict_label.to_string(),
                                quote: clamp_chars(&clean_q, 72),
                                event_id: Some(tp.event_id.clone()),
                                event_seq: Some(tp.event_seq),
                            });
                        }
                    }
                }
            }

            subtasks.push(SubtaskItem {
                session_id: s.session_id.clone(),
                agent_id: s.agent_id.clone(),
                goal: if cleaned_goal.is_empty() {
                    "（无明确起始指令）".into()
                } else {
                    cleaned_goal
                },
                deliverable,
                artifacts_touched,
                execution_mode: mode,
                execution_label: mode.zh_label(s.turn_count, s.user_correction_count),
                outcome: s.outcome.as_str().to_string(),
                session_kind: s.session_kind.clone(),
                verdict_label: verdict_label.to_string(),
                verdict_source: verdict_source.to_string(),
                verdict_confidence: s.verdict_confidence,
                verdict_reason,
                active_duration_secs: active_secs,
                duration_secs: clean_session_duration_secs(s.started_at_ms, s.ended_at_ms),
                real_input_tokens: s.real_input_tokens,
                real_output_tokens: s.real_output_tokens,
                real_cache_tokens: s.real_cache_tokens,
                token_source: s.token_source.clone(),
                est_output_tokens: s.real_output_tokens.max(0) as u64,
                turn_count: s.turn_count,
                queued_count: s.queued_count,
                user_interrupt_count: s.user_interrupt_count,
                agent_error_count: s.agent_error_count,
                tool_error_count: s.tool_error_count,
                error_count: s.error_count,
                correction_count: s.user_correction_count,
                event_count: s.event_count,
                triage_bucket: s.triage_bucket.as_str().to_string(),
                turning_point_quote: tp_quote,
                turning_point_event_id: tp_ev_id,
                turning_point_event_seq: tp_ev_seq,
                started_at_ms: s.started_at_ms,
                ended_at_ms: s.ended_at_ms,
            });
        }

        let packet = self.build_task_evidence_packet_from_parts(
            &summary,
            &feature_comparisons,
            &interactive,
        )?;
        let review_input_hash = packet.input_hash.clone();

        // A review whose evidence changed since (a verdict changed: yours, or many at once by the AI judge)
        // still shows, marked stale, until you run it again.
        let cached_review = match self.get_task_review_cache(task_id, Some(&review_input_hash))? {
            Some(entry) => Some((entry, false)),
            None => self
                .get_task_review_cache(task_id, None)?
                .map(|e| (e, true)),
        }
        .and_then(|(entry, stale)| {
            serde_json::from_str::<EvidenceTaskReview>(&entry.review_json)
                .ok()
                .map(|mut r| {
                    r.cached = true;
                    r.stale = stale;
                    r
                })
        });

        let inter_refs: Vec<&SessionRecord> = interactive.iter().collect();
        let empty_win = HashMap::new();
        let contrast_pair = self
            .pick_contrast_review_pair_with_thresholds(
                &inter_refs,
                &empty_win,
                Some(&summary.task_name),
                6,
                3,
            )
            .ok()
            .flatten();

        Ok(Some(TaskGroupDetail {
            window_days,
            summary,
            feature_comparisons,
            representative_sessions,
            subtasks,
            cached_review,
            review_input_hash,
            contrast_pair,
        }))
    }

    /// Backward-compatible alias defaulting to 30-day window.
    pub fn get_task_detail(&self, task_id: &str) -> Result<Option<TaskGroupDetail>, StoreError> {
        self.task_report(task_id, DEFAULT_WINDOW_DAYS)
    }

    /// Build a redacted Evidence Packet from real `failed` & `recovered` sessions (plus 1 `smooth` anchor)
    /// with verified `event_id` + `event_seq` references and a stable content `input_hash`.
    pub fn build_task_evidence_packet(
        &self,
        task_id: &str,
        window_days: i64,
    ) -> Result<Option<EvidencePacket>, StoreError> {
        let Some(det) = self.task_report(task_id, window_days)? else {
            return Ok(None);
        };
        let now = now_ms();
        let curr_cutoff = if window_days > 0 {
            now - window_days * 24_i64 * 3600 * 1000
        } else {
            0
        };
        let all = self.list_all_sessions(
            if window_days > 0 {
                Some(curr_cutoff)
            } else {
                None
            },
            false,
        )?;
        let mut interactive: Vec<SessionRecord> = if task_id.starts_with("ai-card:") {
            let wanted: HashSet<String> = self
                .get_ai_task_card(task_id)?
                .map(|c| c.session_ids.into_iter().collect())
                .unwrap_or_default();
            self.list_all_sessions(None, false)?
                .into_iter()
                .filter(|s| wanted.contains(&s.session_id) && is_interactive_session(s))
                .collect()
        } else {
            all.into_iter()
                .filter(|s| derive_task_folder(s).0 == task_id && is_interactive_session(s))
                .collect()
        };
        interactive.sort_by_key(|a| std::cmp::Reverse(a.ended_at_ms));
        let packet = self.build_task_evidence_packet_from_parts(
            &det.summary,
            &det.feature_comparisons,
            &interactive,
        )?;
        Ok(Some(packet))
    }

    fn build_task_evidence_packet_from_parts(
        &self,
        summary: &TaskGroupSummary,
        feature_comparisons: &[FeatureStatRow],
        interactive: &[SessionRecord],
    ) -> Result<EvidencePacket, StoreError> {
        // Prioritize `recovered` (rich turning points) + `failed` (failure modes), plus up to 2 `smooth`.
        // Inside each, the sessions you judged yourself come first (then the newest): they are the
        // good and bad cases the review should learn from.
        let mut selected: Vec<&SessionRecord> = Vec::new();
        for target in ["recovered", "failed", "smooth"] {
            let cap = if target == "smooth" { 2 } else { 5 };
            let mut pool: Vec<&SessionRecord> = interactive
                .iter()
                .filter(|x| effective_verdict_label(x) == target)
                .collect();
            pool.sort_by_key(|x| effective_verdict_source(x) != "human"); // stable: newest first stays
            selected.extend(pool.into_iter().take(cap));
        }
        if selected.is_empty() {
            selected.extend(interactive.iter().take(4));
        }

        let mut pkt_sessions = Vec::with_capacity(selected.len());
        let mut hash_material = String::new();
        hash_material.push_str(EVIDENCE_JUDGE_VERSION);
        hash_material.push('|');
        hash_material.push_str(&summary.task_id);
        hash_material.push('|');
        hash_material.push_str(&summary.window_days.to_string());

        for f in feature_comparisons {
            hash_material.push_str(&format!("|{}:{}:{}", f.feature, f.smooth_pct, f.failed_pct));
        }

        for s in selected {
            let events = self.extract_session_turning_events(&s.session_id)?;
            hash_material.push_str(&format!(
                "|{}:{}:{}",
                s.session_id,
                effective_verdict_label(s),
                events.len()
            ));
            for ev in &events {
                hash_material.push(':');
                hash_material.push_str(&ev.event_id);
            }
            pkt_sessions.push(EvidencePacketSession {
                session_id: s.session_id.clone(),
                agent_id: s.agent_id.clone(),
                verdict_label: effective_verdict_label(s).to_string(),
                verdict_source: effective_verdict_source(s).to_string(),
                goal: clamp_chars(&redact_text(&s.clean_goal).redacted, 120),
                turn_count: s.turn_count,
                correction_count: s.user_correction_count,
                interrupt_count: s.user_interrupt_count,
                agent_error_count: s.agent_error_count,
                tool_error_count: s.tool_error_count,
                events,
            });
        }

        let input_hash = deterministic_hex_hash(&hash_material);

        Ok(EvidencePacket {
            task_id: summary.task_id.clone(),
            task_name: summary.task_name.clone(),
            role_id: summary.role_id.clone(),
            role_title: summary.role_title.clone(),
            window_days: summary.window_days,
            input_hash,
            feature_comparisons: feature_comparisons.to_vec(),
            sessions: pkt_sessions,
        })
    }
}

/// The id each new card is saved under. A new card takes an old card's id when it holds more than
/// half of that card's sessions that the new run placed anywhere (sessions it left out, e.g. aged
/// out of the window, don't count against it). Pairs are matched one-to-one, biggest overlap first;
/// an even split matches neither half, so the app asks about both again instead of guessing.
/// A new card that matches nothing keeps its own slug, suffixed if that slug is already taken.
fn carry_forward_card_ids(old: &[AiTaskCardRecord], new: &[AiTaskCardRecord]) -> Vec<String> {
    let placed: HashSet<&str> = new
        .iter()
        .flat_map(|c| c.session_ids.iter().map(String::as_str))
        .collect();
    let mut pairs: Vec<(usize, usize, usize)> = Vec::new(); // (overlap, new idx, old idx)
    for (oi, o) in old.iter().enumerate() {
        let kept: HashSet<&str> = o
            .session_ids
            .iter()
            .map(String::as_str)
            .filter(|s| placed.contains(s))
            .collect();
        for (ni, n) in new.iter().enumerate() {
            let overlap = n
                .session_ids
                .iter()
                .filter(|s| kept.contains(s.as_str()))
                .count();
            if overlap * 2 > kept.len() {
                pairs.push((overlap, ni, oi));
            }
        }
    }
    pairs.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));

    let mut ids: Vec<Option<String>> = vec![None; new.len()];
    let mut old_used = vec![false; old.len()];
    for (_, ni, oi) in pairs {
        if ids[ni].is_none() && !old_used[oi] {
            ids[ni] = Some(old[oi].card_id.clone());
            old_used[oi] = true;
        }
    }
    let mut taken: HashSet<String> = ids.iter().flatten().cloned().collect();
    new.iter()
        .zip(ids)
        .map(|(n, id)| {
            id.unwrap_or_else(|| {
                let mut cand = n.card_id.clone();
                let mut k = 2;
                while taken.contains(&cand) {
                    cand = format!("{}-{}", n.card_id, k);
                    k += 1;
                }
                taken.insert(cand.clone());
                cand
            })
        })
        .collect()
}
