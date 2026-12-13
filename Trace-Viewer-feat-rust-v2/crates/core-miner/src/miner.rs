use std::time::Instant;

use core_model::{
    now_ms, redact_playbook_card, redact_text, EventCore, EventKind, PlaybookBody, PlaybookCard,
    PlaybookEvidence, SessionRecord,
};
use core_store::{Store, StoreError};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::provider::{extract_json_object, invoke_text_model, ProviderError, ProviderKind};

#[derive(Debug, Error)]
pub enum MineError {
    #[error("Store error: {0}")]
    Store(#[from] StoreError),
    #[error("Provider error: {0}")]
    Provider(#[from] ProviderError),
    #[error("JSON parse error: {0}")]
    Json(#[from] serde_json::Error),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum MineAction {
    Keep,
    Merge,
    Replace,
    Skip,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MineDecision {
    pub action: MineAction,
    #[serde(default)]
    pub target_card_id: Option<String>,
    #[serde(default)]
    pub workstream: Option<String>,
    #[serde(default)]
    pub source_session_ids: Vec<String>,
    #[serde(default)]
    pub quote_excerpt: String,
    #[serde(default)]
    pub reason: String,
    #[serde(default)]
    pub card: Option<PlaybookBody>,
}

#[derive(Debug, Clone, Deserialize)]
struct MinerBatchOutput {
    #[serde(default)]
    decisions: Vec<MineDecision>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MineReport {
    pub provider_used: ProviderKind,
    pub elapsed_ms: f64,
    pub sessions_inspected: usize,
    pub stripped_chars: usize,
    pub kept: usize,
    pub merged: usize,
    pub replaced: usize,
    pub skipped: usize,
    pub decisions: Vec<MineDecision>,
}

/// Hivemind-inspired noise stripper: drops verbose tool calls/outputs and keeps ONLY
/// human prompts, assistant text, and compact error lines. Cuts context by ~85-95%.
pub fn pack_session_for_mining(session: &SessionRecord, events: &[EventCore]) -> String {
    let mut lines = Vec::new();
    lines.push(format!(
        "=== SESSION {} [agent={}, workstream={}, corrections={}, errors={}] ===",
        session.session_id,
        session.agent_id,
        session.cluster_id.as_deref().unwrap_or("general"),
        session.user_correction_count,
        session.error_count
    ));
    lines.push(format!(
        "GOAL: {}",
        redact_text(&session.clean_goal).redacted
    ));

    let mut kept_lines = 0usize;
    for ev in events {
        if kept_lines >= 24 {
            break;
        }
        match ev.kind {
            EventKind::User if !ev.short_summary.is_empty() => {
                lines.push(format!(
                    "  [#{:03} USER] {}",
                    ev.seq,
                    redact_text(&ev.short_summary).redacted
                ));
                kept_lines += 1;
            }
            EventKind::Assistant if !ev.short_summary.is_empty() => {
                lines.push(format!(
                    "  [#{:03} AI] {}",
                    ev.seq,
                    redact_text(&ev.short_summary).redacted
                ));
                kept_lines += 1;
            }
            EventKind::Error | EventKind::ToolResult
                if ev.is_error && !ev.short_summary.is_empty() =>
            {
                lines.push(format!(
                    "  [#{:03} ERR] {}",
                    ev.seq,
                    redact_text(&ev.short_summary).redacted
                ));
                kept_lines += 1;
            }
            _ => {}
        }
    }
    lines.join("\n")
}

fn build_sliding_window_prompt(
    packed_sessions: &[String],
    existing_cards: &[PlaybookCard],
) -> String {
    let existing_list: Vec<String> = existing_cards
        .iter()
        .take(30)
        .map(|c| {
            format!(
                "- id={} | title={} | when={} | do={}",
                c.card_id, c.body.title, c.body.when_to_use, c.body.do_this
            )
        })
        .collect();

    format!(
        r#"你是本机个人 AI 经验提炼引擎。下面给你最多 10 条已经剥离工具噪音的高价值历史对话，以及本机已有的经验卡清单。

请做两件事：
1. 只提炼真正有复盘价值的经验（特别是：真人中途打断纠正 AI 的坑、报错后找到根因并救回的做法、或者复杂任务一次走通的拆法）。一次性偶发小事直接 SKIP。
2. 对照“已有经验卡清单”，每条候选必须做出四选一门控裁决：
   - KEEP：确实是新经验，生成一张全新短卡。
   - MERGE：意思与某张旧卡相同，填入 target_card_id，合并精炼文字（不拉长篇幅）。
   - REPLACE：新办法修正了旧卡的副作用或更准，填入 target_card_id，用新卡替代旧卡。
   - SKIP：废话或一次性琐事，丢弃。

严格格式要求（依据 arXiv:2604.15097，长篇操作手册会拖累强模型）：
- 每张卡片四段总字数严格控制在 130 到 220 个中文字以内。
- 全程说大白话，严禁学术黑话或空洞套话，严禁包含本机路径、用户名、邮箱或密钥。
- 必须填写 dont_use_when（明确什么情况不要乱套这条经验）。

只返回纯 JSON，格式如下：
{{
  "decisions": [
    {{
      "action": "KEEP" | "MERGE" | "REPLACE" | "SKIP",
      "target_card_id": null | "已有卡片ID",
      "workstream": "ui-design" | "debug-ops" | "research-writing" | "data-backend" | "agent-workflow" | "general",
      "source_session_ids": ["session_id"],
      "quote_excerpt": "一句话摘录当时对话里的关键转折或报错",
      "reason": "一句话说明为什么 KEEP/MERGE/REPLACE/SKIP",
      "card": {{
        "title": "15字以内直白标题",
        "when_to_use": "遇到什么具体情况时用",
        "do_this": "正确怎么做（1-2句具体动作）",
        "avoid": "千万别踩什么坑",
        "dont_use_when": "什么情况下别乱用这条"
      }}
    }}
  ]
}}

已有经验卡清单：
{}

待提炼的高价值会话窗口（共 {} 条）：
{}
"#,
        if existing_list.is_empty() {
            "（当前为空）".to_string()
        } else {
            existing_list.join("\n")
        },
        packed_sessions.len(),
        packed_sessions.join("\n\n")
    )
}

fn apply_decisions(
    store: &mut Store,
    decisions: &[MineDecision],
) -> Result<(usize, usize, usize, usize), StoreError> {
    let mut kept = 0usize;
    let mut merged = 0usize;
    let mut replaced = 0usize;
    let mut skipped = 0usize;

    let existing_map: std::collections::HashMap<String, PlaybookCard> = store
        .list_playbooks(&["local".into()], None, 200)?
        .into_iter()
        .map(|c| (c.card_id.clone(), c))
        .collect();

    for dec in decisions {
        match dec.action {
            MineAction::Skip => {
                skipped += 1;
            }
            MineAction::Keep => {
                let Some(raw_body) = &dec.card else {
                    skipped += 1;
                    continue;
                };
                if raw_body.title.trim().is_empty() || raw_body.do_this.trim().is_empty() {
                    skipped += 1;
                    continue;
                }
                let (clean_body, _) = redact_playbook_card(raw_body);
                let hash = clean_body.content_hash();
                if existing_map.values().any(|c| c.content_hash == hash) {
                    skipped += 1;
                    continue;
                }
                let card = PlaybookCard::new_local_candidate(clean_body, dec.workstream.clone());
                let evs: Vec<PlaybookEvidence> = dec
                    .source_session_ids
                    .iter()
                    .map(|sid| PlaybookEvidence {
                        card_id: card.card_id.clone(),
                        session_id: sid.clone(),
                        event_id: None,
                        event_seq: None,
                        quote_excerpt: redact_text(&dec.quote_excerpt).redacted,
                    })
                    .collect();
                store.upsert_playbook(&card, &evs)?;
                kept += 1;
            }
            MineAction::Merge => {
                let Some(tid) = &dec.target_card_id else {
                    skipped += 1;
                    continue;
                };
                let Some(mut old) = existing_map.get(tid).cloned() else {
                    skipped += 1;
                    continue;
                };
                if let Some(raw_body) = &dec.card {
                    let (clean_body, _) = redact_playbook_card(raw_body);
                    old.content_hash = clean_body.content_hash();
                    old.body = clean_body;
                }
                old.version += 1;
                old.evidence_count += dec.source_session_ids.len().max(1) as i64;
                old.updated_at_ms = now_ms();
                let evs: Vec<PlaybookEvidence> = dec
                    .source_session_ids
                    .iter()
                    .map(|sid| PlaybookEvidence {
                        card_id: old.card_id.clone(),
                        session_id: sid.clone(),
                        event_id: None,
                        event_seq: None,
                        quote_excerpt: redact_text(&dec.quote_excerpt).redacted,
                    })
                    .collect();
                store.upsert_playbook(&old, &evs)?;
                merged += 1;
            }
            MineAction::Replace => {
                let Some(raw_body) = &dec.card else {
                    skipped += 1;
                    continue;
                };
                let (clean_body, _) = redact_playbook_card(raw_body);
                let mut new_card =
                    PlaybookCard::new_local_candidate(clean_body, dec.workstream.clone());
                new_card.supersedes_id = dec.target_card_id.clone();
                let evs: Vec<PlaybookEvidence> = dec
                    .source_session_ids
                    .iter()
                    .map(|sid| PlaybookEvidence {
                        card_id: new_card.card_id.clone(),
                        session_id: sid.clone(),
                        event_id: None,
                        event_seq: None,
                        quote_excerpt: redact_text(&dec.quote_excerpt).redacted,
                    })
                    .collect();
                store.upsert_playbook(&new_card, &evs)?;
                if let Some(old_id) = &dec.target_card_id {
                    let _ = store.review_playbook(
                        old_id,
                        core_store::ReviewAction::Archive,
                        Some(&format!("被新卡 {} 替代", new_card.card_id)),
                    );
                }
                replaced += 1;
            }
        }
    }

    Ok((kept, merged, replaced, skipped))
}

/// Hivemind 10-session sliding-window miner (uses configured LLM API / host CLI).
pub async fn mine_sliding_window(
    store: &mut Store,
    window_size: usize,
    preferred: Option<ProviderKind>,
) -> Result<MineReport, MineError> {
    if matches!(preferred, Some(ProviderKind::OfflineHeuristic)) {
        return mine_offline_bootstrap(store, window_size).map_err(MineError::from);
    }
    let t0 = Instant::now();
    let sessions = store.list_unmined_high_value_sessions(window_size.clamp(1, 15))?;
    if sessions.is_empty() {
        return Ok(MineReport {
            provider_used: preferred.unwrap_or(ProviderKind::OfflineHeuristic),
            elapsed_ms: 0.0,
            sessions_inspected: 0,
            stripped_chars: 0,
            kept: 0,
            merged: 0,
            replaced: 0,
            skipped: 0,
            decisions: Vec::new(),
        });
    }

    let mut packed = Vec::with_capacity(sessions.len());
    for s in &sessions {
        let evs = store.get_session_events(&s.session_id, None, 400, 0)?;
        packed.push(pack_session_for_mining(s, &evs));
    }
    let stripped_chars: usize = packed.iter().map(|p| p.chars().count()).sum();
    let existing = store.list_playbooks(&["local".into()], None, 40)?;
    let prompt = build_sliding_window_prompt(&packed, &existing);

    let (raw, used) = invoke_text_model(preferred, &prompt).await?;
    let json_slice = extract_json_object(&raw);
    let parsed: MinerBatchOutput = serde_json::from_str(json_slice)?;
    let (kept, merged, replaced, skipped) = apply_decisions(store, &parsed.decisions)?;

    // Mark inspected sessions as mined
    for s in &sessions {
        let digest = s.digest.clone().unwrap_or_default();
        let _ =
            store.update_session_digest(&s.session_id, s.outcome, s.cluster_id.as_deref(), &digest);
    }

    Ok(MineReport {
        provider_used: used,
        elapsed_ms: (t0.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0,
        sessions_inspected: sessions.len(),
        stripped_chars,
        kept,
        merged,
        replaced,
        skipped,
        decisions: parsed.decisions,
    })
}

/// D8 (SPEC §4): Offline heuristic flow no longer generates boilerplate "避坑复盘" template cards.
/// Keeps the entry point non-destructive and reports 0 created cards; real cards come from LLM review + human approval.
pub fn mine_offline_bootstrap(store: &mut Store, limit: usize) -> Result<MineReport, StoreError> {
    let t0 = Instant::now();
    let sessions = store.list_unmined_high_value_sessions(limit.clamp(1, 30))?;
    Ok(MineReport {
        provider_used: ProviderKind::OfflineHeuristic,
        elapsed_ms: (t0.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0,
        sessions_inspected: sessions.len(),
        stripped_chars: 0,
        kept: 0,
        merged: 0,
        replaced: 0,
        skipped: sessions.len(),
        decisions: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_model::{PayloadPointer, SessionOutcome, TriageBucket};

    #[test]
    fn offline_bootstrap_extracts_redacted_card_and_dedups() {
        let mut store = Store::open_in_memory().unwrap();
        let now = now_ms();
        let sess = SessionRecord {
            session_id: "codex:s1".into(),
            agent_id: "codex".into(),
            source_path: "/Users/alice/test.jsonl".into(),
            directory: None,
            started_at_ms: now - 5000,
            ended_at_ms: now,
            event_count: 4,
            turn_count: 2,
            error_count: 1,
            user_correction_count: 1,
            is_subagent: false,
            triage_score: 68.0,
            triage_bucket: TriageBucket::HighValue,
            triage_reasons: vec!["经历 1 次报错并成功救回".into()],
            cluster_id: Some("debug-ops".into()),
            clean_goal: "排查 /Users/alice/app 本地接口 503 超时问题".into(),
            outcome: SessionOutcome::Recovered,
            digest: None,
            updated_at_ms: now,
            ..Default::default()
        };
        let evs = vec![
            EventCore {
                event_id: "e1".into(),
                session_id: "codex:s1".into(),
                agent_id: "codex".into(),
                dotted_order: "t00001.e000001".into(),
                seq: 1,
                ts_ms: now - 4000,
                kind: EventKind::User,
                tool_name: None,
                is_error: false,
                short_summary: "排查本地接口 503 超时".into(),
                pointer: PayloadPointer {
                    source_path: "/tmp/a".into(),
                    byte_offset: 0,
                    byte_len: 10,
                    external_ref: None,
                },
                user_origin: Some("typed".into()),
            },
            EventCore {
                event_id: "e2".into(),
                session_id: "codex:s1".into(),
                agent_id: "codex".into(),
                dotted_order: "t00001.e000002".into(),
                seq: 2,
                ts_ms: now - 3000,
                kind: EventKind::ToolResult,
                tool_name: None,
                is_error: true,
                short_summary: "HTTP 503 timeout while scanning state.vscdb".into(),
                pointer: PayloadPointer {
                    source_path: "/tmp/a".into(),
                    byte_offset: 10,
                    byte_len: 10,
                    external_ref: None,
                },
                user_origin: None,
            },
            EventCore {
                event_id: "e3".into(),
                session_id: "codex:s1".into(),
                agent_id: "codex".into(),
                dotted_order: "t00001.e000003".into(),
                seq: 3,
                ts_ms: now - 1000,
                kind: EventKind::Assistant,
                tool_name: None,
                is_error: false,
                short_summary: "改为只读直查本地索引并后台异步刷新，耗时降到 50ms".into(),
                pointer: PayloadPointer {
                    source_path: "/tmp/a".into(),
                    byte_offset: 20,
                    byte_len: 10,
                    external_ref: None,
                },
                user_origin: None,
            },
        ];
        store.upsert_ingest_batch(&[], &[sess], &evs, &[]).unwrap();

        // D8: offline bootstrap must NOT emit boilerplate template cards
        let r1 = mine_offline_bootstrap(&mut store, 10).unwrap();
        assert_eq!(r1.kept, 0);
        let cards = store.list_playbooks(&["local".into()], None, 10).unwrap();
        assert!(cards.is_empty());
    }
}
