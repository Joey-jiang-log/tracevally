use std::collections::{HashMap, HashSet};
use std::path::Path;

use core_model::{now_ms, redact_text};
use core_store::tasks::{
    clamp_chars, clean_display_text, effective_verdict_label, is_interactive_session,
    DEFAULT_WINDOW_DAYS,
};
use core_store::{derive_task_folder, AiTaskCardRecord, Store};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::miner::MineError;
use crate::provider::{extract_json_object, invoke_text_model_with_schema, ProviderKind};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiTaskOrganizeReport {
    pub provider: String,
    pub window_days: i64,
    pub sessions_analyzed: usize,
    pub cards_count: usize,
    pub updated_at_ms: i64,
    pub cards: Vec<AiTaskCardRecord>,
}

#[derive(Debug, Clone)]
struct SessionBrief {
    idx: usize,
    session_id: String,
    folder_name: String,
    role_id: String,
    verdict: &'static str,
    turns: i64,
    goal: String,
    deliverable: String,
    ended_at_ms: i64,
}

#[derive(Debug, Deserialize)]
struct LlmOrganizeOutput {
    tasks: Vec<LlmTaskCardEntry>,
}

#[derive(Debug, Deserialize)]
struct LlmTaskCardEntry {
    slug: String,
    title: String,
    summary: String,
    role_id: String,
    status: String,
    session_indices: Vec<usize>,
    latest_deliverable: String,
}

fn organize_output_schema() -> serde_json::Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["tasks"],
        "properties": {
            "tasks": {
                "type": "array",
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["slug", "title", "summary", "role_id", "status", "session_indices", "latest_deliverable"],
                    "properties": {
                        "slug": { "type": "string" },
                        "title": { "type": "string" },
                        "summary": { "type": "string" },
                        "role_id": { "type": "string" },
                        "status": { "type": "string" },
                        "session_indices": {
                            "type": "array",
                            "items": { "type": "integer" }
                        },
                        "latest_deliverable": { "type": "string" }
                    }
                }
            }
        }
    })
}

fn sanitize_card_slug(raw: &str, idx: usize) -> String {
    let mut slug: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    while slug.contains("--") {
        slug = slug.replace("--", "-");
    }
    let trimmed = slug.trim_matches('-');
    if trimmed.is_empty() {
        format!("ai-card:topic-{}", idx + 1)
    } else {
        format!("ai-card:{}", &trimmed[..trimmed.len().min(36)])
    }
}

fn normalize_card_status(raw: &str, sessions: &[&SessionBrief]) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "done" | "completed" | "finished" | "已收口" => "done".to_string(),
        "blocked" | "stuck" | "failed" | "卡住" => "blocked".to_string(),
        "active" | "in_progress" | "ongoing" | "进行中" => "active".to_string(),
        _ => infer_status_from_sessions(sessions),
    }
}

fn infer_status_from_sessions(sessions: &[&SessionBrief]) -> String {
    let recent_failed = sessions
        .iter()
        .take(2)
        .filter(|s| s.verdict == "failed")
        .count();
    let total_failed = sessions.iter().filter(|s| s.verdict == "failed").count();
    let total_ok = sessions
        .iter()
        .filter(|s| matches!(s.verdict, "smooth" | "recovered"))
        .count();
    if recent_failed >= 1 && total_failed >= total_ok {
        "blocked".to_string()
    } else if total_ok > 0 && recent_failed == 0 && total_failed == 0 {
        "done".to_string()
    } else {
        "active".to_string()
    }
}

/// Classify a session's goal into a coarse semantic theme key so offline grouping
/// separates unrelated matters that happened to live in the same project folder.
fn offline_topic_bucket(b: &SessionBrief) -> (&'static str, &'static str) {
    let g = format!("{} {}", b.goal, b.deliverable).to_lowercase();
    if g.contains("官网")
        || g.contains("首页")
        || g.contains("界面")
        || g.contains("排版")
        || g.contains("样式")
        || g.contains("icon")
        || g.contains("图标")
        || g.contains("ui")
        || g.contains("设计")
    {
        ("ui-polish", "界面与体验打磨")
    } else if g.contains("ios")
        || g.contains("swift")
        || g.contains("模拟器")
        || g.contains("上架")
        || g.contains("审核")
        || g.contains("app store")
        || g.contains("xcode")
    {
        ("ios-release", "iOS 调试与发布准备")
    } else if g.contains("研报")
        || g.contains("财报")
        || g.contains("估值")
        || g.contains("个股")
        || g.contains("纪要")
        || g.contains("量化")
        || g.contains("ticker")
        || g.contains("research")
    {
        ("equity-research", "投研分析与纪要核验")
    } else if g.contains("文章")
        || g.contains("周刊")
        || g.contains("精选")
        || g.contains("小红书")
        || g.contains("公众号")
        || g.contains("润色")
        || g.contains("文案")
        || g.contains("pdf")
    {
        ("content-editorial", "内容精选与图文排版")
    } else if g.contains("agent")
        || g.contains("mcp")
        || g.contains("skill")
        || g.contains("trace")
        || g.contains("prompt")
        || g.contains("langgraph")
        || g.contains("swarm")
    {
        ("agent-dev", "智能体工作流与排错")
    } else if g.contains("部署")
        || g.contains("发布")
        || g.contains("数据库")
        || g.contains("migration")
        || g.contains("cloud run")
        || g.contains("ci")
        || g.contains("git")
        || g.contains("构建")
    {
        ("eng-ops", "工程构建与发布运维")
    } else {
        ("general-work", "日常协作与问题排查")
    }
}

fn collect_recent_session_briefs(
    store: &Store,
    window_days: i64,
    max_sessions: usize,
) -> Result<Vec<SessionBrief>, MineError> {
    let win = if window_days <= 0 {
        DEFAULT_WINDOW_DAYS
    } else {
        window_days
    };
    let cutoff = now_ms() - win * 24_i64 * 3600 * 1000;
    let tax_rows = store.list_role_taxonomy()?;
    let mut sessions: Vec<_> = store
        .list_all_sessions(Some(cutoff), false)?
        .into_iter()
        .filter(is_interactive_session)
        .collect();
    sessions.sort_by_key(|a| std::cmp::Reverse(a.ended_at_ms));
    sessions.truncate(max_sessions);

    let mut out = Vec::with_capacity(sessions.len());
    for (idx, s) in sessions.into_iter().enumerate() {
        let (_, fname, fpath) = derive_task_folder(&s);
        let folder_name = if fpath.is_some() {
            fname
        } else {
            "无目录对话".to_string()
        };
        let role_id = Store::effective_role_id_for_session(&s, &tax_rows);
        let goal = clean_display_text(&redact_text(&s.clean_goal).redacted, 96);
        let (raw_deliv, _) = store
            .session_deliverable_and_artifacts(&s.session_id)
            .unwrap_or_default();
        let deliverable = clean_display_text(&redact_text(&raw_deliv).redacted, 84);
        let verdict = effective_verdict_label(&s);
        let turns = s.turn_count;
        let ended_at_ms = s.ended_at_ms;
        out.push(SessionBrief {
            idx: idx + 1,
            session_id: s.session_id,
            folder_name,
            role_id,
            verdict,
            turns,
            goal,
            deliverable,
            ended_at_ms,
        });
    }
    Ok(out)
}

fn build_offline_semantic_cards(
    briefs: &[SessionBrief],
    window_days: i64,
    now: i64,
) -> Vec<AiTaskCardRecord> {
    // Group by `(topic_slug, dominant_folder_or_role)` so mixed folders split cleanly
    // while cohesive single-topic projects stay together.
    let mut groups: HashMap<String, (&'static str, Vec<&SessionBrief>)> = HashMap::new();
    for b in briefs {
        let (topic_slug, topic_label) = offline_topic_bucket(b);
        let key = if topic_slug == "general-work" {
            format!("folder:{}", b.folder_name)
        } else {
            format!("topic:{}", topic_slug)
        };
        groups
            .entry(key)
            .or_insert_with(|| (topic_label, Vec::new()))
            .1
            .push(b);
    }

    let mut ranked: Vec<(String, &'static str, Vec<&SessionBrief>)> = groups
        .into_iter()
        .map(|(k, (lbl, list))| (k, lbl, list))
        .collect();
    ranked.sort_by(|a, b| {
        b.2.len().cmp(&a.2.len()).then_with(|| {
            let ta = a.2.first().map(|x| x.ended_at_ms).unwrap_or(0);
            let tb = b.2.first().map(|x| x.ended_at_ms).unwrap_or(0);
            tb.cmp(&ta)
        })
    });

    let mut cards = Vec::new();
    for (idx, (key, topic_label, list)) in ranked.into_iter().take(8).enumerate() {
        if list.is_empty() {
            continue;
        }
        let mut role_counts: HashMap<&str, usize> = HashMap::new();
        let mut folder_counts: HashMap<&str, usize> = HashMap::new();
        for s in &list {
            *role_counts.entry(s.role_id.as_str()).or_insert(0) += 1;
            if s.folder_name != "无目录对话" {
                *folder_counts.entry(s.folder_name.as_str()).or_insert(0) += 1;
            }
        }
        let role_id = role_counts
            .into_iter()
            .max_by_key(|(_, c)| *c)
            .map(|(r, _)| r.to_string())
            .unwrap_or_else(|| "general".to_string());
        let mut folders: Vec<(String, usize)> = folder_counts
            .into_iter()
            .map(|(f, c)| (f.to_string(), c))
            .collect();
        folders.sort_by_key(|a| std::cmp::Reverse(a.1));
        let source_folders: Vec<String> = folders.into_iter().take(3).map(|(f, _)| f).collect();

        let title = if key.starts_with("folder:") {
            let fname = key.trim_start_matches("folder:");
            if fname == "无目录对话" {
                "零散问答与临时协助".to_string()
            } else {
                format!("{} 推进与维护", clamp_chars(fname, 18))
            }
        } else {
            topic_label.to_string()
        };

        let sample_goal = list
            .iter()
            .map(|s| s.goal.as_str())
            .find(|g| !g.is_empty())
            .unwrap_or("围绕该主题的近期 AI 协作");
        let summary = if source_folders.is_empty() {
            format!(
                "近 {} 天共 {} 次交互，最近聚焦：{}",
                window_days,
                list.len(),
                clamp_chars(sample_goal, 48)
            )
        } else {
            format!(
                "涉及 {}（{} 次交互），最近聚焦：{}",
                source_folders.join("、"),
                list.len(),
                clamp_chars(sample_goal, 40)
            )
        };
        let latest_deliverable = list
            .iter()
            .map(|s| s.deliverable.as_str())
            .find(|d| !d.is_empty() && !d.contains("暂无明确"))
            .unwrap_or(sample_goal)
            .to_string();

        cards.push(AiTaskCardRecord {
            card_id: sanitize_card_slug(&key, idx),
            title,
            summary,
            role_id,
            status: infer_status_from_sessions(&list),
            source_folders,
            session_ids: list.iter().map(|s| s.session_id.clone()).collect(),
            latest_deliverable: clamp_chars(&latest_deliverable, 110),
            provider: "offline_heuristic".to_string(),
            window_days,
            sort_order: idx as i64,
            updated_at_ms: now,
        });
    }
    cards
}

/// Let the Agent read recent interactive session goals & deliverables and organize them
/// into semantic Task Cards (splitting mixed folders, merging related cross-folder work).
/// Grounded strictly in real `session_id`s; falls back cleanly to offline topic grouping.
pub async fn organize_semantic_task_cards(
    db_path: &Path,
    preferred: Option<ProviderKind>,
    window_days: i64,
) -> Result<AiTaskOrganizeReport, MineError> {
    let win = if window_days <= 0 {
        DEFAULT_WINDOW_DAYS
    } else {
        window_days
    };
    let store = Store::open(db_path)?;
    let briefs = collect_recent_session_briefs(&store, win, 90)?;
    let now = now_ms();

    if briefs.is_empty() {
        store.save_ai_task_cards(&mut [])?;
        return Ok(AiTaskOrganizeReport {
            provider: "offline_heuristic".into(),
            window_days: win,
            sessions_analyzed: 0,
            cards_count: 0,
            updated_at_ms: now,
            cards: Vec::new(),
        });
    }

    if matches!(preferred, Some(ProviderKind::OfflineHeuristic)) {
        let mut cards = build_offline_semantic_cards(&briefs, win, now);
        store.save_ai_task_cards(&mut cards)?;
        return Ok(AiTaskOrganizeReport {
            provider: "offline_heuristic".into(),
            window_days: win,
            sessions_analyzed: briefs.len(),
            cards_count: cards.len(),
            updated_at_ms: now,
            cards,
        });
    }

    let tax_rows = store.list_role_taxonomy()?;
    let valid_roles: Vec<String> = tax_rows
        .iter()
        .map(|r| format!("{}({})", r.role_id, r.role_title))
        .collect();
    let valid_role_set: HashSet<String> = tax_rows.iter().map(|r| r.role_id.clone()).collect();

    let session_lines: Vec<String> = briefs
        .iter()
        .map(|b| {
            format!(
                "[{}] dir={} | role={} | verdict={} | turns={} | goal={} | out={}",
                b.idx,
                clamp_chars(&b.folder_name, 26),
                b.role_id,
                b.verdict,
                b.turns,
                clamp_chars(&b.goal, 64),
                clamp_chars(&b.deliverable, 54),
            )
        })
        .collect();

    let prompt = format!(
        r#"你是 Trace Valley 的本地任务总览整理助手。用户最近与 AI 进行了 {} 次真实交互，请帮他把这些分散在不同目录里的对话，按「真实在做的几件大事」整理成 4 到 8 张简洁易懂的中文「AI 任务卡片」。

核心要求：
1. 不要机械照搬文件夹名字！如果同一个大文件夹里混着几件不同的事（比如官网改版、iOS 调试、内容精选），请按真实目标拆成不同任务卡片；跨文件夹做同一件事的可以合并。
2. 每张卡片的 `title` 用自然大白话中文（6–16字，一眼看懂在干嘛），`summary` 用一句平实中文说明当前重点和进展。
3. `role_id` 优先从用户已有角色中选择：[{}]，无匹配时填 "general"。
4. `status` 只能是 "active"（推进中）、"done"（近期已顺畅收口）、"blocked"（连续翻车或卡住）。
5. `session_indices` 必须只填下面清单中真实出现的序号整数，每个序号最多出现一次，尽量覆盖主要会话。
6. `latest_deliverable` 从该组会话的真实 `out=` 中提炼一句最新产出，严禁编造。
7. 只输出符合 JSON Schema 的纯 JSON。

最近 {} 天真实交互清单：
{}"#,
        briefs.len(),
        if valid_roles.is_empty() {
            "general".to_string()
        } else {
            valid_roles.join(", ")
        },
        win,
        session_lines.join("\n")
    );

    fn provider_kind_slug(p: ProviderKind) -> &'static str {
        match p {
            ProviderKind::CodexCli => "codex_cli",
            ProviderKind::GeminiCli => "gemini_cli",
            ProviderKind::ClaudeCli => "claude_cli",
            ProviderKind::OpenAiApi => "open_ai_api",
            ProviderKind::AnthropicApi => "anthropic_api",
            ProviderKind::GeminiApi => "gemini_api",
            ProviderKind::OfflineHeuristic => "offline_heuristic",
        }
    }

    let schema = organize_output_schema();
    match invoke_text_model_with_schema(preferred, &prompt, Some(schema)).await {
        Ok((raw, provider_kind)) => {
            let provider_name = provider_kind_slug(provider_kind).to_string();
            let parsed: Result<LlmOrganizeOutput, _> =
                serde_json::from_str(extract_json_object(&raw));
            if let Ok(out) = parsed {
                let by_idx: HashMap<usize, &SessionBrief> =
                    briefs.iter().map(|b| (b.idx, b)).collect();
                let mut used_ids: HashSet<String> = HashSet::new();
                let mut used_slugs: HashSet<String> = HashSet::new();
                let mut cards: Vec<AiTaskCardRecord> = Vec::new();

                for (i, item) in out.tasks.into_iter().take(10).enumerate() {
                    let mut grouped: Vec<&SessionBrief> = Vec::new();
                    for idx in item.session_indices {
                        if let Some(b) = by_idx.get(&idx) {
                            if used_ids.insert(b.session_id.clone()) {
                                grouped.push(*b);
                            }
                        }
                    }
                    if grouped.is_empty() {
                        continue;
                    }
                    grouped.sort_by_key(|a| std::cmp::Reverse(a.ended_at_ms));

                    let mut cid = sanitize_card_slug(&item.slug, i);
                    if !used_slugs.insert(cid.clone()) {
                        cid = format!("{}-{}", cid, i + 1);
                        used_slugs.insert(cid.clone());
                    }

                    let mut fcounts: HashMap<&str, usize> = HashMap::new();
                    for s in &grouped {
                        if s.folder_name != "无目录对话" {
                            *fcounts.entry(s.folder_name.as_str()).or_insert(0) += 1;
                        }
                    }
                    let mut fvec: Vec<(String, usize)> = fcounts
                        .into_iter()
                        .map(|(f, c)| (f.to_string(), c))
                        .collect();
                    fvec.sort_by_key(|a| std::cmp::Reverse(a.1));
                    let source_folders: Vec<String> =
                        fvec.into_iter().take(3).map(|(f, _)| f).collect();

                    let role_id = if valid_role_set.contains(item.role_id.trim()) {
                        item.role_id.trim().to_string()
                    } else {
                        grouped[0].role_id.clone()
                    };
                    let title = clamp_chars(item.title.trim(), 28);
                    let summary = clamp_chars(item.summary.trim(), 96);
                    let latest_deliverable = if item.latest_deliverable.trim().is_empty() {
                        grouped
                            .iter()
                            .map(|s| s.deliverable.as_str())
                            .find(|d| !d.is_empty())
                            .unwrap_or("")
                            .to_string()
                    } else {
                        clamp_chars(item.latest_deliverable.trim(), 110)
                    };

                    cards.push(AiTaskCardRecord {
                        card_id: cid,
                        title: if title.is_empty() {
                            format!("主题任务 {}", i + 1)
                        } else {
                            title
                        },
                        summary,
                        role_id,
                        status: normalize_card_status(&item.status, &grouped),
                        source_folders,
                        session_ids: grouped.iter().map(|s| s.session_id.clone()).collect(),
                        latest_deliverable,
                        provider: provider_name.clone(),
                        window_days: win,
                        sort_order: cards.len() as i64,
                        updated_at_ms: now,
                    });
                }

                if !cards.is_empty() {
                    store.save_ai_task_cards(&mut cards)?;
                    return Ok(AiTaskOrganizeReport {
                        provider: provider_name,
                        window_days: win,
                        sessions_analyzed: briefs.len(),
                        cards_count: cards.len(),
                        updated_at_ms: now,
                        cards,
                    });
                }
            }
            // Fallback cleanly if model returned unparseable/empty JSON
            let mut cards = build_offline_semantic_cards(&briefs, win, now);
            store.save_ai_task_cards(&mut cards)?;
            Ok(AiTaskOrganizeReport {
                provider: "offline_heuristic".into(),
                window_days: win,
                sessions_analyzed: briefs.len(),
                cards_count: cards.len(),
                updated_at_ms: now,
                cards,
            })
        }
        Err(_) => {
            let mut cards = build_offline_semantic_cards(&briefs, win, now);
            store.save_ai_task_cards(&mut cards)?;
            Ok(AiTaskOrganizeReport {
                provider: "offline_heuristic".into(),
                window_days: win,
                sessions_analyzed: briefs.len(),
                cards_count: cards.len(),
                updated_at_ms: now,
                cards,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_model::{SessionOutcome, SessionRecord, TriageBucket, CURRENT_DERIVE_VERSION};

    fn mk_session(id: &str, dir: &str, goal: &str, verdict: &str) -> SessionRecord {
        let now = now_ms();
        SessionRecord {
            session_id: id.into(),
            agent_id: "claude-code".into(),
            source_path: format!("/tmp/{}.jsonl", id),
            directory: Some(dir.into()),
            started_at_ms: now - 3_600_000,
            ended_at_ms: now - 60_000,
            event_count: 10,
            turn_count: 4,
            error_count: 0,
            user_correction_count: if verdict == "recovered" { 1 } else { 0 },
            is_subagent: false,
            triage_score: 0.8,
            triage_bucket: TriageBucket::HighValue,
            triage_reasons: vec![],
            cluster_id: Some("ui-design".into()),
            clean_goal: goal.into(),
            outcome: if verdict == "smooth" {
                SessionOutcome::Smooth
            } else {
                SessionOutcome::Recovered
            },
            digest: None,
            updated_at_ms: now,
            session_kind: "interactive".into(),
            real_input_tokens: 1000,
            real_output_tokens: 2000,
            real_cache_tokens: 0,
            token_source: "usage".into(),
            active_duration_secs: 240,
            user_interrupt_count: 0,
            agent_error_count: 0,
            tool_error_count: 0,
            verdict_label: verdict.into(),
            verdict_source: "rule".into(),
            verdict_confidence: 0.8,
            derive_version: CURRENT_DERIVE_VERSION,
            ..Default::default()
        }
    }

    #[tokio::test]
    async fn offline_organizer_splits_mixed_folder_into_semantic_cards_and_hydrates_single_truth() {
        let tmp = std::env::temp_dir().join(format!("tv_organize_{}.sqlite3", now_ms()));
        let mut store = Store::open(&tmp).unwrap();
        let batch = vec![
            mk_session(
                "s-ui",
                "/Users/demo/investmind-langgraph",
                "官网首页太丑了，重新排版视觉和图标",
                "recovered",
            ),
            mk_session(
                "s-ios",
                "/Users/demo/investmind-langgraph",
                "清除 iOS 模拟器缓存并准备 App Store 上架审核",
                "smooth",
            ),
            mk_session(
                "s-news",
                "/Users/demo/investmind-langgraph",
                "每周六精选高质量文章并润色成公众号图文",
                "smooth",
            ),
        ];
        store.upsert_ingest_batch(&[], &batch, &[], &[]).unwrap();
        drop(store);

        let report = organize_semantic_task_cards(&tmp, Some(ProviderKind::OfflineHeuristic), 30)
            .await
            .unwrap();
        assert_eq!(report.sessions_analyzed, 3);
        assert_eq!(report.cards_count, 3);

        let store = Store::open(&tmp).unwrap();
        let groups = store.list_ai_task_groups_windowed(None, 30, 20).unwrap();
        assert_eq!(groups.len(), 3);
        assert!(groups.iter().all(|g| g.is_ai_card));
        let first_detail = store.task_report(&groups[0].task_id, 30).unwrap().unwrap();
        assert_eq!(
            first_detail.summary.interactive_count,
            groups[0].interactive_count
        );
        let _ = std::fs::remove_file(&tmp);
    }
}
