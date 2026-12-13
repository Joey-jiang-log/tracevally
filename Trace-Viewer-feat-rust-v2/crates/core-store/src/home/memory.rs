use std::collections::{HashMap, HashSet};

use core_model::{now_ms, PlaybookCard, PlaybookStatus};
use serde::{Deserialize, Serialize};

use crate::db::{Store, StoreError};
use crate::recall::{estimate_tokens, RecallStatsSummary};
use crate::tasks::{
    clamp_chars, clean_display_text, clean_natural_quote, effective_verdict_label,
    is_interactive_session, is_noisy_quote, is_quote_echoing_goal, DEFAULT_WINDOW_DAYS,
};

use super::{agent_display_label, BundledPlaybookCard};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoryFunnel {
    pub candidate: usize,
    pub confirmed: usize,
    pub deployed_shadow: usize,
    pub deployed_active: usize,
    pub proven: usize,
    pub retired: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CorrectionCluster {
    pub label: String,
    pub count: usize,
    pub sample_quote: String,
    pub session_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskTypePerf {
    pub role_id: String,
    pub label: String,
    pub success_rate_pct: u8,
    pub judged_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentPerfItem {
    pub agent_id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub success_rate_pct: Option<u8>,
    pub judged_count: usize,
    pub sample_sufficient: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResidentProfileBlock {
    pub markdown: String,
    pub token_estimate: usize,
    pub token_budget: usize,
    pub bullets: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DeploymentStatus {
    pub claude_md_installed: bool,
    pub claude_md_path: String,
    pub agents_md_installed: bool,
    pub agents_md_path: String,
    pub hook_mode: String, // "off" | "shadow" | "on"
    pub hook_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoryOverview {
    pub window_days: i64,
    pub funnel: MemoryFunnel,
    pub week_stats: RecallStatsSummary,
    pub top_corrections: Vec<CorrectionCluster>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub best_task_type: Option<TaskTypePerf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub riskiest_task_type: Option<TaskTypePerf>,
    pub agent_performance: Vec<AgentPerfItem>,
    pub profile: ResidentProfileBlock,
    pub deployment: DeploymentStatus,
    pub cards: Vec<BundledPlaybookCard>,
}

fn classify_correction_theme(text: &str) -> &'static str {
    let lc = text.to_ascii_lowercase();
    if lc.contains("没验证")
        || lc.contains("没跑")
        || lc.contains("还是错")
        || lc.contains("没修好")
        || lc.contains("显示是错")
        || lc.contains("still broken")
        || lc.contains("not fixed")
        || lc.contains("没测试")
    {
        "没验证就说修好了"
    } else if lc.contains("别改")
        || lc.contains("不要动")
        || lc.contains("范围")
        || lc.contains("多余")
        || lc.contains("回滚")
        || lc.contains("revert")
        || lc.contains("out of scope")
    {
        "改动超出约定范围"
    } else if lc.contains("遮挡")
        || lc.contains("对齐")
        || lc.contains("滚动")
        || lc.contains("太挤")
        || lc.contains("样式")
        || lc.contains("布局")
        || lc.contains("ui")
        || lc.contains("页面")
    {
        "界面遮挡或布局跑偏"
    } else if lc.contains("数据源")
        || lc.contains("路径")
        || lc.contains("表")
        || lc.contains("字段")
        || lc.contains("接口")
        || lc.contains("口径")
        || lc.contains("schema")
    {
        "数据源或接口口径用错"
    } else if lc.contains("报错")
        || lc.contains("error")
        || lc.contains("failed")
        || lc.contains("panic")
        || lc.contains("挂了")
    {
        "遇报错未查根因直接盲改"
    } else {
        "未先对齐需求就动手修改"
    }
}

impl Store {
    /// Extract top 3 recurring user correction themes from real `failed` / `recovered` sessions.
    pub fn top_user_corrections(
        &self,
        window_days: i64,
    ) -> Result<Vec<CorrectionCluster>, StoreError> {
        let now = now_ms();
        let since = if window_days > 0 {
            Some(now - window_days * 24_i64 * 3600 * 1000)
        } else {
            None
        };
        let sessions = self.list_all_sessions(since, false)?;
        let mut buckets: HashMap<&'static str, (usize, String, String)> = HashMap::new();

        for s in sessions
            .iter()
            .filter(|s| {
                is_interactive_session(s)
                    && matches!(effective_verdict_label(s), "failed" | "recovered")
            })
            .take(100)
        {
            let clean_goal = clean_display_text(&s.clean_goal, 140);
            let mut quote: Option<String> = None;
            if let Ok(evs) = self.extract_session_turning_events(&s.session_id) {
                if let Some(tp) = evs.iter().find(|e| {
                    e.kind == "user" && e.role_hint == "turning_point" && !is_noisy_quote(&e.text)
                }) {
                    if let Some(q) = clean_natural_quote(&tp.text, 72) {
                        if !is_quote_echoing_goal(&q, &clean_goal) {
                            quote = Some(q);
                        }
                    }
                }
            }
            if quote.is_none() {
                if let Some(d) = &s.digest {
                    if !d.key_turning_point.trim().is_empty() {
                        if let Some(q) = clean_natural_quote(&d.key_turning_point, 72) {
                            if !is_quote_echoing_goal(&q, &clean_goal) {
                                quote = Some(q);
                            }
                        }
                    }
                }
            }
            let Some(q) = quote else {
                continue;
            };
            let theme = classify_correction_theme(&q);
            let entry = buckets
                .entry(theme)
                .or_insert_with(|| (0, q.clone(), s.session_id.clone()));
            entry.0 += 1;
        }

        let mut list: Vec<CorrectionCluster> = buckets
            .into_iter()
            .map(
                |(label, (count, sample_quote, session_id))| CorrectionCluster {
                    label: label.to_string(),
                    count,
                    sample_quote,
                    session_id,
                },
            )
            .collect();
        list.sort_by_key(|a| std::cmp::Reverse(a.count));
        list.truncate(3);
        Ok(list)
    }

    /// Synthesize a resident cross-project profile strictly <= 300 tokens for `CLAUDE.md` / `AGENTS.md`.
    pub fn build_resident_profile(
        &self,
        confirmed_or_proven: &[PlaybookCard],
        top_corrections: &[CorrectionCluster],
    ) -> ResidentProfileBlock {
        let mut bullets: Vec<String> = Vec::new();
        let mut seen = HashSet::new();

        // 1. Promote proven cards first, then confirmed cards
        let mut ranked: Vec<&PlaybookCard> = confirmed_or_proven.iter().collect();
        ranked.sort_by(|a, b| {
            let ap = a.status == PlaybookStatus::Proven;
            let bp = b.status == PlaybookStatus::Proven;
            bp.cmp(&ap)
                .then_with(|| b.no_rework_count.cmp(&a.no_rework_count))
                .then_with(|| b.updated_at_ms.cmp(&a.updated_at_ms))
        });

        for card in ranked.iter().take(5) {
            let line = format!(
                "{}：{}",
                clamp_chars(&card.body.title, 18),
                clamp_chars(&card.body.do_this, 44)
            );
            if seen.insert(line.clone()) {
                bullets.push(line);
            }
        }

        // 2. Fold top recurring user corrections as guardrails
        for corr in top_corrections.iter().take(3) {
            let rule = match corr.label.as_str() {
                "没验证就说修好了" => {
                    "汇报完成前必须运行真实构建、测试或命令验证，不凭推断收口"
                }
                "改动超出约定范围" => "严守约定的目标文件与边界，不顺手混入无关重构",
                "界面遮挡或布局跑偏" => {
                    "改完页面必须核对真实渲染视口与遮挡，不凭代码猜测排版"
                }
                "数据源或接口口径用错" => {
                    "改动前先只读核实真实表结构、文件路径与前后端字段契约"
                }
                "遇报错未查根因直接盲改" => {
                    "同一报错重试 2 次无效立刻停手，改用只读诊断重查前提"
                }
                _ => "动手前先用 2 句话确认范围、禁区与验收标准再改代码",
            };
            if seen.insert(rule.to_string()) {
                bullets.push(rule.to_string());
            }
        }

        if bullets.is_empty() {
            bullets.push("动手前先确认目标文件、改动禁区与验收命令，基于真实运行结果汇报。".into());
            bullets.push("同一错误连试 2 次无效立刻停手，切回只读排查根因。".into());
        }

        // Enforce strict <= 300 token budget
        let mut kept: Vec<String> = Vec::new();
        let header = "## Trace Valley 协作偏好与硬边界\n";
        for b in bullets {
            let mut cand = kept.clone();
            cand.push(b.clone());
            let md = format!(
                "{}{}",
                header,
                cand.iter()
                    .map(|x| format!("- {}", x))
                    .collect::<Vec<_>>()
                    .join("\n")
            );
            if estimate_tokens(&md) <= 290 {
                kept.push(b);
            } else {
                break;
            }
        }

        let markdown = format!(
            "{}{}",
            header,
            kept.iter()
                .map(|x| format!("- {}", x))
                .collect::<Vec<_>>()
                .join("\n")
        );
        let token_estimate = estimate_tokens(&markdown);
        ResidentProfileBlock {
            markdown,
            token_estimate,
            token_budget: 300,
            bullets: kept,
        }
    }

    /// Powers `GET /api/memory/overview` (`记忆` tab: 5-stage funnel, weekly telemetry,
    /// top 3 user corrections, best/riskiest task type, agent performance, <=300 token resident profile).
    pub fn memory_overview(
        &self,
        window_days: i64,
        deployment: DeploymentStatus,
    ) -> Result<MemoryOverview, StoreError> {
        let win = if window_days <= 0 {
            DEFAULT_WINDOW_DAYS
        } else {
            window_days
        };
        let now = now_ms();
        let since = Some(now - win * 24_i64 * 3600 * 1000);

        let active_cards = self.list_playbooks(&["local".into()], None, 200)?;
        let retired_cards =
            self.list_playbooks(&["local".into()], Some(PlaybookStatus::Archived), 200)?;

        let candidate_cnt = active_cards
            .iter()
            .filter(|c| c.status == PlaybookStatus::Candidate)
            .count();
        let confirmed_cnt = active_cards
            .iter()
            .filter(|c| c.status == PlaybookStatus::Confirmed)
            .count();
        let proven_cnt = active_cards
            .iter()
            .filter(|c| c.status == PlaybookStatus::Proven)
            .count();

        let deployed_shadow: usize = self
            .conn_ref()
            .query_row(
                "SELECT COUNT(DISTINCT card_id) FROM recall_outcomes WHERE mode = 'shadow'",
                [],
                |r| r.get::<_, i64>(0),
            )
            .unwrap_or(0)
            .max(0) as usize;
        let deployed_active: usize = self
            .conn_ref()
            .query_row(
                "SELECT COUNT(DISTINCT card_id) FROM recall_outcomes WHERE mode = 'on'",
                [],
                |r| r.get::<_, i64>(0),
            )
            .unwrap_or(0)
            .max(0) as usize;

        let week_stats = self.recall_stats_summary()?;
        let top_corrections = self.top_user_corrections(win)?;

        let tax_rows = self.list_role_taxonomy()?;
        let sessions = self.list_all_sessions(since, false)?;
        let mut by_role: HashMap<String, (usize, usize)> = HashMap::new();
        let mut by_agent: HashMap<String, (usize, usize)> = HashMap::new();

        for s in &sessions {
            if !is_interactive_session(s) {
                continue;
            }
            let v = effective_verdict_label(s);
            if v == "unknown" {
                continue;
            }
            let is_ok = matches!(v, "smooth" | "recovered");
            let role_id = Self::effective_role_id_for_session(s, &tax_rows);
            let re = by_role.entry(role_id).or_insert((0, 0));
            re.1 += 1;
            if is_ok {
                re.0 += 1;
            }

            let ae = by_agent.entry(s.agent_id.clone()).or_insert((0, 0));
            ae.1 += 1;
            if is_ok {
                ae.0 += 1;
            }
        }

        let mut role_perfs: Vec<TaskTypePerf> = by_role
            .into_iter()
            .filter(|(rid, (_, judged))| rid != "general" && *judged >= 3)
            .map(|(role_id, (ok, judged))| {
                let (label, _, _) = self.resolve_role_meta(&role_id);
                let pct = ((ok as f64 / judged as f64) * 100.0).round() as u8;
                TaskTypePerf {
                    role_id,
                    label,
                    success_rate_pct: pct,
                    judged_count: judged,
                }
            })
            .collect();
        role_perfs.sort_by_key(|a| std::cmp::Reverse(a.success_rate_pct));
        let best_task_type = role_perfs.first().cloned();
        let riskiest_task_type = if role_perfs.len() >= 2 {
            role_perfs.last().cloned()
        } else {
            None
        };

        let mut agent_performance: Vec<AgentPerfItem> = by_agent
            .into_iter()
            .map(|(agent_id, (ok, judged))| {
                let sufficient = judged >= 5;
                let pct = if sufficient {
                    Some(((ok as f64 / judged as f64) * 100.0).round() as u8)
                } else {
                    None
                };
                AgentPerfItem {
                    label: agent_display_label(&agent_id).to_string(),
                    agent_id,
                    success_rate_pct: pct,
                    judged_count: judged,
                    sample_sufficient: sufficient,
                }
            })
            .collect();
        agent_performance.sort_by_key(|a| std::cmp::Reverse(a.judged_count));

        let confirmed_or_proven: Vec<PlaybookCard> = active_cards
            .iter()
            .filter(|c| matches!(c.status, PlaybookStatus::Confirmed | PlaybookStatus::Proven))
            .cloned()
            .collect();
        let profile = self.build_resident_profile(&confirmed_or_proven, &top_corrections);
        let bundled = self.bundle_cards(active_cards)?;

        Ok(MemoryOverview {
            window_days: win,
            funnel: MemoryFunnel {
                candidate: candidate_cnt,
                confirmed: confirmed_cnt,
                deployed_shadow,
                deployed_active,
                proven: proven_cnt,
                retired: retired_cards.len(),
            },
            week_stats,
            top_corrections,
            best_task_type,
            riskiest_task_type,
            agent_performance,
            profile,
            deployment,
            cards: bundled,
        })
    }
}
