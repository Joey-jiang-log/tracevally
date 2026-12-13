use serde::{Deserialize, Serialize};

pub mod board;
pub mod skill;
pub mod store;
pub mod text;

pub use board::BOARD_DAYS;
pub use skill::{build_evidence_offline_review, build_skill_package_from_cards};
pub use text::{
    clamp_chars, classify_execution_mode, clean_display_text, clean_natural_quote,
    derive_task_folder, effective_verdict_label, effective_verdict_source, factual_verdict_reason,
    is_interactive_session, is_noisy_quote, is_quote_echoing_goal, is_valid_skill_slug,
    normalize_skill_slug,
};

pub const DEFAULT_WINDOW_DAYS: i64 = 30;
pub const EVIDENCE_JUDGE_VERSION: &str = "trace-valley-evidence-v2";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubtaskExecutionMode {
    OneShot,
    MultiTurnSmooth,
    HumanIterated,
    ErrorRecovered,
    Unresolved,
}

impl SubtaskExecutionMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::OneShot => "one_shot",
            Self::MultiTurnSmooth => "multi_turn_smooth",
            Self::HumanIterated => "human_iterated",
            Self::ErrorRecovered => "error_recovered",
            Self::Unresolved => "unresolved",
        }
    }

    pub fn zh_label(&self, turns: i64, corrections: i64) -> String {
        match self {
            Self::OneShot => {
                if turns <= 0 {
                    "空记录 / 无有效对话".into()
                } else {
                    "一次完成".into()
                }
            }
            Self::MultiTurnSmooth => format!("多轮顺畅（{} 轮）", turns.max(2)),
            Self::HumanIterated => {
                if corrections > 0 {
                    format!("纠偏迭代（{} 轮 / {} 次纠正）", turns.max(2), corrections)
                } else {
                    format!("多轮迭代（{} 轮）", turns.max(2))
                }
            }
            Self::ErrorRecovered => "遇错后恢复".into(),
            Self::Unresolved => "未闭环 / 翻车".into(),
        }
    }
}

pub(super) fn default_success_label() -> String {
    "成功(顺+救)".into()
}

pub(super) fn default_failed_label() -> String {
    "翻车".into()
}

/// 0-token objective statistical comparison row (NO hardcoded causal claims).
/// Only emitted when BOTH `sample_smooth >= 5` and `sample_failed >= 5`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FeatureStatRow {
    pub feature: String,
    pub smooth_pct: u8,
    pub failed_pct: u8,
    pub sample_smooth: usize,
    pub sample_failed: usize,
    #[serde(default = "default_success_label")]
    pub success_label: String,
    #[serde(default = "default_failed_label")]
    pub failed_label: String,
}

/// Real representative session excerpt with verbatim event reference for the scorecard.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RepresentativeCase {
    pub session_id: String,
    pub short_id: String,
    pub agent_id: String,
    pub verdict_label: String,
    pub quote: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event_seq: Option<i64>,
}

/// Verified event citation inside an evidence-backed review or candidate card.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct EvidenceRef {
    pub session_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event_seq: Option<i64>,
    pub quote: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CitedPoint {
    pub text: String,
    #[serde(default)]
    pub refs: Vec<EvidenceRef>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EvidenceCandidateCard {
    pub title: String,
    pub when_to_use: String,
    pub do_this: String,
    pub avoid: String,
    pub dont_use_when: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workstream: Option<String>,
    #[serde(default)]
    pub evidence: Vec<EvidenceRef>,
}

/// Evidence-grounded task review (persisted in `task_review_cache` by `(task_id, input_hash)`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EvidenceTaskReview {
    pub task_id: String,
    pub task_name: String,
    pub provider: String,
    pub input_hash: String,
    #[serde(default)]
    pub cached: bool,
    /// Shown from the cache although its evidence changed since (a verdict changed, yours or the AI judge's).
    #[serde(default)]
    pub stale: bool,
    #[serde(default)]
    pub good_points: Vec<CitedPoint>,
    #[serde(default)]
    pub bad_points: Vec<CitedPoint>,
    #[serde(default)]
    pub human_takeaways: Vec<String>,
    #[serde(default)]
    pub human_prompt_upgrade: String,
    #[serde(default)]
    pub candidate_cards: Vec<EvidenceCandidateCard>,
    pub updated_at_ms: i64,
}

/// Compact turning-point event included in an LLM evidence packet.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EvidenceEventSample {
    pub event_id: String,
    pub event_seq: i64,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    pub is_error: bool,
    pub role_hint: String, // "goal" | "before_turn" | "turning_point" | "error" | "recovery"
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EvidencePacketSession {
    pub session_id: String,
    pub agent_id: String,
    pub verdict_label: String,
    pub verdict_source: String,
    pub goal: String,
    pub turn_count: i64,
    pub correction_count: i64,
    pub interrupt_count: i64,
    pub agent_error_count: i64,
    pub tool_error_count: i64,
    pub events: Vec<EvidenceEventSample>,
}

/// Local redacted evidence packet fed to one LLM review call (and hashed for cache).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EvidencePacket {
    pub task_id: String,
    pub task_name: String,
    pub role_id: String,
    pub role_title: String,
    pub window_days: i64,
    pub input_hash: String,
    pub feature_comparisons: Vec<FeatureStatRow>,
    pub sessions: Vec<EvidencePacketSession>,
}

/// On-demand <=500 token `SKILL.md` packaging result (only generated when user requests it).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillPackageOutput {
    pub skill_name: String,
    pub skill_markdown: String,
    pub ai_context_block: String,
    pub token_estimate: usize,
    pub token_limit: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recommended_project_dir: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubtaskItem {
    pub session_id: String,
    pub agent_id: String,
    pub goal: String,
    pub deliverable: String,
    pub artifacts_touched: Vec<String>,
    pub execution_mode: SubtaskExecutionMode,
    pub execution_label: String,
    pub outcome: String,
    // ---- Single-Truth 4-Class Fact Layer (replaces 0-100 friction score) ----
    pub session_kind: String,
    pub verdict_label: String, // "smooth" | "recovered" | "failed" | "unknown"
    pub verdict_source: String, // "rule" | "llm" | "human"
    pub verdict_confidence: f64,
    pub verdict_reason: String,
    pub active_duration_secs: i64,
    pub duration_secs: Option<i64>,
    pub real_input_tokens: i64,
    pub real_output_tokens: i64,
    pub real_cache_tokens: i64,
    pub token_source: String, // "usage" | "estimated" | "none"
    pub est_output_tokens: u64,
    pub turn_count: i64,
    #[serde(default)]
    pub queued_count: i64,
    pub user_interrupt_count: i64,
    pub agent_error_count: i64,
    pub tool_error_count: i64,
    pub error_count: i64,
    pub correction_count: i64,
    pub event_count: i64,
    pub triage_bucket: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turning_point_quote: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turning_point_event_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turning_point_event_seq: Option<i64>,
    pub started_at_ms: i64,
    pub ended_at_ms: i64,
}

/// What you set on a task card (`GET /api/board`, `POST /api/board/task`). Organizing never writes
/// it, and a card keeps its id across re-organizing, so the answers stay with the task.
/// Empty means not answered yet.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskSettings {
    pub task_id: String,
    /// 做到哪了：`starting` | `halfway` | `finishing` | `done`
    pub stage: String,
    /// 什么状态：`exploring` | `building` | `polishing` | `stuck`
    pub posture: String,
    /// 精力：`main` | `side` | `fridge`
    pub energy: String,
    /// The rule suggestions you last answered 「对，就这样」 to; the app asks again only when they change.
    pub ack_sig: String,
    pub updated_at_ms: i64,
}

/// The 任务 page board (`GET /api/board`): every AI task card with what you set on it and its last
/// `BOARD_DAYS` days, counted by the home's per-message pass (`analytics.rs`), so its numbers and
/// 你在场 agree with the farm and the home.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskBoard {
    pub now_ms: i64,
    /// Local `YYYY-MM-DD`.
    pub today: String,
    pub days: i64,
    /// When the cards were last organized, and by which provider.
    pub organized_at_ms: i64,
    pub organized_by: String,
    /// 你在场 in the last 7 local days across every interactive session, in minutes.
    pub you_week_min: i64,
    /// Sessions with your lines in the last `days` days that no card holds (they came after the
    /// last 整理), and your minutes in them in the last 7 days. Task numbers leave these out.
    pub loose_sessions: usize,
    pub loose_week_min: i64,
    pub tasks: Vec<BoardTask>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BoardTask {
    pub task_id: String,
    pub title: String,
    pub summary: String,
    pub latest_deliverable: String,
    /// The organizer's call: `active` | `done` | `blocked`.
    pub ai_status: String,
    pub provider: String,
    pub folders: Vec<String>,
    /// `(agent_id, sessions)`, most first.
    pub agents: Vec<(String, usize)>,
    pub settings: TaskSettings,
    pub you_week_min: i64,
    /// Whole days since the last day you said anything in it; `None` when it holds no session.
    pub idle_days: Option<i64>,
    /// Verdicts of its two most recently ended judged sessions, newest first.
    pub last_judged: Vec<String>,
    /// Days with your lines, oldest first.
    pub days: Vec<BoardDay>,
    pub review: Option<BoardReview>,
    /// Confirmed memory cards whose evidence is in this task's sessions: the 交接本's 经验.
    pub lessons: Vec<BoardLesson>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BoardDay {
    pub date: String,
    pub msgs: i64,
    pub queued: i64,
    pub corr: i64,
    pub intr: i64,
    pub you_min: i64,
    pub sessions: Vec<BoardDaySession>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BoardDaySession {
    pub session_id: String,
    pub agent_id: String,
    pub goal: String,
    pub msgs: i64,
    pub corr: i64,
    pub intr: i64,
    /// The Agent's last line in the session; only on the session's last day here.
    pub last_line: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BoardReview {
    pub updated_at_ms: i64,
    pub provider: String,
    pub takeaways: Vec<String>,
    pub prompt_upgrade: String,
    pub cards: Vec<BoardReviewCard>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BoardReviewCard {
    #[serde(flatten)]
    pub card: EvidenceCandidateCard,
    /// Status of the memory card saved from it (`candidate` | `confirmed` | `proven` |
    /// `archived`), empty when never saved: the 待你点头 deck asks only about those.
    pub saved: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BoardLesson {
    pub card_id: String,
    pub title: String,
    pub do_this: String,
    pub avoid: String,
    pub status: String,
}

pub const TASK_STAGES: [&str; 4] = ["starting", "halfway", "finishing", "done"];
pub const TASK_POSTURES: [&str; 4] = ["exploring", "building", "polishing", "stuck"];
pub const TASK_ENERGIES: [&str; 3] = ["main", "side", "fridge"];

/// Persisted Agent-organized semantic task card (single source of grouping;
/// all scorecard metrics are computed dynamically from the live `sessions` table).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiTaskCardRecord {
    pub card_id: String,
    pub title: String,
    pub summary: String,
    pub role_id: String,
    /// `"active"` | `"done"` | `"blocked"`
    pub status: String,
    pub source_folders: Vec<String>,
    pub session_ids: Vec<String>,
    pub latest_deliverable: String,
    pub provider: String,
    pub window_days: i64,
    pub sort_order: i64,
    pub updated_at_ms: i64,
}

/// The home farm: one plant per interactive session since `since_ms` (the last 30 days,
/// stretched back to the 1st of this month for the calendar). The page filters by window.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FarmBoard {
    pub now_ms: i64,
    pub since_ms: i64,
    /// Newest first.
    pub sessions: Vec<FarmSession>,
    /// Agent-organized task cards, in their list order.
    pub tasks: Vec<FarmTask>,
    /// When you judged a session yourself (on any page), oldest first: the calendar's stamps and the streak.
    pub harvested_at_ms: Vec<i64>,
}

/// A file an Agent wrote in a session, with the tool call that last wrote it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WrittenFile {
    pub path: String,
    pub event_id: String,
}

/// One session as the fast AI judge reads it: the lines you said (each citable by its `key`, e.g. `S3.2`),
/// the Agent's last words and the counts.
#[derive(Debug, Clone, Serialize)]
pub struct JudgeDigest {
    /// `S1`, `S2`, … in the order asked.
    pub key: String,
    #[serde(skip)]
    pub session_id: String,
    pub agent: String,
    pub folder: String,
    pub said: i64,
    pub corrections: i64,
    pub interrupts: i64,
    pub minutes: i64,
    pub lines: Vec<JudgeLine>,
    pub agent_last: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct JudgeLine {
    pub key: String,
    /// 开场 / 首次纠偏 / 中途插话 / 收口 / 最后一句 …
    pub kind: String,
    pub text: String,
    #[serde(skip)]
    pub event_id: String,
}

/// The AI's call on one session, checked against the digest it read: the quote is your line, verbatim.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AiVerdict {
    pub session_id: String,
    /// `smooth` | `recovered` | `ongoing` | `failed` | `unknown`
    pub label: String,
    /// 0–100: how much of what you asked for got done, and how well.
    pub score: i64,
    pub reason: String,
    pub quote: String,
    pub event_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FarmSession {
    pub session_id: String,
    pub agent_id: String,
    pub ended_at_ms: i64,
    pub active_secs: i64,
    pub turns: i64,
    pub queued: i64,
    pub interrupts: i64,
    pub corrections: i64,
    /// Input + output; cache reads are not counted.
    pub tokens: i64,
    pub goal: String,
    /// The Agent's last meaningful line; empty when it never said one.
    pub deliverable: String,
    pub folder_id: String,
    pub folder_name: String,
    /// The first task card (in list order) that lists this session.
    pub task_id: Option<String>,
    /// `smooth` | `recovered` | `ongoing` | `failed` | `unknown`
    pub verdict: String,
    /// `rule` | `llm` | `human`
    pub verdict_source: String,
    /// Why it was called so, in a few words: the rule's facts, or the AI's own reason.
    pub verdict_reason: String,
    /// The AI judge's score (0–100) and the line of yours it rested on; only when the AI made the call.
    pub ai_score: Option<i64>,
    pub ai_quote: String,
    pub ai_event: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FarmTask {
    pub task_id: String,
    pub title: String,
    pub summary: String,
    /// Who wrote `summary`: `codex_cli` / `gemini_cli` are models; `offline_heuristic` / `instant_rule` are rules.
    pub provider: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskGroupSummary {
    pub task_id: String,
    pub task_name: String,
    pub folder_path: Option<String>,
    pub is_folderless: bool,
    pub role_id: String,
    pub role_title: String,
    pub window_days: i64,
    pub task_summary: String,
    pub latest_deliverable: String,
    pub key_artifacts: Vec<String>,
    // ---- Single-Truth Interactive Counts & 4-Class Verdicts ----
    pub interactive_count: usize,
    pub excluded_non_interactive_count: usize,
    pub subtask_count: usize,
    pub high_value_subtasks: usize,
    pub smooth_count: usize,
    pub recovered_count: usize,
    pub failed_count: usize,
    pub unknown_count: usize,
    pub judged_count: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub success_rate_pct: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub success_ci_low_pct: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub success_ci_high_pct: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prev_window_delta_pct: Option<i16>,
    // ---- Median / P90 / Totals (real usage tokens & active duration) ----
    pub turns_median: f64,
    pub turns_p90: f64,
    pub total_turns: i64,
    #[serde(default)]
    pub total_queued: i64,
    pub active_secs_median: i64,
    pub active_secs_p90: i64,
    pub active_secs_total: i64,
    pub output_tokens_median: u64,
    pub output_tokens_p90: u64,
    pub output_tokens_total: u64,
    pub input_tokens_total: u64,
    pub cache_tokens_total: u64,
    pub token_source: String, // "usage" | "mixed" | "estimated" | "none"
    pub total_errors: i64,
    pub total_agent_errors: i64,
    pub total_tool_errors: i64,
    pub total_corrections: i64,
    pub total_interrupts: i64,
    pub agent_mix: Vec<(String, usize)>,
    pub latest_ts_ms: i64,
    /// True when this task group is an Agent-organized semantic task card (`ai-card:*`).
    #[serde(default)]
    pub is_ai_card: bool,
    /// Semantic status from Agent organization (`"active"` | `"done"` | `"blocked"` | `""`).
    #[serde(default)]
    pub card_status: String,
    /// Folders whose sessions contribute to this semantic card.
    #[serde(default)]
    pub source_folders: Vec<String>,
    /// Model/provider that produced this semantic card.
    #[serde(default)]
    pub card_provider: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskGroupDetail {
    pub window_days: i64,
    pub summary: TaskGroupSummary,
    pub feature_comparisons: Vec<FeatureStatRow>,
    pub representative_sessions: Vec<RepresentativeCase>,
    pub subtasks: Vec<SubtaskItem>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cached_review: Option<EvidenceTaskReview>,
    pub review_input_hash: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contrast_pair: Option<crate::analytics::ContrastReviewPair>,
}

// ============================================================================

#[cfg(test)]
mod tests {
    use super::skill::compute_feature_comparisons;
    use super::*;
    use crate::db::Store;
    use core_model::{now_ms, EventKind, SessionOutcome, SessionRecord, TriageBucket};
    use core_model::{EventCore, PayloadPointer, PlaybookBody, PlaybookCard};
    use std::collections::HashMap;

    #[test]
    fn skill_slug_validation_and_normalization_are_strict() {
        assert!(is_valid_skill_slug("trace-viewer-v2"));
        assert!(is_valid_skill_slug("a1"));
        assert!(!is_valid_skill_slug(""));
        assert!(!is_valid_skill_slug("-leading"));
        assert!(!is_valid_skill_slug("trailing-"));
        assert!(!is_valid_skill_slug("../etc/passwd"));
        assert!(!is_valid_skill_slug("foo/bar"));
        assert!(!is_valid_skill_slug("Foo-Bar"));
        assert!(!is_valid_skill_slug("a.b"));
        assert!(!is_valid_skill_slug("has space"));

        assert_eq!(
            normalize_skill_slug("Trace_Viewer v2!!!", None),
            "trace-viewer-v2"
        );
        assert_eq!(
            normalize_skill_slug("个股研究员 · 无项目目录", Some("equity-research-workflow")),
            "equity-research-workflow"
        );
    }

    #[test]
    fn single_truth_list_equals_detail_equals_verdict_chips_and_excludes_non_interactive() {
        let mut store = Store::open_in_memory().unwrap();
        let now = now_ms();
        let mk = |id: &str,
                  dir: Option<&str>,
                  kind: &str,
                  turns: i64,
                  verdict: &str,
                  out_tok: i64,
                  active_s: i64| SessionRecord {
            session_id: id.into(),
            agent_id: "claude-code".into(),
            source_path: format!("/tmp/{}.jsonl", id),
            directory: dir.map(|d| d.to_string()),
            started_at_ms: now - 3_600_000,
            ended_at_ms: now - 1_800_000,
            event_count: 6,
            turn_count: turns,
            error_count: 0,
            user_correction_count: if verdict == "recovered" { 1 } else { 0 },
            is_subagent: kind == "subagent",
            triage_score: 0.8,
            triage_bucket: if kind == "noise" {
                TriageBucket::Noise
            } else {
                TriageBucket::HighValue
            },
            triage_reasons: vec![],
            cluster_id: Some("agent-engineering".into()),
            clean_goal: if turns > 0 {
                "修改 crates/core-store/src/tasks.rs 并运行单测".into()
            } else {
                String::new()
            },
            outcome: match verdict {
                "smooth" => SessionOutcome::Smooth,
                "recovered" => SessionOutcome::Recovered,
                "failed" => SessionOutcome::Unresolved,
                _ => SessionOutcome::Unknown,
            },
            digest: None,
            updated_at_ms: now,
            session_kind: kind.into(),
            real_input_tokens: out_tok * 2,
            real_output_tokens: out_tok,
            real_cache_tokens: out_tok * 4,
            token_source: "usage".into(),
            active_duration_secs: active_s,
            user_interrupt_count: 0,
            agent_error_count: if verdict == "failed" { 2 } else { 0 },
            tool_error_count: 0,
            verdict_label: verdict.into(),
            verdict_source: "rule".into(),
            verdict_confidence: 0.85,
            derive_version: 2,
            ..Default::default()
        };

        let sessions = vec![
            mk(
                "s1",
                Some("/tmp/proj-alpha"),
                "interactive",
                2,
                "smooth",
                12000,
                300,
            ),
            mk(
                "s2",
                Some("/tmp/proj-alpha"),
                "interactive",
                5,
                "recovered",
                28000,
                900,
            ),
            mk(
                "s3",
                Some("/tmp/proj-alpha"),
                "interactive",
                8,
                "failed",
                45000,
                1500,
            ),
            mk(
                "s4",
                Some("/tmp/proj-alpha"),
                "interactive",
                3,
                "unknown",
                8000,
                200,
            ),
            // Non-interactive & 0-turn noise MUST be excluded from scorecard & subtasks!
            mk(
                "s5-auto",
                Some("/tmp/proj-alpha"),
                "automated",
                1,
                "smooth",
                5000,
                60,
            ),
            mk(
                "s6-noise",
                Some("/tmp/proj-alpha"),
                "noise",
                0,
                "smooth",
                0,
                0,
            ),
            // Folderless task MUST sort after real project folder
            mk("s7-folderless", None, "interactive", 2, "smooth", 4000, 120),
        ];
        store.upsert_ingest_batch(&[], &sessions, &[], &[]).unwrap();

        let list = store.list_task_groups_windowed(None, 30, 50).unwrap();
        assert_eq!(list.len(), 2);
        // Foldered task comes first; folderless comes last
        assert!(!list[0].is_folderless);
        assert!(list[1].is_folderless);
        assert_eq!(list[0].task_id, "dir:/tmp/proj-alpha");

        let detail = store
            .task_report("dir:/tmp/proj-alpha", 30)
            .unwrap()
            .unwrap();
        let l = &list[0];
        let d = &detail.summary;

        // Strict invariant: list == detail == chips
        assert_eq!(l.interactive_count, d.interactive_count);
        assert_eq!(d.interactive_count, 4);
        assert_eq!(d.excluded_non_interactive_count, 2);
        assert_eq!(detail.subtasks.len(), d.interactive_count);

        let chip_smooth = detail
            .subtasks
            .iter()
            .filter(|x| x.verdict_label == "smooth")
            .count();
        let chip_rec = detail
            .subtasks
            .iter()
            .filter(|x| x.verdict_label == "recovered")
            .count();
        let chip_fail = detail
            .subtasks
            .iter()
            .filter(|x| x.verdict_label == "failed")
            .count();
        let chip_unk = detail
            .subtasks
            .iter()
            .filter(|x| x.verdict_label == "unknown")
            .count();

        assert_eq!(l.smooth_count, d.smooth_count);
        assert_eq!(d.smooth_count, chip_smooth);
        assert_eq!(l.recovered_count, d.recovered_count);
        assert_eq!(d.recovered_count, chip_rec);
        assert_eq!(l.failed_count, d.failed_count);
        assert_eq!(d.failed_count, chip_fail);
        assert_eq!(l.unknown_count, d.unknown_count);
        assert_eq!(d.unknown_count, chip_unk);
        assert_eq!(
            chip_smooth + chip_rec + chip_fail + chip_unk,
            detail.subtasks.len()
        );

        // Success rate = (smooth 1 + recovered 1) / judged 3 = 67%
        assert_eq!(d.judged_count, 3);
        assert_eq!(d.success_rate_pct, Some(67));
        assert!(d.success_ci_low_pct.unwrap() < 67);
        assert!(d.success_ci_high_pct.unwrap() > 67);
        assert_eq!(d.output_tokens_total, 12000 + 28000 + 45000 + 8000);
        assert_eq!(d.token_source, "usage");

        // The home farm plants exactly the task page's sessions, with the same verdicts.
        store
            .save_ai_task_cards(&mut [AiTaskCardRecord {
                card_id: "ai-card:alpha".into(),
                title: "Alpha".into(),
                summary: String::new(),
                role_id: String::new(),
                status: "active".into(),
                source_folders: vec![],
                session_ids: vec!["s2".into(), "s3".into(), "s5-auto".into()],
                latest_deliverable: "交了 alpha".into(),
                provider: "codex_cli".into(),
                window_days: 30,
                sort_order: 0,
                updated_at_ms: now,
            }])
            .unwrap();
        store.set_human_verdict("s4", "smooth", None).unwrap();
        let farm = store.farm_board().unwrap();
        let mut ids: Vec<&str> = farm
            .sessions
            .iter()
            .map(|x| x.session_id.as_str())
            .collect();
        ids.sort_unstable();
        assert_eq!(ids, ["s1", "s2", "s3", "s4", "s7-folderless"]);
        let in_alpha: Vec<&FarmSession> = farm
            .sessions
            .iter()
            .filter(|x| x.folder_id == "dir:/tmp/proj-alpha")
            .collect();
        assert_eq!(in_alpha.len(), d.interactive_count);
        let farm_failed = in_alpha.iter().filter(|x| x.verdict == "failed").count();
        assert_eq!(farm_failed, d.failed_count);
        let card_ids: Vec<&str> = farm
            .sessions
            .iter()
            .filter(|x| x.task_id.as_deref() == Some("ai-card:alpha"))
            .map(|x| x.session_id.as_str())
            .collect();
        assert_eq!(card_ids.len(), 2, "only the card's interactive sessions");
        assert_eq!(
            farm.tasks[0].summary, "交了 alpha",
            "an empty summary falls back to the deliverable"
        );
        let s4 = farm.sessions.iter().find(|x| x.session_id == "s4").unwrap();
        assert_eq!(
            (s4.verdict.as_str(), s4.verdict_source.as_str()),
            ("smooth", "human")
        );
        assert_eq!(farm.harvested_at_ms.len(), 1);
        assert_eq!(s4.tokens, 8000 * 3, "input + output, no cache");
    }

    #[test]
    fn skill_packager_stays_under_500_token_budget() {
        let card = PlaybookCard::new_local_candidate(
            PlaybookBody {
                title: "改 Rust 结构体先对齐单测".into(),
                when_to_use: "修改核心数据契约或 SQLite schema 时".into(),
                do_this: "先补 Default 与兼容迁移，再跑全量 cargo test --offline".into(),
                avoid: "不要在老库上直接假设新列已存在".into(),
                dont_use_when: "纯文档或文案修改".into(),
            },
            Some("agent-engineering".into()),
        );
        let pkg = build_skill_package_from_cards(
            "Trace-Viewer-v2",
            "agent-engineering",
            Some("/tmp/Trace-Viewer-v2".into()),
            &[card],
        );
        assert!(is_valid_skill_slug(&pkg.skill_name));
        assert!(
            pkg.token_estimate <= 500,
            "token_estimate={}",
            pkg.token_estimate
        );
        assert!(pkg.skill_markdown.starts_with("---\nname: "));
        assert!(pkg.ai_context_block.contains("<agent-playbook"));
    }

    #[test]
    fn written_paths_reads_each_agents_raw_records() {
        let claude = r#"{"message":{"content":[{"type":"tool_use","name":"Write","input":{"file_path":"/Users/a/x.py","content":"print(1)"}}]}}"#;
        let anti = r#"{"tool_calls":[{"name":"edit_file","args":{"Path":"\"/Users/a/style.css\"","Replacement":"\" x\""}}]}"#;
        let codex = r#"{"payload":{"name":"exec","input":"text(await tools.apply_patch(\"*** Begin Patch\n*** Add File: /Users/a/R.md\n+# hi\n*** Update File: /Users/a/app.js\n@@\"))"}}"#;
        assert_eq!(text::written_paths(claude), ["/Users/a/x.py"]);
        assert_eq!(text::written_paths(anti), ["/Users/a/style.css"]);
        assert_eq!(
            text::written_paths(codex),
            ["/Users/a/R.md", "/Users/a/app.js"]
        );
        assert!(text::written_paths(r#"{"file_path":"relative/x.py"}"#).is_empty());
    }

    #[test]
    fn evidence_packet_takes_your_verdicts_before_newer_rule_ones() {
        let mut store = Store::open_in_memory().unwrap();
        let now = now_ms();
        // Six 翻车 sessions, newest first; the packet holds five, and the oldest is the one you judged.
        let sessions: Vec<SessionRecord> = (0..6)
            .map(|i| SessionRecord {
                session_id: format!("fail-{i}"),
                agent_id: "claude-code".into(),
                source_path: format!("/tmp/fail-{i}.jsonl"),
                directory: Some("/tmp/app".into()),
                started_at_ms: now - 100_000 - i * 10_000,
                ended_at_ms: now - 1_000 - i * 10_000,
                turn_count: 3,
                clean_goal: format!("第 {i} 次修导航栏"),
                outcome: SessionOutcome::Unresolved,
                session_kind: "interactive".into(),
                verdict_label: "failed".into(),
                verdict_source: "rule".into(),
                updated_at_ms: now,
                ..Default::default()
            })
            .collect();
        store.upsert_ingest_batch(&[], &sessions, &[], &[]).unwrap();
        store.set_human_verdict("fail-5", "failed", None).unwrap();

        let pkt = store
            .build_task_evidence_packet("dir:/tmp/app", 30)
            .unwrap()
            .expect("packet");
        let ids: Vec<&str> = pkt.sessions.iter().map(|s| s.session_id.as_str()).collect();
        assert_eq!(ids, ["fail-5", "fail-0", "fail-1", "fail-2", "fail-3"]);
        assert_eq!(pkt.sessions[0].verdict_source, "human");
    }

    #[test]
    fn ai_calls_reach_the_farm_and_survive_a_reingest_until_the_session_grows() {
        let mut store = Store::open_in_memory().unwrap();
        let now = now_ms();
        let mk = |id: &str, events: i64| SessionRecord {
            session_id: id.into(),
            agent_id: "codex".into(),
            source_path: format!("/tmp/{id}.jsonl"),
            directory: Some("/tmp/app".into()),
            started_at_ms: now - 100_000,
            ended_at_ms: now - 1_000,
            event_count: events,
            turn_count: 4,
            clean_goal: "把首页改好看".into(),
            outcome: SessionOutcome::Unresolved,
            session_kind: "interactive".into(),
            verdict_label: "failed".into(),
            verdict_source: "rule".into(),
            updated_at_ms: now,
            ..Default::default()
        };
        store
            .upsert_ingest_batch(&[], &[mk("a", 10), mk("b", 10)], &[], &[])
            .unwrap();
        store.set_human_verdict("b", "smooth", None).unwrap();
        let calls = [("a", "ongoing"), ("b", "failed")].map(|(id, label)| AiVerdict {
            session_id: id.into(),
            label: label.into(),
            score: 40,
            reason: "停在半路".into(),
            quote: "先这样，明天接着弄".into(),
            event_id: format!("{id}@9"),
        });
        store
            .save_ai_verdicts(&calls, "gpt-6.2-sol · ultrafast")
            .unwrap();

        let farm = store.farm_board().unwrap();
        let row = |id: &str| {
            farm.sessions
                .iter()
                .find(|s| s.session_id == id)
                .unwrap()
                .clone()
        };
        let a = row("a");
        assert_eq!(
            (a.verdict.as_str(), a.verdict_source.as_str()),
            ("ongoing", "llm")
        );
        assert_eq!(
            (a.verdict_reason.as_str(), a.ai_score),
            ("停在半路", Some(40))
        );
        assert_eq!(
            (a.ai_quote.as_str(), a.ai_event.as_str()),
            ("先这样，明天接着弄", "a@9")
        );
        let b = row("b");
        assert_eq!(
            (b.verdict.as_str(), b.verdict_source.as_str()),
            ("smooth", "human"),
            "your call stays"
        );
        assert_eq!(b.ai_score, None);
        // 还在做 is not judged yet for any count.
        let sa = store.get_session("a").unwrap().unwrap();
        assert_eq!(effective_verdict_label(&sa), "unknown");

        // Re-ingested unchanged: the AI's call stays. Grown since: the rule takes it back until the next judge.
        store
            .upsert_ingest_batch(&[], &[mk("a", 10)], &[], &[])
            .unwrap();
        assert_eq!(
            store.get_session("a").unwrap().unwrap().verdict_source,
            "llm"
        );
        store
            .upsert_ingest_batch(&[], &[mk("a", 14)], &[], &[])
            .unwrap();
        let grown = store.get_session("a").unwrap().unwrap();
        assert_eq!(
            (grown.verdict_source.as_str(), grown.verdict_label.as_str()),
            ("rule", "failed")
        );

        // Your 还在做 gives way the same once the session grows; your 顺利 stays through anything.
        store.set_human_verdict("a", "ongoing", None).unwrap();
        store
            .upsert_ingest_batch(&[], &[mk("a", 14), mk("b", 30)], &[], &[])
            .unwrap();
        assert_eq!(
            store.get_session("a").unwrap().unwrap().verdict_label,
            "ongoing"
        );
        assert_eq!(
            store.get_session("b").unwrap().unwrap().verdict_source,
            "human"
        );
        store
            .upsert_ingest_batch(&[], &[mk("a", 20)], &[], &[])
            .unwrap();
        assert_eq!(
            store.get_session("a").unwrap().unwrap().verdict_source,
            "rule"
        );
    }

    #[test]
    fn a_saved_review_stays_on_the_task_page_marked_stale_once_a_verdict_changes() {
        let mut store = Store::open_in_memory().unwrap();
        let now = now_ms();
        let sessions: Vec<SessionRecord> = (0..3)
            .map(|i| SessionRecord {
                session_id: format!("s-{i}"),
                agent_id: "codex".into(),
                source_path: format!("/tmp/s-{i}.jsonl"),
                directory: Some("/tmp/app".into()),
                started_at_ms: now - 100_000 - i * 10_000,
                ended_at_ms: now - 1_000 - i * 10_000,
                turn_count: 3,
                clean_goal: format!("第 {i} 次修导航栏"),
                outcome: SessionOutcome::Unresolved,
                session_kind: "interactive".into(),
                verdict_label: "failed".into(),
                verdict_source: "rule".into(),
                updated_at_ms: now,
                ..Default::default()
            })
            .collect();
        store.upsert_ingest_batch(&[], &sessions, &[], &[]).unwrap();
        let pkt = store
            .build_task_evidence_packet("dir:/tmp/app", 30)
            .unwrap()
            .unwrap();
        let review = serde_json::to_string(&build_evidence_offline_review(&pkt)).unwrap();
        store
            .save_task_review_cache(
                "dir:/tmp/app",
                &pkt.input_hash,
                "offline_heuristic",
                &review,
            )
            .unwrap();
        let shown = |store: &Store| {
            let r = store
                .task_report("dir:/tmp/app", 30)
                .unwrap()
                .unwrap()
                .cached_review;
            r.map(|r| (r.cached, r.stale))
        };
        assert_eq!(shown(&store), Some((true, false)));

        let calls = [AiVerdict {
            session_id: "s-0".into(),
            label: "smooth".into(),
            score: 90,
            reason: "做好了".into(),
            quote: String::new(),
            event_id: String::new(),
        }];
        store
            .save_ai_verdicts(&calls, "gpt-6.2-sol · ultrafast")
            .unwrap();
        assert_eq!(
            shown(&store),
            Some((true, true)),
            "the AI's call changed the evidence"
        );
    }

    #[test]
    fn evidence_packet_extracts_real_turning_points_with_event_ids() {
        let mut store = Store::open_in_memory().unwrap();
        let now = now_ms();
        let s1 = SessionRecord {
            session_id: "sess-rec".into(),
            agent_id: "claude-code".into(),
            source_path: "/tmp/rec.jsonl".into(),
            directory: Some("/tmp/app".into()),
            started_at_ms: now - 10_000,
            ended_at_ms: now - 1_000,
            event_count: 3,
            turn_count: 2,
            user_correction_count: 1,
            clean_goal: "修复顶部导航栏遮挡".into(),
            outcome: SessionOutcome::Recovered,
            session_kind: "interactive".into(),
            verdict_label: "recovered".into(),
            verdict_source: "rule".into(),
            updated_at_ms: now,
            ..Default::default()
        };
        let ptr = PayloadPointer {
            source_path: "/tmp/rec.jsonl".into(),
            byte_offset: 0,
            byte_len: 10,
            external_ref: None,
        };
        let evs = vec![
            EventCore {
                event_id: "ev-1".into(),
                session_id: "sess-rec".into(),
                agent_id: "claude-code".into(),
                dotted_order: "turn001.seq0001".into(),
                seq: 1,
                ts_ms: now - 9_000,
                kind: EventKind::User,
                tool_name: None,
                is_error: false,
                short_summary: "修复顶部导航栏遮挡".into(),
                pointer: ptr.clone(),
                user_origin: Some("typed".into()),
            },
            EventCore {
                event_id: "ev-2".into(),
                session_id: "sess-rec".into(),
                agent_id: "claude-code".into(),
                dotted_order: "turn002.seq0002".into(),
                seq: 2,
                ts_ms: now - 5_000,
                kind: EventKind::User,
                tool_name: None,
                is_error: false,
                short_summary: "不对，Toast 把底部按钮盖住了".into(),
                pointer: ptr.clone(),
                user_origin: Some("typed".into()),
            },
            EventCore {
                event_id: "ev-3".into(),
                session_id: "sess-rec".into(),
                agent_id: "claude-code".into(),
                dotted_order: "turn002.seq0003".into(),
                seq: 3,
                ts_ms: now - 2_000,
                kind: EventKind::Assistant,
                tool_name: None,
                is_error: false,
                short_summary: "已将 Toast 移至 top: 56px 并验证无遮挡".into(),
                pointer: ptr,
                user_origin: None,
            },
        ];
        store.upsert_ingest_batch(&[], &[s1], &evs, &[]).unwrap();

        let pkt = store
            .build_task_evidence_packet("dir:/tmp/app", 30)
            .unwrap()
            .expect("packet");
        assert_eq!(pkt.sessions.len(), 1);
        assert!(pkt.sessions[0]
            .events
            .iter()
            .any(|e| e.event_id == "ev-2" && e.role_hint == "turning_point"));
    }

    #[test]
    fn noisy_quote_filter_rejects_metadata_timestamps_exit_codes_and_image_tags() {
        for noisy in [
            "command-metadata.json data/index.json",
            "Created At: 2026-12-09T11:22:33Z",
            "Exit code 1 --- name: foo",
            "[Image: original 2612x1440]",
            "{\"status\":\"error\",\"code\":500}",
            "--- name: skill-a",
        ] {
            assert!(
                is_noisy_quote(noisy),
                "expected noisy quote to be rejected: {}",
                noisy
            );
            assert!(clean_natural_quote(noisy, 72).is_none());
        }

        // Real natural language correction (even with leading image tag) MUST be preserved cleanly!
        let mixed =
            "[Image: original 2612x1440] 不对，这里底部按钮被 Toast 遮住了，请把 Toast 移到上方";
        let cleaned = clean_natural_quote(mixed, 72).expect("natural quote should pass");
        assert!(!cleaned.contains("[Image:"));
        assert!(cleaned.contains("底部按钮被 Toast 遮住了"));
    }

    #[test]
    fn small_sample_feature_comparison_stays_empty_until_both_sides_reach_five() {
        let now = now_ms();
        let mk = |id: &str, verdict: &str, with_path: bool| SessionRecord {
            session_id: id.into(),
            agent_id: "claude-code".into(),
            source_path: format!("/tmp/{}.jsonl", id),
            directory: Some("/tmp/proj".into()),
            started_at_ms: now - 10_000,
            ended_at_ms: now - 1_000,
            event_count: 4,
            turn_count: 2,
            clean_goal: if with_path {
                "修改 src/main.rs 的路由".into()
            } else {
                "帮我看看这个功能怎么改".into()
            },
            session_kind: "interactive".into(),
            verdict_label: verdict.into(),
            verdict_source: "rule".into(),
            updated_at_ms: now,
            ..Default::default()
        };
        let empty_ro = HashMap::new();

        // 3 recovered + 3 failed -> MUST return empty (no misleading 33% / 100%!)
        let small = vec![
            mk("g1", "recovered", true),
            mk("g2", "recovered", false),
            mk("g3", "recovered", false),
            mk("f1", "failed", true),
            mk("f2", "failed", true),
            mk("f3", "failed", true),
        ];
        assert!(compute_feature_comparisons(&small, &empty_ro).is_empty());

        // 5 success (smooth+recovered) + 5 failed -> emits honest "成功(顺+救)" vs "翻车"
        let mut enough = Vec::new();
        for i in 0..5 {
            enough.push(mk(
                &format!("ok-{}", i),
                if i < 2 { "smooth" } else { "recovered" },
                i < 4,
            ));
            enough.push(mk(&format!("bad-{}", i), "failed", i == 0));
        }
        let rows = compute_feature_comparisons(&enough, &empty_ro);
        assert!(!rows.is_empty());
        assert_eq!(rows[0].success_label, "成功(顺+救)");
        assert_eq!(rows[0].failed_label, "翻车");
        assert_eq!(rows[0].sample_smooth, 5);
        assert_eq!(rows[0].sample_failed, 5);
    }

    #[test]
    fn clean_display_text_reads_markdown_links_as_their_text() {
        let apple = "直接打开 [Apple 官方「App 审核加快请求」](https://developer.apple.com/contact/app-store/?topic=expedite)。 用你的账号登录";
        assert_eq!(
            clean_display_text(apple, 140),
            "直接打开 Apple 官方「App 审核加快请求」。 用你的账号登录"
        );
        let file = "交接清单已写入 [agy-i18n-landing.md](file:///Users/someone/Desktop/agy-i18n-landing.md)，图在 ![首页](shots/home.png) 里";
        assert_eq!(
            clean_display_text(file, 140),
            "交接清单已写入 agy-i18n-landing.md，图在 首页 里"
        );
        // cut off inside the URL: the rest of the URL goes, the text stays
        assert_eq!(
            clean_display_text("已打开 [polish-plan.html](file:///Users/so", 140),
            "已打开 polish-plan.html"
        );
        // brackets that are not links stay
        assert_eq!(
            clean_display_text("先跑 [2/3] 步，数组写 a[0]", 140),
            "先跑 [2/3] 步，数组写 a[0]"
        );
        // code ticks and a heading mark in the middle go; a `#` inside a word stays
        assert_eq!(
            clean_display_text(
                "已渲染、`10/10` 通过 `sips` 校验： ### 1. 已打开 C# 版",
                140
            ),
            "已渲染、10/10 通过 sips 校验： 1. 已打开 C# 版"
        );
    }

    #[test]
    fn clean_display_text_reads_a_home_path_as_its_file_name() {
        // the user, 12-12: "Read and , plus the fil…" was unreadable once the paths were redacted away
        assert_eq!(
            clean_display_text(
                "Read /Users/alice/site/blog-v3/BRIEF.md and /Users/alice/site/outline.md, plus the files",
                140
            ),
            "Read BRIEF.md and outline.md, plus the files"
        );
        assert_eq!(
            clean_display_text(
                "打开 file:///Users/alice/文稿/报告.pdf 看看，再看 /home/bob/proj/ 目录",
                140
            ),
            "打开 报告.pdf 看看，再看 proj 目录"
        );
        // the home folder alone would only name the account: it reads as ~
        assert_eq!(
            clean_display_text("cd /Users/alice 然后跑测试", 140),
            "cd ~ 然后跑测试"
        );
    }

    #[test]
    fn clean_display_text_strips_xml_and_leading_url_and_turning_point_never_echoes_goal() {
        let dirty_url = "http://127.0.0.1:18765/mingrui-b/index.html 你来看一下这个我们现在做的官网，但我觉得太丑了";
        let clean_url = clean_display_text(dirty_url, 100);
        assert!(!clean_url.contains("127.0.0.1"));
        assert!(clean_url.starts_with("你来看一下这个我们现在做的官网"));

        let dirty_xml = "<external_codex_apps_open_page>{\"url\":\"x\"}</external_codex_apps_open_page><user_request>把任务成绩单改得一眼能看懂</user_request>";
        let clean_xml = clean_display_text(dirty_xml, 100);
        assert!(!clean_xml.contains("external_codex_apps_open_page"));
        assert_eq!(clean_xml, "把任务成绩单改得一眼能看懂");

        // Echo detection: opening goal repeated as turning point must be rejected
        assert!(is_quote_echoing_goal(
            "你来看一下这个我们现在做的官网，但我觉得太丑了，改一下",
            "你来看一下这个我们现在做的官网，但我觉得太丑了"
        ));
        assert!(!is_quote_echoing_goal(
            "不对，改完后右侧按钮折行了，请收成单行",
            "你来看一下这个我们现在做的官网，但我觉得太丑了"
        ));

        // Verify `task_report` leaves `turning_point_quote` as `None` when session has no distinct turning point
        let mut store = Store::open_in_memory().unwrap();
        let now = now_ms();
        let ptr = PayloadPointer {
            source_path: "/tmp/echo.jsonl".into(),
            byte_offset: 0,
            byte_len: 10,
            external_ref: None,
        };
        let sess = SessionRecord {
            session_id: "sess-echo".into(),
            agent_id: "claude-code".into(),
            source_path: "/tmp/echo.jsonl".into(),
            directory: Some("/tmp/echo-repo".into()),
            started_at_ms: now - 5_000,
            ended_at_ms: now - 1_000,
            event_count: 2,
            turn_count: 1,
            clean_goal: dirty_url.into(),
            outcome: SessionOutcome::Unresolved,
            session_kind: "interactive".into(),
            verdict_label: "failed".into(),
            verdict_source: "rule".into(),
            updated_at_ms: now,
            ..Default::default()
        };
        let evs = vec![
            EventCore {
                event_id: "ev-open".into(),
                session_id: "sess-echo".into(),
                agent_id: "claude-code".into(),
                dotted_order: "turn001.seq0001".into(),
                seq: 1,
                ts_ms: now - 4_000,
                kind: EventKind::User,
                tool_name: None,
                is_error: false,
                short_summary: dirty_url.into(),
                pointer: ptr.clone(),
                user_origin: Some("typed".into()),
            },
            EventCore {
                event_id: "ev-out".into(),
                session_id: "sess-echo".into(),
                agent_id: "claude-code".into(),
                dotted_order: "turn001.seq0002".into(),
                seq: 2,
                ts_ms: now - 2_000,
                kind: EventKind::Assistant,
                tool_name: None,
                is_error: false,
                short_summary: "<user_request>已重构官网首屏布局与留白并验证无遮挡</user_request>"
                    .into(),
                pointer: ptr,
                user_origin: None,
            },
        ];
        store.upsert_ingest_batch(&[], &[sess], &evs, &[]).unwrap();

        let det = store
            .task_report("dir:/tmp/echo-repo", 30)
            .unwrap()
            .unwrap();
        assert_eq!(det.subtasks.len(), 1);
        assert!(!det.subtasks[0].goal.contains("127.0.0.1"));
        assert_eq!(
            det.subtasks[0].deliverable,
            "已重构官网首屏布局与留白并验证无遮挡"
        );
        assert!(
            det.subtasks[0].turning_point_quote.is_none(),
            "opening goal must NOT be echoed as turning_point_quote"
        );
        assert!(det.representative_sessions.is_empty());
    }

    fn card(id: &str, sids: &[&str]) -> AiTaskCardRecord {
        AiTaskCardRecord {
            card_id: id.into(),
            title: id.into(),
            summary: String::new(),
            role_id: "general".into(),
            status: "active".into(),
            source_folders: vec![],
            session_ids: sids.iter().map(|s| s.to_string()).collect(),
            latest_deliverable: String::new(),
            provider: "codex_cli".into(),
            window_days: 30,
            sort_order: 0,
            updated_at_ms: 1,
        }
    }

    fn saved_ids(store: &Store) -> Vec<String> {
        store
            .list_ai_task_card_records()
            .unwrap()
            .into_iter()
            .map(|c| c.card_id)
            .collect()
    }

    #[test]
    fn board_splits_a_task_by_local_day_with_the_home_presence_rules() {
        use chrono::{Duration, Local};
        let mut store = Store::open_in_memory().unwrap();
        let now = now_ms();
        let today = Local::now().date_naive();
        let midnight = crate::analytics::local_midnight_ms(today);
        let t_today = (midnight + 1_000).max(now - 120_000);
        let t_yday = midnight - 3_600_000;
        let sess = |id: &str| SessionRecord {
            session_id: id.into(),
            agent_id: "claude-code".into(),
            source_path: format!("/tmp/{}.jsonl", id),
            directory: Some("/tmp/site".into()),
            started_at_ms: t_yday - 1_000,
            ended_at_ms: t_today + 1_000,
            turn_count: 2,
            session_kind: "interactive".into(),
            verdict_label: "smooth".into(),
            verdict_source: "rule".into(),
            updated_at_ms: now,
            ..Default::default()
        };
        let ev = |id: &str, sid: &str, seq: i64, ts: i64, kind: EventKind, text: &str| EventCore {
            event_id: id.into(),
            session_id: sid.into(),
            agent_id: "claude-code".into(),
            dotted_order: format!("t1.e{:04}", seq),
            seq,
            ts_ms: ts,
            kind,
            tool_name: None,
            is_error: false,
            short_summary: text.into(),
            pointer: PayloadPointer {
                source_path: format!("/tmp/{}.jsonl", sid),
                byte_offset: seq as u64 * 100,
                byte_len: 50,
                external_ref: None,
            },
            user_origin: (kind == EventKind::User).then(|| "typed".into()),
        };
        let events = vec![
            ev("a1", "s1", 1, t_yday, EventKind::User, "做一个首页"),
            ev(
                "a2",
                "s1",
                2,
                t_yday + 1_000,
                EventKind::User,
                "不对，按钮放右边",
            ),
            ev("a3", "s1", 3, t_today, EventKind::User, "继续做首页"),
            ev(
                "a4",
                "s1",
                4,
                t_today + 500,
                EventKind::System,
                "[Request interrupted by user]",
            ),
            ev("b1", "s2", 1, t_today, EventKind::User, "再看一下按钮"),
            ev("c1", "s3", 1, t_today, EventKind::User, "随便问问"),
        ];
        store
            .upsert_ingest_batch(&[], &[sess("s1"), sess("s2"), sess("s3")], &events, &[])
            .unwrap();
        store
            .save_ai_task_cards(&mut [card("ai-card:site", &["s1", "s2"])])
            .unwrap();
        store
            .set_task_settings("ai-card:site", Some("halfway"), None, None, None)
            .unwrap();
        assert!(store
            .set_task_settings("ai-card:site", Some("half"), None, None, None)
            .is_err());

        let board = store.task_board().unwrap();
        assert_eq!(board.loose_sessions, 1, "s3 belongs to no card");
        let t = &board.tasks[0];
        assert_eq!(t.settings.stage, "halfway");
        assert_eq!(t.idle_days, Some(0));
        assert_eq!(t.days.len(), 2);
        let (y, d) = (&t.days[0], &t.days[1]);
        assert_eq!(
            y.date,
            (today - Duration::days(1)).format("%Y-%m-%d").to_string()
        );
        assert_eq!(
            (y.msgs, y.corr, y.intr),
            (2, 1, 0),
            "the first line is never a 纠偏"
        );
        assert_eq!((d.msgs, d.corr, d.intr, d.sessions.len()), (2, 0, 1, 2));
        assert_eq!(
            d.you_min, 10,
            "two sessions in one 10-minute bin are one bin of you"
        );
        assert_eq!(t.you_week_min, 20);
        assert_eq!(t.last_judged, vec!["smooth", "smooth"]);
    }

    #[test]
    fn reorganizing_keeps_a_task_id_when_most_of_its_sessions_stay_together() {
        let store = Store::open_in_memory().unwrap();
        store
            .save_ai_task_cards(&mut [
                card("ai-card:site", &["s1", "s2", "s3", "s4"]),
                card("ai-card:ios", &["s5", "s6"]),
                card("ai-card:half", &["s7", "s8"]),
            ])
            .unwrap();
        store
            .set_task_settings("ai-card:site", Some("halfway"), None, Some("main"), None)
            .unwrap();

        // The model renamed every slug: site grew, ios split 1/1, half aged out, a new task appeared.
        store
            .save_ai_task_cards(&mut [
                card("ai-card:website-redo", &["s1", "s2", "s3", "s9"]),
                card("ai-card:ios-a", &["s5"]),
                card("ai-card:ios-b", &["s6"]),
                card("ai-card:site", &["s10"]),
            ])
            .unwrap();
        assert_eq!(
            saved_ids(&store),
            vec!["ai-card:site", "ai-card:ios-a", "ai-card:ios-b", "ai-card:site-2"],
            "site keeps its id (3 of its 4 sessions moved together); a 1/1 split is ambiguous so both halves get new ids; a reused slug never collides"
        );
        let st = store.list_task_settings().unwrap();
        let site = st.iter().find(|s| s.task_id == "ai-card:site").unwrap();
        assert_eq!(site.stage, "halfway");
        assert_eq!(site.energy, "main");
        assert_eq!(site.posture, "");

        // Old sessions that the new run left out don't count against the match.
        store
            .save_ai_task_cards(&mut [card("ai-card:renamed", &["s3", "s11", "s12"])])
            .unwrap();
        assert_eq!(saved_ids(&store), vec!["ai-card:site"]);
    }
}
