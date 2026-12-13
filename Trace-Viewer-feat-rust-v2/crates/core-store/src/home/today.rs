use std::collections::{HashMap, HashSet};

use core_model::{now_ms, PlaybookCard, PlaybookStatus, SessionRecord};
use serde::{Deserialize, Serialize};

use crate::analytics::{
    AutoOnlyFolderRow, BaselineCheckup, ContrastReviewPair, FolderTraceRow, PresenceSummary,
};
use crate::db::{Store, StoreError};
use crate::tasks::{
    derive_task_folder, effective_verdict_label, TaskGroupSummary, DEFAULT_WINDOW_DAYS,
};

use super::{agent_display_label, BundledPlaybookCard};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WeeklyHarvestSummary {
    pub hits_7d: i64,
    pub shadow_hits_7d: i64,
    pub active_hits_7d: i64,
    pub saved_7d: i64,
    pub false_triggers_7d: i64,
    pub proven_cards: usize,
    pub reviewed_today: usize,
    pub review_xp_today: i64,
    pub review_xp_daily_cap: i64,
    pub outcome_xp: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DetectedAgentItem {
    pub agent_id: String,
    pub label: String,
    pub sessions: usize,
    pub detected: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NoiseFunnelStats {
    pub total_sessions: usize,
    pub interactive_sessions: usize,
    pub automated_or_subagent: usize,
    pub noise_sessions: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FocusAreaItem {
    pub role_id: String,
    pub title: String,
    pub subtitle: String,
    pub session_count: usize,
    pub share_pct: u8,
    #[serde(default)]
    pub you_hours: f64,
    #[serde(default)]
    pub agent_ids: Vec<String>,
    pub success_rate_pct: Option<u8>,
    pub judged_count: usize,
    pub top_folders: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top_task: Option<String>,
    #[serde(default)]
    pub last_ms: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TodayRefreshMeta {
    pub numbers_at_ms: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prev_numbers_at_ms: Option<i64>,
    pub interval_mins: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
    pub since_prev_sessions: usize,
    pub since_prev_memory_updates: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TodayAiSettingsMeta {
    pub auto: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    pub daily_cap: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paused_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TodaySummary {
    pub window_days: i64,
    pub pending_review_count: usize,
    pub pending_cards: Vec<BundledPlaybookCard>,
    pub weekly_harvest: WeeklyHarvestSummary,
    pub detected_agents: Vec<DetectedAgentItem>,
    pub noise_funnel: NoiseFunnelStats,
    /// Pillar 1: Focus Areas ranked by real 10-min presence bins (SPEC §3.4)
    pub focus_areas: Vec<FocusAreaItem>,
    /// Pillar 2: 4-week personal baseline Agent checkup & Simpson-safe detectors (SPEC §3.5–3.6)
    pub baseline_checkup: BaselineCheckup,
    /// Pillar 3: AI-organized semantic task cards
    pub ai_task_cards: Vec<TaskGroupSummary>,
    /// Pillar 4: Active learned memories (proven + confirmed)
    pub learned_memories: Vec<BundledPlaybookCard>,
    /// Pillar 5: Exact Agent directory trace rows (no worktree merging) + auto-only directories
    pub folder_traces_detailed: Vec<FolderTraceRow>,
    #[serde(default)]
    pub auto_only_folders: Vec<AutoOnlyFolderRow>,
    /// Real refresh timestamp & error transparency (SPEC §5.3, §9 #8–#9 — never faked as `now`)
    pub overview_updated_at_ms: i64,
    pub refresh_interval_mins: i64,
    pub refresh: TodayRefreshMeta,
    pub ai: TodayAiSettingsMeta,
    /// Real presence time ("你在场 / AI 在跑" 10-min bins), 7-day bar chart, First-3 & transparency notes
    pub presence: PresenceSummary,
    /// Featured contrasting bumpy vs smooth session pair for instant trajectory strip review
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub featured_contrast: Option<ContrastReviewPair>,
    /// Count of archived memory cards (for the 4-box memory funnel)
    #[serde(default)]
    pub archived_cards_count: usize,
}

impl Store {
    /// Powers `GET /api/today` (`今天`牧场周报: single-truth metrics from `analytics.rs` + semantic task ledger + memory harvest).
    pub fn today_summary(&self, window_days: i64) -> Result<TodaySummary, StoreError> {
        let win = if window_days <= 0 {
            DEFAULT_WINDOW_DAYS
        } else {
            window_days
        };
        let now = now_ms();
        let today_start = now - 24_i64 * 3600 * 1000;

        let all_sessions = self.list_all_sessions(None, true)?;
        let mut total_sessions = 0usize;
        let mut interactive_all = 0usize;
        let mut auto_or_sub = 0usize;
        let mut noise_all = 0usize;
        let mut agent_counts: HashMap<String, usize> = HashMap::new();

        for s in &all_sessions {
            total_sessions += 1;
            *agent_counts.entry(s.agent_id.clone()).or_insert(0) += 1;
            if s.is_subagent || s.session_kind == "subagent" || s.session_kind == "automated" {
                auto_or_sub += 1;
            } else if s.session_kind == "noise" || s.turn_count <= 0 {
                noise_all += 1;
            } else {
                interactive_all += 1;
            }
        }

        let all_cards = self.list_playbooks(&["local".into()], None, 200)?;
        let candidate_cards_raw: Vec<PlaybookCard> = all_cards
            .iter()
            .filter(|c| c.status == PlaybookStatus::Candidate)
            .cloned()
            .collect();
        let proven_cards = all_cards
            .iter()
            .filter(|c| c.status == PlaybookStatus::Proven)
            .count();

        let recall_stats = self.recall_stats_summary()?;
        let total_saved_all: i64 = self.conn_ref().query_row(
            "SELECT COUNT(*) FROM recall_outcomes WHERE outcome = 'no_rework'",
            [],
            |r| r.get(0),
        )?;
        let reviewed_today: usize = self
            .conn_ref()
            .query_row(
                "SELECT COUNT(*) FROM scores WHERE source = 'local_human' AND created_at_ms >= ?1",
                [today_start],
                |r| r.get::<_, i64>(0),
            )
            .unwrap_or(0)
            .max(0) as usize;
        let review_xp_daily_cap = 30_i64;
        let review_xp_today = ((reviewed_today as i64) * 5).min(review_xp_daily_cap);
        // Outcome-based XP ONLY: proven cards (+50), real verified saves (+20), capped daily review (+5, max 30)
        let outcome_xp = (proven_cards as i64) * 50 + total_saved_all * 20 + review_xp_today;

        let mut detected_agents: Vec<DetectedAgentItem> = [
            "claude-code",
            "codex",
            "cursor",
            "antigravity",
            "grok",
            "opencode",
        ]
        .iter()
        .map(|aid| {
            let cnt = agent_counts.get(*aid).copied().unwrap_or(0);
            DetectedAgentItem {
                agent_id: (*aid).to_string(),
                label: agent_display_label(aid).to_string(),
                sessions: cnt,
                detected: cnt > 0,
            }
        })
        .collect();
        detected_agents.sort_by_key(|a| std::cmp::Reverse(a.sessions));

        // ---- Single-Truth Window Analytics (`analytics.rs`) ----
        let tax_rows = self.list_role_taxonomy()?;
        let analytics = self.compute_window_analytics(win, &all_sessions, &tax_rows)?;
        let archived_cards_count = self
            .list_playbooks(&["local".into()], Some(PlaybookStatus::Archived), 200)
            .map(|v| v.len())
            .unwrap_or(0);

        // Pillar 3: AI-organized semantic task cards (loaded before focus areas so each domain can show top_task)
        let ai_task_cards = self.list_ai_task_groups_windowed(None, win, 12)?;

        let curr_interactive_sessions: Vec<&SessionRecord> = all_sessions
            .iter()
            .filter(|s| analytics.active_session_ids.contains(&s.session_id))
            .collect();

        let pending_review_count = if !ai_task_cards.is_empty() {
            ai_task_cards
                .iter()
                .filter(|t| t.failed_count > 0 || t.recovered_count > 0)
                .take(4)
                .count()
        } else {
            let mut bumpy_folders: HashSet<String> = HashSet::new();
            for s in &curr_interactive_sessions {
                if matches!(effective_verdict_label(s), "failed" | "recovered") {
                    let (tid, _, _) = derive_task_folder(s);
                    bumpy_folders.insert(tid);
                    if bumpy_folders.len() >= 4 {
                        break;
                    }
                }
            }
            bumpy_folders.len()
        };

        // ---- Pillar 1: Focus Areas (ranked strictly by 10-min presence bins, SPEC §3.4) ----
        struct RoleAgg {
            sessions: usize,
            ok: usize,
            fail: usize,
            folders: HashMap<String, usize>,
            agents: Vec<String>,
            last_ms: i64,
        }
        let mut role_aggs: HashMap<String, RoleAgg> = HashMap::new();
        for s in &curr_interactive_sessions {
            let rid = Self::effective_role_id_for_session(s, &tax_rows);
            let entry = role_aggs.entry(rid).or_insert_with(|| RoleAgg {
                sessions: 0,
                ok: 0,
                fail: 0,
                folders: HashMap::new(),
                agents: Vec::new(),
                last_ms: 0,
            });
            entry.sessions += 1;
            if s.ended_at_ms > entry.last_ms {
                entry.last_ms = s.ended_at_ms;
            }
            if !entry.agents.contains(&s.agent_id) {
                entry.agents.push(s.agent_id.clone());
            }
            match effective_verdict_label(s) {
                "smooth" | "recovered" => entry.ok += 1,
                "failed" => entry.fail += 1,
                _ => {}
            }
            let (_, fname, fpath) = derive_task_folder(s);
            if fpath.is_some() && !fname.is_empty() {
                *entry.folders.entry(fname).or_insert(0) += 1;
            }
        }
        let total_focus_sessions = curr_interactive_sessions.len().max(1);
        let total_focus_bins: usize = role_aggs
            .keys()
            .filter(|rid| rid.as_str() != "general")
            .map(|rid| analytics.role_you_bins.get(rid).copied().unwrap_or(0))
            .sum();
        let mut focus_areas: Vec<FocusAreaItem> = role_aggs
            .into_iter()
            .filter(|(rid, agg)| agg.sessions > 0 && rid != "general")
            .map(|(rid, mut agg)| {
                let (title, subtitle, _) = self.resolve_role_meta(&rid);
                let judged = agg.ok + agg.fail;
                let rate = if judged > 0 {
                    Some(((agg.ok as f64 / judged as f64) * 100.0).round() as u8)
                } else {
                    None
                };
                let you_bins = analytics.role_you_bins.get(&rid).copied().unwrap_or(0);
                let you_h = analytics.role_you_hours.get(&rid).copied().unwrap_or(0.0);
                let share_pct = if total_focus_bins > 0 {
                    ((you_bins as f64 / total_focus_bins as f64) * 100.0)
                        .round()
                        .min(100.0) as u8
                } else {
                    ((agg.sessions as f64 / total_focus_sessions as f64) * 100.0)
                        .round()
                        .min(100.0) as u8
                };
                agg.agents.sort();
                let mut fvec: Vec<(String, usize)> = agg.folders.into_iter().collect();
                fvec.sort_by_key(|a| std::cmp::Reverse(a.1));
                let top_task = ai_task_cards
                    .iter()
                    .find(|c| c.role_id == rid)
                    .map(|c| c.task_name.clone());
                FocusAreaItem {
                    role_id: rid,
                    title,
                    subtitle,
                    session_count: agg.sessions,
                    share_pct,
                    you_hours: you_h,
                    agent_ids: agg.agents,
                    success_rate_pct: rate,
                    judged_count: judged,
                    top_folders: fvec.into_iter().take(2).map(|(f, _)| f).collect(),
                    top_task,
                    last_ms: agg.last_ms,
                }
            })
            .collect();
        focus_areas.sort_by(|a, b| {
            b.you_hours
                .total_cmp(&a.you_hours)
                .then_with(|| b.session_count.cmp(&a.session_count))
        });
        focus_areas.truncate(6);

        // ---- Pillar 4: Active learned memories (Proven first, then Confirmed) ----
        let mut active_memories_raw: Vec<PlaybookCard> = all_cards
            .iter()
            .filter(|c| matches!(c.status, PlaybookStatus::Proven | PlaybookStatus::Confirmed))
            .cloned()
            .collect();
        active_memories_raw.sort_by(|a, b| {
            let rank = |s: PlaybookStatus| match s {
                PlaybookStatus::Proven => 0,
                PlaybookStatus::Confirmed => 1,
                _ => 2,
            };
            rank(a.status)
                .cmp(&rank(b.status))
                .then_with(|| b.updated_at_ms.cmp(&a.updated_at_ms))
        });
        let learned_memories =
            self.bundle_cards(active_memories_raw.into_iter().take(6).collect())?;

        // ---- Real refresh metadata (SPEC §5.3, §9 #8-#9: NEVER fake with `.max(now)`) ----
        let numbers_at_ms = self
            .get_meta("overview_refreshed_at_ms")
            .ok()
            .flatten()
            .and_then(|s| s.parse::<i64>().ok())
            .filter(|&v| v > 0)
            .unwrap_or(analytics.presence.notes.data_through_ms);
        let prev_numbers_at_ms = self
            .get_meta("overview_prev_refreshed_at_ms")
            .ok()
            .flatten()
            .and_then(|s| s.parse::<i64>().ok())
            .filter(|&v| v > 0);
        let refresh_last_error = self.last_numbers_refresh_error().ok().flatten();
        let since_cutoff = prev_numbers_at_ms.unwrap_or_else(|| now - 30 * 60 * 1000);
        let since_prev_sessions = analytics
            .session_window_stats
            .values()
            .filter(|st| st.last_event_ms >= since_cutoff)
            .count();
        let since_prev_memory_updates = all_cards
            .iter()
            .filter(|c| c.updated_at_ms >= since_cutoff)
            .count();

        let ai_auto = self
            .get_meta("overview_ai_auto")
            .ok()
            .flatten()
            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            .unwrap_or(false);
        let ai_provider = self
            .get_meta("overview_ai_provider")
            .ok()
            .flatten()
            .filter(|s| !s.is_empty());
        let ai_daily_cap = self
            .get_meta("overview_ai_daily_cap")
            .ok()
            .flatten()
            .and_then(|s| s.parse::<i64>().ok())
            .unwrap_or(8);
        let ai_paused_reason = self
            .get_meta("overview_ai_paused_reason")
            .ok()
            .flatten()
            .filter(|s| !s.is_empty());

        Ok(TodaySummary {
            window_days: win,
            pending_review_count,
            pending_cards: self.bundle_cards(candidate_cards_raw.into_iter().take(5).collect())?,
            weekly_harvest: WeeklyHarvestSummary {
                hits_7d: recall_stats.hits_7d,
                shadow_hits_7d: recall_stats.shadow_hits_7d,
                active_hits_7d: recall_stats.active_hits_7d,
                saved_7d: recall_stats.saved_7d,
                false_triggers_7d: recall_stats.false_triggers_7d,
                proven_cards,
                reviewed_today,
                review_xp_today,
                review_xp_daily_cap,
                outcome_xp,
            },
            detected_agents,
            noise_funnel: NoiseFunnelStats {
                total_sessions,
                interactive_sessions: interactive_all,
                automated_or_subagent: auto_or_sub,
                noise_sessions: noise_all,
            },
            focus_areas,
            baseline_checkup: analytics.baseline,
            ai_task_cards,
            learned_memories,
            folder_traces_detailed: analytics.folder_rows,
            auto_only_folders: analytics.auto_only_folders,
            overview_updated_at_ms: numbers_at_ms,
            refresh_interval_mins: 30,
            refresh: TodayRefreshMeta {
                numbers_at_ms,
                prev_numbers_at_ms,
                interval_mins: 30,
                last_error: refresh_last_error,
                since_prev_sessions,
                since_prev_memory_updates,
            },
            ai: TodayAiSettingsMeta {
                auto: ai_auto,
                provider: ai_provider,
                daily_cap: ai_daily_cap,
                paused_reason: ai_paused_reason,
            },
            presence: analytics.presence,
            featured_contrast: analytics.featured_contrast,
            archived_cards_count,
        })
    }
}
