use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::{Duration, Local, NaiveDate, TimeZone};
use core_model::{
    is_correction_text, is_tmp_workspace_dir, is_user_interrupt_text, now_ms, AiText,
    AutoPromptRules, EventCore, EventKind, SessionRecord,
};
use serde::{Deserialize, Serialize};

use crate::db::{Store, StoreError};
use crate::home::{agent_display_label, RoleTaxonomyItem};
use crate::tasks::{clamp_chars, clean_display_text, derive_task_folder, is_interactive_session};

// ============================================================================
// SPEC §3.8 Threshold Constants (provisional, centralized in one place)
// ============================================================================

pub const BIN_MINUTES: i64 = 10;
pub const BIN_MS: i64 = BIN_MINUTES * 60 * 1000;
pub const WINDOW_DAYS: i64 = 7;
pub const BASE_WEEKS: usize = 4;
pub const MIN_WEEK_MSGS: i64 = 50;
pub const MIN_BASE_WEEKS: usize = 2;
pub const FLAG_MARGIN: f64 = 0.15;
pub const LONG_SESSION_MSGS: i64 = 20;
pub const QUALITY_SMOOTH_MAX: f64 = 0.5;
pub const QUALITY_ROUGH_MIN: f64 = 1.0;
pub const QUALITY_MIN_MSGS: i64 = 10;
pub const LEN_MIN_SESSIONS: usize = 10;
pub const AUTO_FINDING_MIN: usize = 5;
pub const REVIEW_BAD_MIN: i64 = 20;
pub const REVIEW_GOOD_MIN: i64 = 8;
pub const STRIP_BINS: usize = 120;
pub const STRIP_IDLE_CAP_MIN: i64 = 20;
pub const STRIP_IDLE_CAP_MS: i64 = STRIP_IDLE_CAP_MIN * 60 * 1000;
pub const FOLDER_ROWS: usize = 8;
pub const FINDINGS_MAX: usize = 3;
pub const ATTENTION_MAX: usize = 3;

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

pub fn local_midnight_ms(date: NaiveDate) -> i64 {
    let naive = date
        .and_hms_opt(0, 0, 0)
        .expect("00:00:00 is always a valid wall time");
    Local
        .from_local_datetime(&naive)
        .earliest()
        .or_else(|| Local.from_local_datetime(&naive).latest())
        .map(|dt| dt.timestamp_millis())
        .unwrap_or_else(|| {
            date.and_hms_opt(0, 0, 0)
                .unwrap()
                .and_utc()
                .timestamp_millis()
        })
}

fn format_local_md(ts_ms: i64) -> String {
    Local
        .timestamp_millis_opt(ts_ms)
        .single()
        .map(|dt| dt.format("%m-%d").to_string())
        .unwrap_or_default()
}

/// Local calendar day `YYYY-MM-DD`, the key of a board day row.
pub fn format_local_ymd(ts_ms: i64) -> String {
    Local
        .timestamp_millis_opt(ts_ms)
        .single()
        .map(|dt| dt.format("%Y-%m-%d").to_string())
        .unwrap_or_default()
}

fn format_local_md_hm(ts_ms: i64) -> String {
    Local
        .timestamp_millis_opt(ts_ms)
        .single()
        .map(|dt| dt.format("%m-%d %H:%M").to_string())
        .unwrap_or_default()
}

fn local_tz_label(ts_ms: i64) -> String {
    Local
        .timestamp_millis_opt(ts_ms)
        .single()
        .map(|dt| dt.format("%:z").to_string())
        .unwrap_or_else(|| "+00:00".into())
}

pub(crate) fn shorten_home_dir(path: &str) -> String {
    if let Ok(home) = std::env::var("HOME") {
        let h = home.trim_end_matches('/');
        if !h.is_empty() && path.starts_with(h) {
            return format!("~{}", &path[h.len()..]);
        }
    }
    path.to_string()
}

fn first_n_chars(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

fn extract_uuid_prefix8(dir: &str) -> Option<String> {
    for seg in dir.split('/') {
        let bytes = seg.as_bytes();
        if bytes.len() == 36
            && bytes[8] == b'-'
            && bytes[13] == b'-'
            && bytes[18] == b'-'
            && bytes[23] == b'-'
            && bytes
                .iter()
                .enumerate()
                .all(|(i, &b)| matches!(i, 8 | 13 | 18 | 23) || b.is_ascii_hexdigit())
        {
            return Some(seg[..8].to_ascii_lowercase());
        }
    }
    None
}

fn agent_short_badge(agent_id: &str) -> &'static str {
    match agent_id {
        "claude-code" => "CC",
        "antigravity" => "AG",
        "codex" => "CX",
        "cursor" => "CU",
        "grok" => "GK",
        "opencode" => "OC",
        _ => "AI",
    }
}

/// Detector 3: `auto_runs` (SPEC §3.6, at least `AUTO_FINDING_MIN` runs in the window).
fn auto_runs_finding(ab: &AutoRunBreakdown, window_days: i64) -> Option<BaselineFinding> {
    if ab.total < AUTO_FINDING_MIN {
        return None;
    }
    let mut parts = Vec::new();
    for (name, n) in [
        ("交叉审查", ab.cross_review),
        ("守护审查", ab.guardian),
        ("定时指令", ab.scheduled),
        ("子代理", ab.subagent),
        ("其他", ab.other),
    ] {
        if n > 0 {
            parts.push(format!("{} {}", name, n));
        }
    }
    // `derived_by` counts auto runs whose working folder carries a parent session's id.
    let top_spawn = ab.derived_by.values().copied().max().unwrap_or(0);
    let spawn_note = if top_spawn >= 2 {
        format!("其中 {} 次是同一个会话调起的。", top_spawn)
    } else {
        String::new()
    };
    Some(BaselineFinding {
        detector: "auto_runs".into(),
        // The vitals are weekly, but the auto-run count follows the 7 / 30-day window.
        title: if window_days == 7 {
            format!("这周 AI 还自己跑了 {} 次", ab.total)
        } else {
            format!("近 {} 天 AI 还自己跑了 {} 次", window_days, ab.total)
        },
        body: format!("{}。{}不算进你的时间。", parts.join("、"), spawn_note),
        tip: AiText::not_generated(),
        evidence_session_ids: vec![],
        agent_bars: vec![],
        extra_note: None,
    })
}

fn format_vital_val(val: f64, dec: u8, unit: &str) -> String {
    if dec > 0 {
        format!("{:.*}", dec as usize, val) + unit
    } else {
        format!("{}{}", val.round() as i64, unit)
    }
}

const ACTIVE_DURATION_SEGMENT_CAP_MS: i64 = 120_000; // 2 minutes max per active gap
const ACTIVE_DURATION_IDLE_BREAK_MS: i64 = 180_000; // >3 min gap is an idle/cross-day break (0s)

/// 时长: a session's working time (the ingest stores it) and a drawer row's. Sums consecutive event
/// timestamp deltas:
/// - `0 < delta <= 120s`: counted verbatim
/// - `120s < delta <= 180s`: capped at 120s (covers slow builds / long thinking)
/// - `delta > 180s`: treated as an idle / cross-day break (0s) so resumed multi-day
///   sessions never accumulate phantom hours from overnight/away gaps.
pub fn compute_active_duration_secs(events: &[EventCore]) -> i64 {
    let mut ts: Vec<i64> = events.iter().map(|e| e.ts_ms).filter(|&t| t > 0).collect();
    if ts.len() < 2 {
        return 0;
    }
    ts.sort_unstable();
    let mut total_ms: i64 = 0;
    for win in ts.windows(2) {
        let delta = win[1] - win[0];
        if delta > 0 && delta <= ACTIVE_DURATION_IDLE_BREAK_MS {
            total_ms += delta.min(ACTIVE_DURATION_SEGMENT_CAP_MS);
        }
    }
    total_ms / 1000
}

/// Where each event sits on a session's time axis, in ms from its start. Every idle gap is capped at
/// STRIP_IDLE_CAP_MS; an event with no later timestamp than the one before counts 1 s. The strip and the
/// drawer's trace share this axis.
pub(crate) fn compressed_positions(events: &[EventCore]) -> Vec<i64> {
    let mut out = Vec::with_capacity(events.len());
    let (mut cur_t, mut prev_ts) = (0i64, 0i64);
    for ev in events {
        if ev.ts_ms > 0 && prev_ts > 0 && ev.ts_ms > prev_ts {
            cur_t += (ev.ts_ms - prev_ts).min(STRIP_IDLE_CAP_MS);
        } else if prev_ts > 0 {
            cur_t += 1000;
        }
        if ev.ts_ms > 0 {
            prev_ts = ev.ts_ms;
        }
        out.push(cur_t);
    }
    out
}

/// What one event is to the person who ran the session.
pub(crate) enum Said {
    /// The n-th line they said (from 1): typed, or queued while the Agent worked (插话); maybe a 纠偏.
    Line {
        n: usize,
        queued: bool,
        correction: bool,
        label_source: String,
    },
    /// They pressed Esc.
    Interrupt,
    /// Neither: the Agent's work, or text a tool put in under the user's name.
    Not,
}

/// Reads a session's events in order and tells the person's lines apart. The strip and the drawer's trace
/// both read through it, so their 句 / 插话 / 纠偏 / 打断 can't drift apart.
pub(crate) struct LineReader {
    labels: HashMap<String, (String, String)>,
    rules: AutoPromptRules,
    /// Lines read so far.
    pub(crate) n: usize,
}

impl LineReader {
    pub(crate) fn new(store: &Store) -> Self {
        Self {
            labels: store.load_all_message_labels().unwrap_or_default(),
            rules: store.load_auto_prompt_rules(),
            n: 0,
        }
    }

    pub(crate) fn read(&mut self, ev: &EventCore) -> Said {
        match ev.kind {
            EventKind::User => {
                if ev.user_origin.as_deref() == Some("injected")
                    || self.rules.is_injected_user_text(&ev.short_summary)
                {
                    return Said::Not;
                }
                self.n += 1;
                let queued = ev.user_origin.as_deref() == Some("queued")
                    || ev.tool_name.as_deref() == Some("queued");
                let (correction, label_source) = if self.n == 1 {
                    (false, "keyword".to_string())
                } else if let Some((lbl, src)) = self.labels.get(&ev.event_id) {
                    (lbl == "correction", src.clone())
                } else {
                    (is_correction_text(&ev.short_summary), "keyword".to_string())
                };
                Said::Line {
                    n: self.n,
                    queued,
                    correction,
                    label_source,
                }
            }
            EventKind::System if is_user_interrupt_text(&ev.short_summary) => Said::Interrupt,
            _ => Said::Not,
        }
    }
}

fn strip_symbol_priority(ch: char) -> u8 {
    match ch {
        'C' => 8,
        'I' => 7,
        'Q' => 6,
        'U' => 5,
        'E' => 4,
        'T' => 3,
        'A' => 2,
        'S' => 1,
        _ => 0,
    }
}

// ============================================================================
// 1. Presence Hours, Daily Bar Chart, Auto-Runs & Transparency Notes
// ============================================================================

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DailyPresenceBar {
    pub day: String, // "MM-DD"
    pub you_h: f64,
    pub ai_h: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AutoRunBreakdown {
    pub total: usize,
    pub cross_review: usize,
    pub cross_review_ag_tmp: usize,
    pub cross_review_codex_exec: usize,
    pub subagent: usize,
    pub guardian: usize,
    pub scheduled: usize,
    pub other: usize,
    #[serde(default)]
    pub by_kind: BTreeMap<String, usize>,
    #[serde(default)]
    pub derived_by: BTreeMap<String, usize>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ExcludedCounts {
    pub injected: BTreeMap<String, usize>,
    pub duplicate: BTreeMap<String, usize>,
    pub auto: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct OverviewNotes {
    pub excluded: ExcludedCounts,
    pub label_coverage_pct: u8,
    pub data_through_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct First3Item {
    /// `"review"` | `"vital"` | `"finding"`
    pub kind: String,
    pub title: String,
    pub detail: String,
    pub link: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AutoOnlyFolderRow {
    pub dir: String,
    pub runs: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PresenceSummary {
    pub window_days: i64,
    pub start_ms: i64,
    pub end_ms: i64,
    pub tz: String,
    pub window_start_label: String,
    pub window_end_label: String,
    pub you_hours: f64,
    pub ai_hours: f64,
    pub concurrency_avg: f64,
    pub concurrency_max: usize,
    pub interactive_sessions: usize,
    pub by_agent: Vec<(String, usize)>,
    pub typed_msgs: i64,
    pub queued_msgs: i64,
    pub total_msgs: i64,
    pub recent_30m_sessions: usize,
    pub daily_bars: Vec<DailyPresenceBar>,
    pub auto_breakdown: AutoRunBreakdown,
    pub brief_ai: AiText,
    pub first3: Vec<First3Item>,
    pub facts: BTreeMap<String, serde_json::Value>,
    pub notes: OverviewNotes,
}

// ============================================================================
// 2. 4-Week Personal Baseline Agent Checkup & "你可能不知道" Detectors
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VitalMetricRow {
    /// `"corr10"` | `"intr10"` | `"queued_pct"` | `"long_pct"`
    pub key: String,
    pub label: String,
    pub subtitle: String,
    pub unit: String,
    pub decimals: u8,
    pub value: Option<f64>,
    /// None when there is no usable reference, and always for keyword-estimated corrections.
    pub band_min: Option<f64>,
    pub band_max: Option<f64>,
    /// SPEC §7.2 flag: `"high"` | `"slightly_high"` | `"normal"` | `"slightly_low"` | `"low"` |
    /// `"low_sample"` | `"no_baseline"` | `"not_recorded"` | `"rough"` (keyword corrections, never judged).
    /// Display wording lives in `logic.js::vitalFlagMeta`.
    pub flag: String,
    /// `"up"` | `"neutral"`
    pub worse_when: String,
    /// `"label"` | `"keyword"` (for corr10)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// 「平时 a–b」, empty when there is no band.
    pub band_text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentBaselineCard {
    pub agent_id: String,
    pub label: String,
    pub short_badge: String,
    pub sessions: usize,
    pub msgs: i64,
    pub typed_msgs: i64,
    pub queued_msgs: i64,
    pub corr_count: i64,
    pub intr_count: i64,
    pub sample_sufficient: bool,
    pub verdict: AiText,
    pub vitals: Vec<VitalMetricRow>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LengthBucketBar {
    pub label: String, // "2–5 句" | "6–20 句" | "21 句以上"
    pub sessions: usize,
    pub friction_per_10: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LengthAgentGroup {
    pub agent_id: String,
    pub label: String,
    pub total_sessions: usize,
    pub rough: bool,
    pub bars: Vec<LengthBucketBar>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BaselineFinding {
    /// `"queued_share"` | `"length_friction"` | `"auto_runs"`
    pub detector: String,
    pub title: String,
    pub body: String,
    pub tip: AiText,
    #[serde(default)]
    pub evidence_session_ids: Vec<String>,
    /// Per-Agent length friction columns (only populated for `length_friction`, NEVER pooled across agents!)
    #[serde(default)]
    pub agent_bars: Vec<LengthAgentGroup>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extra_note: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BaselineCheckup {
    pub agent_cards: Vec<AgentBaselineCard>,
    pub findings: Vec<BaselineFinding>,
}

// ============================================================================
// 3. Detailed Folder Trace Index (exact agent directories, no merging)
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FolderRecentSession {
    pub session_id: String,
    pub agent_id: String,
    pub goal: String,
    pub turns: i64,
    pub last_ms: i64,
    pub last_label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FolderTraceRow {
    pub task_id: String,
    pub display_dir: String,
    pub folder_name: String,
    pub is_folderless: bool,
    pub session_count: usize,
    pub auto_count: usize,
    pub agent_ids: Vec<String>,
    pub turns: i64,
    pub queued: i64,
    pub corr: i64,
    pub corrections_source: String, // "label" | "keyword"
    pub intr: i64,
    pub you_h: f64,
    pub last_ms: i64,
    pub last_label: String,
    pub recent_sessions: Vec<FolderRecentSession>,
}

// ============================================================================
// 4. Dual-Session Trajectory Strip Review ("坎坷 vs 较顺", SPEC §3.7 & §7.3)
// ============================================================================

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct StripBinCell {
    pub typed: u16,
    pub queued: u16,
    pub corr: u16,
    pub intr: u16,
    pub busy: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StripMomentPin {
    pub msg_index: usize,
    pub bin: usize,
    /// `"first"` | `"correction"` | `"interrupt"` | `"turn"`
    pub moment_kind: String,
    /// `"U"` | `"Q"` | `"C"` | `"I"`
    pub kind: String,
    pub is_queued: bool,
    pub label: String,
    pub quote: String,
    pub label_source: String, // "label" | "keyword" | "human"
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionStripData {
    pub session_id: String,
    pub agent_id: String,
    pub task_id: String,
    pub quality_class: String, // "bad" | "good"
    pub quality_label: String, // "坎坷" | "较顺"
    pub title: String,
    pub display_dir: String,
    pub start_ms: i64,
    pub end_ms: i64,
    pub start_label: String,
    pub end_label: String,
    pub span_hours: f64,
    pub human_msgs: i64,
    pub typed_msgs: i64,
    pub queued_msgs: i64,
    pub corr_count: i64,
    pub intr_count: i64,
    pub tool_calls: i64,
    pub tool_errors: i64,
    pub bin_count: usize,
    pub idle_cap_min: i64,
    pub strip: String,
    pub bins: Vec<StripBinCell>,
    pub pins: Vec<StripMomentPin>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContrastDiffRow {
    pub dimension: String,
    pub bad_text: String,
    pub good_text: String,
    #[serde(default)]
    pub cites: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContrastLesson {
    pub title: String,
    pub when_to_use: String,
    pub do_this: String,
    pub avoid: String,
    pub dont_use_when: String,
    #[serde(default)]
    pub cites: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContrastAnalysis {
    /// `"ready"` | `"stale"` | `"not_generated"` | `"failed"`
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generated_at_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rows: Option<Vec<ContrastDiffRow>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lessons: Option<Vec<ContrastLesson>>,
}

impl ContrastAnalysis {
    pub fn not_generated() -> Self {
        Self {
            status: "not_generated".into(),
            error: None,
            generated_at_ms: None,
            rows: None,
            lessons: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContrastReviewPair {
    pub headline: String,
    pub subtitle: String,
    pub bad: SessionStripData,
    pub good: SessionStripData,
    /// Honest AI analysis envelope (SPEC §5.1, §7.3, §9 #4 — never hardcoded prose).
    pub analysis: ContrastAnalysis,
    pub caveat: String,
}

// ============================================================================
// Internal Weekly & Per-Session Accumulators
// ============================================================================

#[derive(Default, Clone)]
struct WeekBucket {
    sessions: usize,
    typed: i64,
    queued: i64,
    corr: i64,
    labeled_msgs: i64,
    intr: i64,
    long_sessions: usize,
}

impl WeekBucket {
    fn msgs(&self) -> i64 {
        self.typed + self.queued
    }

    /// Compute the exact 4 SPEC §3.4/§3.5/§3.9 agent metrics (no `cache` metric!).
    fn metric(&self, agent_id: &str, key: &str) -> Option<f64> {
        let msgs = self.msgs();
        match key {
            "corr10" => {
                if msgs > 0 {
                    Some(round2((self.corr as f64 / msgs as f64) * 10.0))
                } else {
                    None
                }
            }
            "intr10" => {
                if matches!(agent_id, "antigravity" | "cursor" | "grok" | "opencode") {
                    None
                } else if msgs > 0 {
                    Some(round2((self.intr as f64 / msgs as f64) * 10.0))
                } else {
                    None
                }
            }
            "queued_pct" => {
                if agent_id == "claude-code" {
                    if msgs > 0 {
                        Some(((self.queued as f64 / msgs as f64) * 100.0).round())
                    } else {
                        None
                    }
                } else {
                    None
                }
            }
            "long_pct" => {
                if self.sessions > 0 {
                    Some(((self.long_sessions as f64 / self.sessions as f64) * 100.0).round())
                } else {
                    None
                }
            }
            _ => None,
        }
    }
}

#[derive(Default, Clone)]
pub struct SessionWindowStats {
    pub typed: i64,
    pub queued: i64,
    pub corr: i64,
    pub labeled: i64,
    pub intr: i64,
    pub bins: HashSet<i64>,
    pub last_event_ms: i64,
    /// The same counts split by local calendar day (`YYYY-MM-DD`), for the task board's day rows.
    pub days: BTreeMap<String, DayCounts>,
}

#[derive(Default, Clone)]
pub struct DayCounts {
    pub typed: i64,
    pub queued: i64,
    pub corr: i64,
    pub intr: i64,
    pub bins: HashSet<i64>,
}

impl DayCounts {
    pub fn human_msgs(&self) -> i64 {
        self.typed + self.queued
    }
}

impl SessionWindowStats {
    pub fn human_msgs(&self) -> i64 {
        self.typed + self.queued
    }
}

pub struct WindowAnalyticsBundle {
    pub presence: PresenceSummary,
    pub baseline: BaselineCheckup,
    pub role_you_hours: HashMap<String, f64>,
    pub role_you_bins: HashMap<String, usize>,
    pub active_session_ids: HashSet<String>,
    pub session_window_stats: HashMap<String, SessionWindowStats>,
    pub folder_rows: Vec<FolderTraceRow>,
    pub auto_only_folders: Vec<AutoOnlyFolderRow>,
    pub featured_contrast: Option<ContrastReviewPair>,
}

impl Store {
    /// Compute homepage analytics for the trailing `window_days` local calendar days up to now.
    pub fn compute_window_analytics(
        &self,
        window_days: i64,
        all_sessions: &[SessionRecord],
        tax_rows: &[RoleTaxonomyItem],
    ) -> Result<WindowAnalyticsBundle, StoreError> {
        let end_ms = now_ms();
        let win = window_days.max(1);
        let today = Local
            .timestamp_millis_opt(end_ms)
            .single()
            .map(|dt| dt.date_naive())
            .unwrap_or_else(|| Local::now().date_naive());
        let win_start_ms = local_midnight_ms(today - Duration::days(win - 1));
        self.compute_window_analytics_range(win_start_ms, end_ms, win, all_sessions, tax_rows)
    }

    /// Parameterized single-truth analytics engine for any explicit `[win_start_ms, end_ms)` window.
    /// Implements SPEC §3.1–§3.9 strictly:
    /// - per-message `ts_ms` attribution (never whole-session `ended_at_ms`),
    /// - cross-batch query-time fork deduplication attributed to earliest-started session,
    /// - single canonical correction function (with `message_labels` override when available),
    /// - 4-week calendar baseline (min 50 msgs/wk, min 2 eligible baseline weeks),
    /// - Simpson-safe per-Agent `2–5 / 6–20 / 21+` length-friction excluding each session's 1st msg,
    /// - honest `AiText::not_generated()` envelopes for all AI-authored fields.
    pub fn compute_window_analytics_range(
        &self,
        win_start_ms: i64,
        end_ms: i64,
        window_days: i64,
        all_sessions: &[SessionRecord],
        tax_rows: &[RoleTaxonomyItem],
    ) -> Result<WindowAnalyticsBundle, StoreError> {
        let day_ms = 24_i64 * 3600 * 1000;
        let week_ms = 7 * day_ms;
        let win = window_days.max(1);

        // Baseline grid: always 4 contiguous 7-day calendar weeks right before the current 7-day window.
        let end_date = Local
            .timestamp_millis_opt(end_ms.saturating_sub(1))
            .single()
            .map(|dt| dt.date_naive())
            .unwrap_or_else(|| Local::now().date_naive());
        let current_week_start = if win == WINDOW_DAYS {
            win_start_ms
        } else {
            local_midnight_ms(end_date - Duration::days(WINDOW_DAYS - 1))
        };
        let base_start_ms = current_week_start - (BASE_WEEKS as i64) * week_ms;
        let weeks: [(i64, i64); 5] = [
            (base_start_ms, base_start_ms + week_ms),
            (base_start_ms + week_ms, base_start_ms + 2 * week_ms),
            (base_start_ms + 2 * week_ms, base_start_ms + 3 * week_ms),
            (base_start_ms + 3 * week_ms, current_week_start),
            (current_week_start, end_ms),
        ];
        let chart_start_ms = local_midnight_ms(end_date - Duration::days(WINDOW_DAYS - 1));
        let query_start_ms = win_start_ms.min(base_start_ms).min(chart_start_ms);

        let rules = self.load_auto_prompt_rules();
        let message_labels = self.load_all_message_labels().unwrap_or_default();

        // 1. Index interactive sessions & count automated runs overlapping [win_start_ms, end_ms)
        let mut sess_by_id: HashMap<&str, &SessionRecord> = HashMap::new();
        let mut auto_breakdown = AutoRunBreakdown::default();
        let mut auto_by_dir: HashMap<String, usize> = HashMap::new();
        let mut data_through_ms = 0i64;

        for s in all_sessions {
            if s.ended_at_ms > data_through_ms && s.ended_at_ms <= end_ms {
                data_through_ms = s.ended_at_ms;
            }
            if s.ended_at_ms < query_start_ms || s.started_at_ms >= end_ms {
                continue;
            }
            if is_interactive_session(s) && s.auto_kind.is_empty() {
                sess_by_id.insert(s.session_id.as_str(), s);
            } else if s.ended_at_ms >= win_start_ms
                && s.started_at_ms < end_ms
                && s.session_kind != "noise"
                && (s.is_subagent || s.session_kind != "interactive" || !s.auto_kind.is_empty())
            {
                auto_breakdown.total += 1;
                let dir_raw = s.directory.as_deref().unwrap_or("");
                let is_tmp = is_tmp_workspace_dir(dir_raw);
                let bucket_key: &str = match s.auto_kind.as_str() {
                    "cross_review" => {
                        auto_breakdown.cross_review += 1;
                        if s.agent_id == "antigravity" && is_tmp {
                            auto_breakdown.cross_review_ag_tmp += 1;
                        }
                        "cross_review"
                    }
                    "exec" => {
                        auto_breakdown.cross_review += 1;
                        auto_breakdown.cross_review_codex_exec += 1;
                        "exec"
                    }
                    "guardian" => {
                        auto_breakdown.guardian += 1;
                        "guardian"
                    }
                    "scheduled" => {
                        auto_breakdown.scheduled += 1;
                        "scheduled"
                    }
                    "subagent" => {
                        auto_breakdown.subagent += 1;
                        "subagent"
                    }
                    _ => {
                        if s.is_subagent || s.session_kind == "subagent" {
                            auto_breakdown.subagent += 1;
                            "subagent"
                        } else {
                            auto_breakdown.other += 1;
                            "other"
                        }
                    }
                };
                *auto_breakdown
                    .by_kind
                    .entry(bucket_key.to_string())
                    .or_insert(0) += 1;

                let dir_key = if is_tmp {
                    "临时目录（Agent 调起）".to_string()
                } else if !dir_raw.is_empty() {
                    shorten_home_dir(dir_raw)
                } else {
                    "(无目录)".to_string()
                };
                *auto_by_dir.entry(dir_key).or_insert(0) += 1;

                if let Some(parent_prefix) = extract_uuid_prefix8(dir_raw) {
                    *auto_breakdown.derived_by.entry(parent_prefix).or_insert(0) += 1;
                }
            }
        }

        // 2. First non-injected human message timestamp per interactive session (1st msg never counts as correction!)
        let mut first_human_ts: HashMap<String, i64> = HashMap::new();
        {
            let mut stmt = self.conn_ref().prepare(
                "SELECT e.session_id, MIN(e.ts_ms)
                 FROM events_core e
                 JOIN sessions s ON s.session_id = e.session_id
                 WHERE s.session_kind = 'interactive'
                   AND s.is_subagent = 0
                   AND s.auto_kind = ''
                   AND e.kind = 'user'
                   AND COALESCE(e.user_origin, 'typed') != 'injected'
                   AND e.ts_ms > 0
                 GROUP BY e.session_id",
            )?;
            let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
            for r in rows.flatten() {
                first_human_ts.insert(r.0, r.1);
            }
        }

        // 3. Single deterministic event pass across [query_start_ms, end_ms)
        // Ordered by (ts_ms ASC, started_at_ms ASC, session_id ASC, seq ASC) so fork duplicates
        // are deterministically attributed to the earliest-started session (SPEC §3.2 #3, D4).
        let mut you_bins_win: HashSet<i64> = HashSet::new();
        let mut ai_bins_win: HashMap<i64, HashSet<String>> = HashMap::new();
        let mut day_you_bins: HashMap<String, HashSet<i64>> = HashMap::new();
        let mut day_ai_bins: HashMap<String, HashSet<i64>> = HashMap::new();
        let mut role_you_bins_map: HashMap<String, HashSet<i64>> = HashMap::new();
        let mut sess_win_stats: HashMap<String, SessionWindowStats> = HashMap::new();
        let mut active_sessions_in_win: HashSet<String> = HashSet::new();

        let mut by_agent_weeks: HashMap<String, [WeekBucket; 5]> = HashMap::new();
        let mut active_sessions_by_week: [HashSet<String>; 5] = Default::default();

        let mut seen_all_ev: HashSet<(String, i64, String, String)> = HashSet::new();
        let mut seen_human: HashSet<(String, i64, String)> = HashSet::new();
        let mut seen_intr: HashSet<(String, i64)> = HashSet::new();
        let mut excluded_injected: BTreeMap<String, usize> = BTreeMap::new();
        let mut excluded_duplicate: BTreeMap<String, usize> = BTreeMap::new();
        let mut labeled_human_in_win = 0usize;

        {
            let mut stmt = self.conn_ref().prepare(
                "SELECT e.event_id, e.session_id, e.agent_id, e.ts_ms, e.kind,
                        e.short_summary, e.tool_name, e.user_origin
                 FROM events_core e
                 JOIN sessions s ON s.session_id = e.session_id
                 WHERE s.session_kind = 'interactive'
                   AND s.is_subagent = 0
                   AND s.auto_kind = ''
                   AND e.ts_ms >= ?1
                   AND e.ts_ms < ?2
                 ORDER BY e.ts_ms ASC, s.started_at_ms ASC, e.session_id ASC, e.seq ASC",
            )?;
            let rows = stmt.query_map([query_start_ms, end_ms], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, Option<String>>(6)?,
                    r.get::<_, Option<String>>(7)?,
                ))
            })?;

            for row in rows.flatten() {
                let (event_id, sid, agent_id, ts_ms, kind, summary, tool_name, user_origin) = row;
                let Some(sess) = sess_by_id.get(sid.as_str()).copied() else {
                    continue;
                };
                if ts_ms <= 0 {
                    continue;
                }
                let in_win = ts_ms >= win_start_ms && ts_ms < end_ms;
                let in_chart = ts_ms >= chart_start_ms && ts_ms < end_ms;
                let wk_idx = weeks.iter().position(|&(a, b)| ts_ms >= a && ts_ms < b);
                let bin = ts_ms / BIN_MS;
                let p200 = first_n_chars(&summary, 200);

                // D3: exclude injected non-human messages from all human counts, presence, and AI-running bins
                // (keep `user_origin == "queued"` human-pasted mid-turn interjections intact).
                let is_injected_user = kind == "user"
                    && (user_origin.as_deref() == Some("injected")
                        || (user_origin.as_deref() != Some("queued")
                            && rules.is_injected_user_text(&summary)));
                if is_injected_user {
                    if in_win {
                        *excluded_injected.entry(agent_id).or_insert(0) += 1;
                    }
                    continue;
                }

                // Dedup ALL non-injected events across forks for `AI 在跑` & concurrency (SPEC §3.2 #3)
                if seen_all_ev.insert((agent_id.clone(), ts_ms, kind.clone(), p200.clone())) {
                    if in_win {
                        ai_bins_win.entry(bin).or_default().insert(sid.clone());
                    }
                    if in_chart {
                        let dkey = format_local_md(ts_ms);
                        day_ai_bins.entry(dkey).or_default().insert(bin);
                    }
                }

                if kind == "user" {
                    // D4: cross-batch fork deduplication for human messages
                    if !seen_human.insert((agent_id.clone(), ts_ms, p200)) {
                        if in_win {
                            *excluded_duplicate.entry(agent_id).or_insert(0) += 1;
                        }
                        continue;
                    }

                    let is_queued = user_origin.as_deref() == Some("queued")
                        || tool_name.as_deref() == Some("queued");
                    let is_first = first_human_ts
                        .get(&sid)
                        .map(|&ft| ts_ms == ft)
                        .unwrap_or(false);
                    let (is_corr, is_labeled) = if is_first {
                        (false, message_labels.contains_key(&event_id))
                    } else if let Some((lbl, _src)) = message_labels.get(&event_id) {
                        (lbl == "correction", true)
                    } else {
                        (is_correction_text(&summary), false)
                    };

                    if let Some(wi) = wk_idx {
                        active_sessions_by_week[wi].insert(sid.clone());
                        let wb = &mut by_agent_weeks.entry(agent_id.clone()).or_default()[wi];
                        if is_queued {
                            wb.queued += 1;
                        } else {
                            wb.typed += 1;
                        }
                        if is_corr {
                            wb.corr += 1;
                        }
                        if is_labeled {
                            wb.labeled_msgs += 1;
                        }
                    }

                    if in_win {
                        active_sessions_in_win.insert(sid.clone());
                        you_bins_win.insert(bin);
                        if is_labeled {
                            labeled_human_in_win += 1;
                        }
                        let rid = Self::effective_role_id_for_session(sess, tax_rows);
                        role_you_bins_map.entry(rid).or_default().insert(bin);
                        let st = sess_win_stats.entry(sid.clone()).or_default();
                        if is_queued {
                            st.queued += 1;
                        } else {
                            st.typed += 1;
                        }
                        if is_corr {
                            st.corr += 1;
                        }
                        if is_labeled {
                            st.labeled += 1;
                        }
                        st.bins.insert(bin);
                        if ts_ms > st.last_event_ms {
                            st.last_event_ms = ts_ms;
                        }
                        let dc = st.days.entry(format_local_ymd(ts_ms)).or_default();
                        if is_queued {
                            dc.queued += 1;
                        } else {
                            dc.typed += 1;
                        }
                        if is_corr {
                            dc.corr += 1;
                        }
                        dc.bins.insert(bin);
                    }
                    if in_chart {
                        let dkey = format_local_md(ts_ms);
                        day_you_bins.entry(dkey).or_default().insert(bin);
                    }
                } else if is_user_interrupt_text(&summary)
                    && seen_intr.insert((agent_id.clone(), ts_ms))
                {
                    if let Some(wi) = wk_idx {
                        let wb = &mut by_agent_weeks.entry(agent_id.clone()).or_default()[wi];
                        wb.intr += 1;
                    }
                    if in_win {
                        let st = sess_win_stats.entry(sid.clone()).or_default();
                        st.intr += 1;
                        st.days.entry(format_local_ymd(ts_ms)).or_default().intr += 1;
                        if ts_ms > st.last_event_ms {
                            st.last_event_ms = ts_ms;
                        }
                    }
                }
            }
        }

        // Populate weekly active session counts & lifetime long-session counts (SPEC §3.3)
        for (wi, ids) in active_sessions_by_week.iter().enumerate() {
            for sid in ids {
                if let Some(sess) = sess_by_id.get(sid.as_str()) {
                    let wb = &mut by_agent_weeks.entry(sess.agent_id.clone()).or_default()[wi];
                    wb.sessions += 1;
                    if (sess.turn_count + sess.queued_count) > LONG_SESSION_MSGS {
                        wb.long_sessions += 1;
                    }
                }
            }
        }

        // 4. Aggregate window totals
        let mut interactive_in_win: Vec<&SessionRecord> = active_sessions_in_win
            .iter()
            .filter_map(|sid| sess_by_id.get(sid.as_str()).copied())
            .collect();
        interactive_in_win.sort_by_key(|a| std::cmp::Reverse(a.ended_at_ms));

        let mut by_agent_map: HashMap<String, usize> = HashMap::new();
        let mut typed_msgs = 0i64;
        let mut queued_msgs = 0i64;
        for s in &interactive_in_win {
            *by_agent_map.entry(s.agent_id.clone()).or_insert(0) += 1;
            if let Some(st) = sess_win_stats.get(&s.session_id) {
                typed_msgs += st.typed;
                queued_msgs += st.queued;
            }
        }
        let total_msgs = typed_msgs + queued_msgs;

        let recent_30m_cutoff = end_ms - 30 * 60 * 1000;
        let recent_30m_set: HashSet<&str> = ai_bins_win
            .iter()
            .filter(|&(&bk, _)| bk * BIN_MS >= recent_30m_cutoff)
            .flat_map(|(_, ids)| ids.iter().map(|s| s.as_str()))
            .collect();
        let recent_30m = recent_30m_set.len();

        let you_hours = round1(you_bins_win.len() as f64 / 6.0);
        let ai_hours = round1(ai_bins_win.len() as f64 / 6.0);
        let (concurrency_avg, concurrency_max) = if ai_bins_win.is_empty() {
            (0.0, 0)
        } else {
            let sum: usize = ai_bins_win.values().map(|set| set.len()).sum();
            let max = ai_bins_win.values().map(|set| set.len()).max().unwrap_or(0);
            (round1(sum as f64 / ai_bins_win.len() as f64), max)
        };

        // Exact 7 consecutive local calendar days ending on `end_date`
        let mut daily_bars = Vec::with_capacity(WINDOW_DAYS as usize);
        for offset in (0..WINDOW_DAYS).rev() {
            let d = end_date - Duration::days(offset);
            let label = d.format("%m-%d").to_string();
            let yh = round1(day_you_bins.get(&label).map(|s| s.len()).unwrap_or(0) as f64 / 6.0);
            let ah = round1(day_ai_bins.get(&label).map(|s| s.len()).unwrap_or(0) as f64 / 6.0);
            daily_bars.push(DailyPresenceBar {
                day: label,
                you_h: yh,
                ai_h: ah,
            });
        }

        let mut by_agent: Vec<(String, usize)> = by_agent_map.into_iter().collect();
        by_agent.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

        let role_you_bins: HashMap<String, usize> = role_you_bins_map
            .iter()
            .map(|(k, v)| (k.clone(), v.len()))
            .collect();
        let role_you_hours: HashMap<String, f64> = role_you_bins_map
            .into_iter()
            .map(|(k, v)| (k, round1(v.len() as f64 / 6.0)))
            .collect();

        // 5. Folder trace rows: exact Agent directories, no merging worktrees (SPEC §2, §7.2)
        let mut by_folder: HashMap<String, (String, Option<String>, Vec<&SessionRecord>)> =
            HashMap::new();
        for s in &interactive_in_win {
            let (tid, fname, fpath) = derive_task_folder(s);
            let entry = by_folder
                .entry(tid)
                .or_insert_with(|| (fname, fpath, Vec::new()));
            entry.2.push(s);
        }

        let mut interactive_dir_keys: HashSet<String> = HashSet::new();
        let mut folder_rows: Vec<FolderTraceRow> = by_folder
            .into_iter()
            .map(|(tid, (fname, fpath, mut list))| {
                list.sort_by_key(|a| std::cmp::Reverse(a.ended_at_ms));
                let display_dir = fpath
                    .as_deref()
                    .map(shorten_home_dir)
                    .unwrap_or_else(|| "(无目录)".into());
                interactive_dir_keys.insert(display_dir.clone());
                let auto_count = auto_by_dir.get(&display_dir).copied().unwrap_or(0);
                let mut ag_set: Vec<String> = Vec::new();
                let mut turns = 0i64;
                let mut queued = 0i64;
                let mut corr = 0i64;
                let mut labeled = 0i64;
                let mut intr = 0i64;
                let mut dir_bins: HashSet<i64> = HashSet::new();
                for s in &list {
                    if !ag_set.contains(&s.agent_id) {
                        ag_set.push(s.agent_id.clone());
                    }
                    if let Some(st) = sess_win_stats.get(&s.session_id) {
                        turns += st.typed;
                        queued += st.queued;
                        corr += st.corr;
                        labeled += st.labeled;
                        intr += st.intr;
                        dir_bins.extend(st.bins.iter().copied());
                    }
                }
                ag_set.sort();
                let last_ms = list.first().map(|s| s.ended_at_ms).unwrap_or(0);
                let you_h = round1(dir_bins.len() as f64 / 6.0);
                let recent_sessions = list
                    .iter()
                    .take(3)
                    .map(|s| {
                        let w_msgs = sess_win_stats
                            .get(&s.session_id)
                            .map(|st| st.human_msgs())
                            .unwrap_or(s.turn_count + s.queued_count);
                        FolderRecentSession {
                            session_id: s.session_id.clone(),
                            agent_id: s.agent_id.clone(),
                            goal: clean_display_text(&s.clean_goal, 78),
                            turns: w_msgs,
                            last_ms: s.ended_at_ms,
                            last_label: format_local_md_hm(s.ended_at_ms),
                        }
                    })
                    .collect();

                let total_f_msgs = turns + queued;
                let corrections_source = if total_f_msgs > 0 && labeled * 2 >= total_f_msgs {
                    "label".to_string()
                } else {
                    "keyword".to_string()
                };

                FolderTraceRow {
                    is_folderless: tid.starts_with("role:"),
                    task_id: tid,
                    display_dir,
                    folder_name: fname,
                    session_count: list.len(),
                    auto_count,
                    agent_ids: ag_set,
                    turns,
                    queued,
                    corr,
                    corrections_source,
                    intr,
                    you_h,
                    last_ms,
                    last_label: format_local_md_hm(last_ms),
                    recent_sessions,
                }
            })
            .collect();
        folder_rows.sort_by(|a, b| {
            a.is_folderless
                .cmp(&b.is_folderless)
                .then_with(|| b.you_h.total_cmp(&a.you_h))
                .then_with(|| b.session_count.cmp(&a.session_count))
                .then_with(|| b.last_ms.cmp(&a.last_ms))
        });

        let mut auto_only_folders: Vec<AutoOnlyFolderRow> = auto_by_dir
            .into_iter()
            .filter(|(dir, runs)| *runs > 0 && !interactive_dir_keys.contains(dir))
            .map(|(dir, runs)| AutoOnlyFolderRow { dir, runs })
            .collect();
        auto_only_folders.sort_by(|a, b| b.runs.cmp(&a.runs).then_with(|| a.dir.cmp(&b.dir)));

        // 6. 4-Week Personal Baseline Checkup + Simpson-safe per-Agent length_friction detector
        let all_5w_session_ids: HashSet<String> = active_sessions_by_week
            .iter()
            .flat_map(|set| set.iter().cloned())
            .collect();
        let mut baseline = self.compute_baseline_checkup(
            &by_agent_weeks,
            &all_5w_session_ids,
            &sess_by_id,
            &sess_win_stats,
            &message_labels,
        );
        baseline
            .findings
            .extend(auto_runs_finding(&auto_breakdown, win));
        baseline.findings.truncate(FINDINGS_MAX);

        // 7. Featured contrasting pair ("坎坷 vs 较顺", SPEC §3.7: bad >= 20, good >= 8)
        let featured_contrast = self
            .pick_contrast_review_pair_with_thresholds(
                &interactive_in_win,
                &sess_win_stats,
                None,
                REVIEW_BAD_MIN,
                REVIEW_GOOD_MIN,
            )
            .ok()
            .flatten();

        // 8. 「需要你看一眼」 (code-picked, code-worded) + flat facts placeholder map.
        // There is no code-written brief: the brief comes only from J2 and is hidden until then (SPEC §9 #13).
        // SPEC §2: the review item names the task each session was grouped into; the first card wins.
        let mut task_of: HashMap<String, String> = HashMap::new();
        for card in self.list_ai_task_card_records()? {
            for sid in card.session_ids {
                task_of.entry(sid).or_insert_with(|| card.title.clone());
            }
        }
        let first3 =
            Self::build_first3_items(&featured_contrast, &baseline, win_start_ms, &task_of);

        let mut facts: BTreeMap<String, serde_json::Value> = BTreeMap::new();
        facts.insert("window_days".into(), win.into());
        facts.insert("you_h".into(), you_hours.into());
        facts.insert("ai_h".into(), ai_hours.into());
        facts.insert("conc_avg".into(), concurrency_avg.into());
        facts.insert("conc_max".into(), (concurrency_max as i64).into());
        facts.insert("sessions".into(), (interactive_in_win.len() as i64).into());
        facts.insert("human_msgs".into(), total_msgs.into());
        facts.insert("typed_msgs".into(), typed_msgs.into());
        facts.insert("queued_msgs".into(), queued_msgs.into());
        facts.insert("auto_runs".into(), (auto_breakdown.total as i64).into());

        let label_coverage_pct = if total_msgs > 0 {
            ((labeled_human_in_win as f64 / total_msgs as f64) * 100.0).round() as u8
        } else {
            0
        };

        let notes = OverviewNotes {
            excluded: ExcludedCounts {
                injected: excluded_injected,
                duplicate: excluded_duplicate,
                auto: auto_breakdown.total,
            },
            label_coverage_pct,
            data_through_ms: if data_through_ms > 0 {
                data_through_ms
            } else {
                end_ms
            },
        };

        let presence = PresenceSummary {
            window_days: win,
            start_ms: win_start_ms,
            end_ms,
            tz: local_tz_label(end_ms),
            window_start_label: format_local_md(win_start_ms),
            window_end_label: format_local_md_hm(end_ms),
            you_hours,
            ai_hours,
            concurrency_avg,
            concurrency_max,
            interactive_sessions: interactive_in_win.len(),
            by_agent,
            typed_msgs,
            queued_msgs,
            total_msgs,
            recent_30m_sessions: recent_30m,
            daily_bars,
            auto_breakdown,
            brief_ai: AiText::not_generated(),
            first3,
            facts,
            notes,
        };

        Ok(WindowAnalyticsBundle {
            presence,
            baseline,
            role_you_hours,
            role_you_bins,
            active_session_ids: active_sessions_in_win,
            session_window_stats: sess_win_stats,
            folder_rows,
            auto_only_folders,
            featured_contrast,
        })
    }

    /// 「需要你看一眼」 (SPEC §2): code picks and words at most `ATTENTION_MAX` items, in order —
    /// the review pair, then judged vital deviations (told once, in the matching detector's words),
    /// then the remaining detectors. Memory is not an attention item; the page shows it separately.
    fn build_first3_items(
        featured_contrast: &Option<ContrastReviewPair>,
        baseline: &BaselineCheckup,
        win_start_ms: i64,
        task_of: &HashMap<String, String>,
    ) -> Vec<First3Item> {
        let mut out = Vec::with_capacity(ATTENTION_MAX);

        // 1. Review pair: whole-session numbers; a session that started before the window carries its dates.
        if let Some(pair) = featured_contrast {
            let (b, g) = (&pair.bad, &pair.good);
            let span = |s: &SessionStripData| {
                if s.start_ms < win_start_ms {
                    format!(
                        "（{} 至 {}）",
                        format_local_md(s.start_ms),
                        format_local_md(s.end_ms)
                    )
                } else {
                    String::new()
                }
            };
            let good_where = match task_of.get(&g.session_id) {
                Some(t) => format!("在「{}」，", clamp_chars(t, 18)),
                None => " ".into(),
            };
            out.push(First3Item {
                kind: "review".into(),
                title: match task_of.get(&b.session_id) {
                    Some(t) => format!("「{}」里有一条会话值得复盘", clamp_chars(t, 24)),
                    None => format!("值得复盘：「{}」", clamp_chars(&b.title, 24)),
                },
                detail: format!(
                    "{} 句里 {} 句是插话，按了 {} 次 Esc{}。对照的较顺那条{}{} 句，插话 {}，Esc {} 次{}。",
                    b.human_msgs,
                    b.queued_msgs,
                    b.intr_count,
                    span(b),
                    good_where,
                    g.human_msgs,
                    g.queued_msgs,
                    g.intr_count,
                    span(g)
                ),
                link: format!("#review/{}/{}", b.session_id, g.session_id),
            });
        }

        // 2. Judged deviations only (`rough` keyword corrections never get here): worse-direction ones
        // first, then by size. Size alone misleads on flat bands (0–0, 100–100) from uniform weeks.
        let mut used_detectors: Vec<&str> = Vec::new();
        let mut deviations: Vec<(bool, f64, First3Item)> = Vec::new();
        for card in &baseline.agent_cards {
            for v in &card.vitals {
                let high = v.flag == "high";
                if !high && v.flag != "low" {
                    continue;
                }
                let (Some(val), Some(lo), Some(hi)) = (v.value, v.band_min, v.band_max) else {
                    continue;
                };
                let size = if high {
                    val / hi.max(0.01)
                } else {
                    lo / val.max(0.01)
                };
                // ponytail: one detector restates one vital today; make this a table if a second appears.
                let detector = (card.agent_id == "claude-code" && v.key == "queued_pct")
                    .then(|| {
                        baseline
                            .findings
                            .iter()
                            .find(|f| f.detector == "queued_share")
                    })
                    .flatten();
                let item = match detector {
                    Some(f) => {
                        used_detectors.push("queued_share");
                        First3Item {
                            kind: "vital".into(),
                            title: f.title.clone(),
                            detail: f.body.clone(),
                            link: "#vitals".into(),
                        }
                    }
                    None => {
                        let fmt = |x: f64| format_vital_val(x, v.decimals, &v.unit);
                        First3Item {
                            kind: "vital".into(),
                            title: format!(
                                "{} 的{}{}常态",
                                card.label,
                                v.label,
                                if high { "高于" } else { "低于" }
                            ),
                            detail: format!(
                                "本周 {}，平时 {}–{}。",
                                fmt(val),
                                format_vital_val(lo, v.decimals, ""),
                                fmt(hi)
                            ),
                            link: "#vitals".into(),
                        }
                    }
                };
                let worse = high && v.worse_when == "up";
                deviations.push((worse, size, item));
            }
        }
        deviations.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.total_cmp(&a.1)));
        out.extend(deviations.into_iter().map(|(_, _, item)| item));

        // 3. Remaining detectors.
        out.extend(
            baseline
                .findings
                .iter()
                .filter(|f| !used_detectors.contains(&f.detector.as_str()))
                .map(|f| First3Item {
                    kind: "finding".into(),
                    title: f.title.clone(),
                    detail: f.body.clone(),
                    link: String::new(),
                }),
        );

        out.truncate(ATTENTION_MAX);
        out
    }

    fn compute_baseline_checkup(
        &self,
        by_agent_weeks: &HashMap<String, [WeekBucket; 5]>,
        all_5w_session_ids: &HashSet<String>,
        sess_by_id: &HashMap<&str, &SessionRecord>,
        sess_win_stats: &HashMap<String, SessionWindowStats>,
        message_labels: &HashMap<String, (String, String)>,
    ) -> BaselineCheckup {
        // Order agents: prefer claude-code, antigravity, codex (only if active in current week or baseline)
        let mut agent_order: Vec<String> = Vec::new();
        for pref in ["claude-code", "antigravity", "codex"] {
            if by_agent_weeks
                .get(pref)
                .map(|w| w[4].sessions > 0)
                .unwrap_or(false)
            {
                agent_order.push(pref.to_string());
            }
        }
        for (aid, w) in by_agent_weeks {
            if !agent_order.contains(aid) && w[4].sessions > 0 {
                agent_order.push(aid.clone());
            }
        }
        agent_order.truncate(3);

        let (win_msgs, win_labeled) = by_agent_weeks
            .values()
            .fold((0, 0), |(m, l), w| (m + w[4].msgs(), l + w[4].labeled_msgs));
        let labels_cover_window = win_msgs > 0 && win_labeled * 2 >= win_msgs;

        struct VitalSpec {
            key: &'static str,
            label: &'static str,
            subtitle: &'static str,
            unit: &'static str,
            dec: u8,
            worse: &'static str, // "up" | "neutral"
        }
        // Exact 4 SPEC §3.4/§3.5/§7.2 vitals (NO `cache` metric!)
        const SPECS: &[VitalSpec] = &[
            VitalSpec {
                key: "corr10",
                label: "纠偏",
                subtitle: "每 10 句",
                unit: "",
                dec: 2,
                worse: "up",
            },
            VitalSpec {
                key: "intr10",
                label: "打断（Esc）",
                subtitle: "每 10 句",
                unit: "",
                dec: 2,
                worse: "up",
            },
            VitalSpec {
                key: "queued_pct",
                label: "插话占比",
                subtitle: "它干活时你说的",
                unit: "%",
                dec: 0,
                worse: "up",
            },
            VitalSpec {
                key: "long_pct",
                label: "长会话占比",
                subtitle: "超过 20 句",
                unit: "%",
                dec: 0,
                worse: "neutral",
            },
        ];

        let mut agent_cards = Vec::new();
        let mut cc_queued_high = false;

        for aid in &agent_order {
            let Some(weeks) = by_agent_weeks.get(aid) else {
                continue;
            };
            let cur = &weeks[4];
            let cur_msgs = cur.msgs();
            let sample_sufficient = cur_msgs >= MIN_WEEK_MSGS;
            let corr_is_labeled = cur_msgs > 0 && cur.labeled_msgs * 2 >= cur_msgs;

            let mut vitals = Vec::with_capacity(SPECS.len());
            for sp in SPECS {
                let val_opt = cur.metric(aid, sp.key);
                let base_vals: Vec<f64> = weeks[..BASE_WEEKS]
                    .iter()
                    .filter(|w| w.msgs() >= MIN_WEEK_MSGS)
                    .filter_map(|w| w.metric(aid, sp.key))
                    .collect();
                let band = if base_vals.len() >= MIN_BASE_WEEKS {
                    let lo = base_vals.iter().copied().fold(f64::INFINITY, f64::min);
                    let hi = base_vals.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                    Some((lo, hi))
                } else {
                    None
                };

                let Some(val) = val_opt else {
                    vitals.push(VitalMetricRow {
                        key: sp.key.into(),
                        label: sp.label.into(),
                        subtitle: sp.subtitle.into(),
                        unit: sp.unit.into(),
                        decimals: sp.dec,
                        value: None,
                        band_min: None,
                        band_max: None,
                        flag: "not_recorded".into(),
                        worse_when: sp.worse.into(),
                        source: None,
                        band_text: String::new(),
                    });
                    continue;
                };

                // Keyword-estimated corrections are never compared with a range (SPEC §3.5 rule 7):
                // about half the keyword hits are false, so no band, no high/low, no colour until J1 labels.
                let rough = sp.key == "corr10" && !corr_is_labeled;
                let band = if rough { None } else { band };
                let flag = if !sample_sufficient {
                    "low_sample"
                } else if rough {
                    "rough"
                } else if let Some((lo, hi)) = band {
                    if val > hi * (1.0 + FLAG_MARGIN) && (val - hi).abs() > 0.01 {
                        "high"
                    } else if val > hi && (val - hi).abs() > 0.01 {
                        "slightly_high"
                    } else if val < lo * (1.0 - FLAG_MARGIN) && (lo - val).abs() > 0.01 {
                        "low"
                    } else if val < lo && (lo - val).abs() > 0.01 {
                        "slightly_low"
                    } else {
                        "normal"
                    }
                } else {
                    "no_baseline"
                };

                if aid == "claude-code" && sp.key == "queued_pct" && flag == "high" {
                    cc_queued_high = true;
                }

                let band_text = match band {
                    // Unit once, at the end: 「平时 14–25%」.
                    Some((lo, hi)) => format!(
                        "平时 {}–{}",
                        format_vital_val(lo, sp.dec, ""),
                        format_vital_val(hi, sp.dec, sp.unit)
                    ),
                    None => String::new(),
                };

                let source = if sp.key == "corr10" {
                    Some(if corr_is_labeled { "label" } else { "keyword" }.into())
                } else {
                    None
                };

                vitals.push(VitalMetricRow {
                    key: sp.key.into(),
                    label: sp.label.into(),
                    subtitle: sp.subtitle.into(),
                    unit: sp.unit.into(),
                    decimals: sp.dec,
                    value: Some(val),
                    band_min: band.map(|b| b.0),
                    band_max: band.map(|b| b.1),
                    flag: flag.into(),
                    worse_when: sp.worse.into(),
                    source,
                    band_text,
                });
            }

            agent_cards.push(AgentBaselineCard {
                agent_id: aid.clone(),
                label: agent_display_label(aid).to_string(),
                short_badge: agent_short_badge(aid).to_string(),
                sessions: cur.sessions,
                msgs: cur_msgs,
                typed_msgs: cur.typed,
                queued_msgs: cur.queued,
                corr_count: cur.corr,
                intr_count: cur.intr,
                sample_sufficient,
                // SPEC §5.1 & §9 #4: NEVER hardcode fake AI verdict prose!
                verdict: AiText::not_generated(),
                vitals,
            });
        }

        // ---- SPEC §3.6 Detectors ("你可能不知道", max 3, tips = AiText::not_generated()) ----
        let mut findings: Vec<BaselineFinding> = Vec::new();

        // Detector 1: `queued_share` (Claude Code queued_pct > band_max * 1.15)
        if cc_queued_high {
            if let Some(cc_weeks) = by_agent_weeks.get("claude-code") {
                let cur = &cc_weeks[4];
                if cur.msgs() > 0 && cur.queued > 0 {
                    let q_pct = ((cur.queued as f64 / cur.msgs() as f64) * 100.0).round() as i64;
                    let base_qs: Vec<f64> = cc_weeks[..BASE_WEEKS]
                        .iter()
                        .filter(|w| w.msgs() >= MIN_WEEK_MSGS)
                        .filter_map(|w| w.metric("claude-code", "queued_pct"))
                        .collect();
                    let range_str = if base_qs.len() >= MIN_BASE_WEEKS {
                        let lo = base_qs
                            .iter()
                            .copied()
                            .fold(f64::INFINITY, f64::min)
                            .round() as i64;
                        let hi = base_qs
                            .iter()
                            .copied()
                            .fold(f64::NEG_INFINITY, f64::max)
                            .round() as i64;
                        format!("平时 {}–{}%。", lo, hi)
                    } else {
                        String::new()
                    };
                    let top_q_sid = sess_win_stats
                        .iter()
                        .filter(|(sid, _)| {
                            sess_by_id
                                .get(sid.as_str())
                                .map(|s| s.agent_id == "claude-code")
                                .unwrap_or(false)
                        })
                        .max_by_key(|(_, st)| st.queued)
                        .map(|(sid, _)| sid.clone());
                    findings.push(BaselineFinding {
                        detector: "queued_share".into(),
                        title: format!("你在 Claude Code 里 {}% 的话，是它干活时插进去的", q_pct),
                        body: format!(
                            "{}本周你在 Claude Code 说了 {} 句，{} 句是插话。",
                            range_str,
                            cur.msgs(),
                            cur.queued
                        ),
                        tip: AiText::not_generated(),
                        evidence_session_ids: top_q_sid.into_iter().collect(),
                        agent_bars: vec![],
                        extra_note: None,
                    });
                }
            }
        }

        // Detector 2: `length_friction` (SPEC §3.6 exact algorithm!)
        // - Per Agent separately (NEVER pooled across agents!)
        // - Only sessions with >= 2 human messages
        // - 3 buckets: 2–5, 6–20, 21+
        // - Exclude 1st human message from BOTH numerator and denominator!
        // - Hide any Agent where ANY bucket has < LEN_MIN_SESSIONS (10) sessions!
        // Hidden until J1 labels cover the window: its numerator includes corrections, and
        // Antigravity's column could only come from keywords (SPEC §3.6).
        let (agent_bars, longest_sess) = if labels_cover_window {
            self.compute_length_friction_by_agent(all_5w_session_ids, sess_by_id, message_labels)
        } else {
            (Vec::new(), None)
        };
        if !agent_bars.is_empty() {
            let long_note = longest_sess.map(|(s, lifetime_msgs)| {
                format!(
                    "最长那条会话从 {} 到 {}，累计 {} 句。",
                    format_local_md(s.started_at_ms),
                    format_local_md(s.ended_at_ms),
                    lifetime_msgs
                )
            });
            let ev_sids: Vec<String> = longest_sess
                .map(|(s, _)| vec![s.session_id.clone()])
                .unwrap_or_default();
            findings.push(BaselineFinding {
                detector: "length_friction".into(),
                title: "长会话更容易出问题吗？要分 Agent 看".into(),
                body: "近 5 周每 10 句里的纠偏加打断，按会话长短分三档，每个 Agent 单独算。".into(),
                tip: AiText::not_generated(),
                evidence_session_ids: ev_sids,
                agent_bars,
                extra_note: long_note,
            });
        }

        BaselineCheckup {
            agent_cards,
            findings,
        }
    }

    fn compute_length_friction_by_agent<'a>(
        &self,
        session_ids_5w: &HashSet<String>,
        sess_by_id: &HashMap<&str, &'a SessionRecord>,
        message_labels: &HashMap<String, (String, String)>,
    ) -> (Vec<LengthAgentGroup>, Option<(&'a SessionRecord, i64)>) {
        // Per-agent buckets [2-5, 6-20, 21+] -> (sessions, denom_msgs_after_first, corr_plus_intr, labeled_msgs)
        let mut by_agent: HashMap<String, [(usize, i64, i64, i64); 3]> = HashMap::new();
        let mut longest: Option<(&'a SessionRecord, i64)> = None;

        let Ok(mut stmt) = self.conn_ref().prepare(
            "SELECT event_id, short_summary, user_origin
             FROM events_core
             WHERE session_id = ?1
               AND kind = 'user'
               AND COALESCE(user_origin, 'typed') != 'injected'
             ORDER BY ts_ms ASC, seq ASC",
        ) else {
            return (Vec::new(), None);
        };

        for sid in session_ids_5w {
            let Some(&sess) = sess_by_id.get(sid.as_str()) else {
                continue;
            };
            let user_rows: Vec<(String, String)> = stmt
                .query_map([sid], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                })
                .ok()
                .map(|rows| rows.flatten().collect())
                .unwrap_or_default();

            let total_human = user_rows.len() as i64;
            if longest.map(|(_, cur)| total_human > cur).unwrap_or(true) && total_human > 0 {
                longest = Some((sess, total_human));
            }
            if total_human < 2 {
                continue; // SPEC §3.6: 1-msg session cannot have a non-first correction
            }

            let bucket_idx = if total_human <= 5 {
                0
            } else if total_human <= 20 {
                1
            } else {
                2
            };

            // Exclude 1st human message from BOTH numerator and denominator!
            let mut corr_after_first = 0i64;
            let mut labeled_after_first = 0i64;
            for (eid, txt) in user_rows.iter().skip(1) {
                if let Some((lbl, _)) = message_labels.get(eid) {
                    labeled_after_first += 1;
                    if lbl == "correction" {
                        corr_after_first += 1;
                    }
                } else if is_correction_text(txt) {
                    corr_after_first += 1;
                }
            }
            let intr = if matches!(
                sess.agent_id.as_str(),
                "antigravity" | "cursor" | "grok" | "opencode"
            ) {
                0
            } else {
                sess.user_interrupt_count.max(0)
            };

            let entry = by_agent.entry(sess.agent_id.clone()).or_default();
            entry[bucket_idx].0 += 1;
            entry[bucket_idx].1 += total_human - 1;
            entry[bucket_idx].2 += corr_after_first + intr;
            entry[bucket_idx].3 += labeled_after_first;
        }

        let labels = ["2–5 句", "6–20 句", "21 句以上"];
        let mut groups = Vec::new();
        for aid in ["claude-code", "antigravity", "codex"] {
            let Some(arr) = by_agent.get(aid) else {
                continue;
            };
            // SPEC §3.6: hide any Agent where ANY bucket has < LEN_MIN_SESSIONS (10) sessions!
            if arr.iter().any(|x| x.0 < LEN_MIN_SESSIONS) {
                continue;
            }
            let total_sessions: usize = arr.iter().map(|x| x.0).sum();
            let total_denom: i64 = arr.iter().map(|x| x.1).sum();
            let total_labeled: i64 = arr.iter().map(|x| x.3).sum();
            let rough = total_denom == 0 || total_labeled * 2 < total_denom;
            let bars = arr
                .iter()
                .enumerate()
                .map(|(i, &(n, denom, fric, _))| LengthBucketBar {
                    label: labels[i].into(),
                    sessions: n,
                    friction_per_10: if denom > 0 {
                        round2((fric as f64 / denom as f64) * 10.0)
                    } else {
                        0.0
                    },
                })
                .collect();
            groups.push(LengthAgentGroup {
                agent_id: aid.to_string(),
                label: agent_display_label(aid).to_string(),
                total_sessions,
                rough,
                bars,
            });
        }

        (groups, longest)
    }

    /// Build a compressed 120-bin trajectory strip + up to 6 key-moment pins with `event_id` (SPEC §3.7, §7.3).
    pub fn build_session_strip(
        &self,
        sess: &SessionRecord,
        quality_class: &str,
        quality_label: &str,
    ) -> Result<SessionStripData, StoreError> {
        // The whole session: a cut read would pin a middle line as 收口 (sessions here reach ~4.7k events).
        // ponytail: one read up to 50k events; read the tail separately if a session ever outgrows it.
        let events = self.get_session_events(&sess.session_id, None, 50_000, 0)?;
        let mut lines = LineReader::new(self);
        let (task_id, _, fpath) = derive_task_folder(sess);
        let display_dir = fpath
            .as_deref()
            .map(shorten_home_dir)
            .unwrap_or_else(|| "(无目录)".into());

        let comp_pos = compressed_positions(&events);
        let total_span = comp_pos.last().copied().unwrap_or(1).max(1);
        let n_bins = STRIP_BINS;
        let mut strip_chars = vec!['.'; n_bins];
        let mut bins = vec![StripBinCell::default(); n_bins];

        let mut tool_calls = 0i64;
        let mut tool_errors = 0i64;
        let mut typed_msgs = 0i64;
        let mut queued_msgs = 0i64;
        let mut corr_count = 0i64;
        let mut intr_count = 0i64;

        struct MomentCandidate {
            msg_idx: usize,
            bin: usize,
            moment_kind: String, // "first" | "correction" | "interrupt" | "turn"
            kind: String,        // "U" | "Q" | "C" | "I"
            is_queued: bool,
            label_source: String,
            quote: String,
            event_id: String,
        }
        let mut moments: Vec<MomentCandidate> = Vec::new();

        for (i, ev) in events.iter().enumerate() {
            let bin = if events.len() <= 1 {
                0
            } else if total_span <= 1 {
                (i * (n_bins - 1)) / (events.len() - 1)
            } else {
                (((comp_pos[i] as f64 / total_span as f64) * (n_bins - 1) as f64).round() as usize)
                    .min(n_bins - 1)
            };

            let sym = match (lines.read(ev), ev.kind) {
                (
                    Said::Line {
                        n,
                        queued: is_q,
                        correction: is_corr,
                        label_source,
                    },
                    _,
                ) => {
                    if is_q {
                        queued_msgs += 1;
                        bins[bin].queued = bins[bin].queued.saturating_add(1);
                    } else {
                        typed_msgs += 1;
                        bins[bin].typed = bins[bin].typed.saturating_add(1);
                    }
                    if is_corr {
                        corr_count += 1;
                        bins[bin].corr = bins[bin].corr.saturating_add(1);
                    }
                    let ch = if is_corr {
                        'C'
                    } else if is_q {
                        'Q'
                    } else {
                        'U'
                    };
                    let mk = if n == 1 {
                        "first"
                    } else if is_corr {
                        "correction"
                    } else {
                        "turn"
                    };
                    let clean_q = clean_display_text(&ev.short_summary, 160);
                    if !clean_q.is_empty() {
                        moments.push(MomentCandidate {
                            msg_idx: n,
                            bin,
                            moment_kind: mk.into(),
                            kind: ch.to_string(),
                            is_queued: is_q,
                            label_source,
                            quote: clean_q,
                            event_id: ev.event_id.clone(),
                        });
                    }
                    ch
                }
                (Said::Interrupt, _) => {
                    intr_count += 1;
                    bins[bin].intr = bins[bin].intr.saturating_add(1);
                    moments.push(MomentCandidate {
                        msg_idx: lines.n.max(1),
                        bin,
                        moment_kind: "interrupt".into(),
                        kind: "I".into(),
                        is_queued: false,
                        label_source: "keyword".into(),
                        quote: "按 Esc 打断了 Agent".into(),
                        event_id: ev.event_id.clone(),
                    });
                    'I'
                }
                (Said::Not, EventKind::User | EventKind::System) => 'S',
                (Said::Not, EventKind::ToolCall) => {
                    tool_calls += 1;
                    bins[bin].busy = true;
                    'T'
                }
                (Said::Not, EventKind::ToolResult | EventKind::Error) => {
                    bins[bin].busy = true;
                    if ev.is_error || ev.kind == EventKind::Error {
                        tool_errors += 1;
                        'E'
                    } else {
                        'T'
                    }
                }
                (Said::Not, EventKind::Assistant) => {
                    bins[bin].busy = true;
                    'A'
                }
            };

            if strip_symbol_priority(sym) > strip_symbol_priority(strip_chars[bin]) {
                strip_chars[bin] = sym;
            }
        }

        // Select up to 6 key moments (SPEC §3.7): opening, corrections, interrupts, mid-turn queued, closing
        let mut pins: Vec<StripMomentPin> = Vec::new();
        let mut used_ids: HashSet<String> = HashSet::new();
        let push_pin = |m: &MomentCandidate,
                        label: &str,
                        pins: &mut Vec<StripMomentPin>,
                        used_ids: &mut HashSet<String>| {
            if pins.len() < 6 && used_ids.insert(m.event_id.clone()) {
                pins.push(StripMomentPin {
                    msg_index: m.msg_idx,
                    bin: m.bin,
                    moment_kind: m.moment_kind.clone(),
                    kind: m.kind.clone(),
                    is_queued: m.is_queued,
                    label: label.to_string(),
                    quote: m.quote.clone(),
                    label_source: m.label_source.clone(),
                    event_id: Some(m.event_id.clone()),
                });
            }
        };

        if let Some(first) = moments.iter().find(|m| m.moment_kind == "first") {
            push_pin(first, "开场", &mut pins, &mut used_ids);
        }
        let mut corr_n = 0usize;
        for m in moments.iter().filter(|m| m.moment_kind == "correction") {
            corr_n += 1;
            let lbl = if corr_n == 1 {
                "首次纠偏"
            } else {
                "中途纠偏"
            };
            push_pin(m, lbl, &mut pins, &mut used_ids);
            if corr_n >= 2 {
                break;
            }
        }
        if let Some(intr) = moments.iter().find(|m| m.moment_kind == "interrupt") {
            push_pin(intr, "打断（Esc）", &mut pins, &mut used_ids);
        }
        if let Some(q1) = moments
            .iter()
            .find(|m| m.is_queued && !used_ids.contains(&m.event_id))
        {
            push_pin(q1, "中途插话", &mut pins, &mut used_ids);
        }
        if let Some(last) = moments
            .iter()
            .rev()
            .find(|m| m.moment_kind != "interrupt" && m.msg_idx > 1)
        {
            let lbl = if last.kind == "C" {
                "最后一句，仍在纠偏"
            } else {
                "收口"
            };
            push_pin(last, lbl, &mut pins, &mut used_ids);
        }
        pins.sort_by_key(|p| (p.bin, p.msg_index));
        pins.truncate(6);

        let span_hours = if sess.ended_at_ms > sess.started_at_ms && sess.started_at_ms > 0 {
            round1((sess.ended_at_ms - sess.started_at_ms) as f64 / 3_600_000.0)
        } else {
            round1(sess.active_duration_secs as f64 / 3600.0)
        };

        let final_typed = typed_msgs;
        let final_queued = queued_msgs;
        let title = clean_display_text(&sess.clean_goal, 56);

        Ok(SessionStripData {
            session_id: sess.session_id.clone(),
            agent_id: sess.agent_id.clone(),
            task_id,
            quality_class: quality_class.to_string(),
            quality_label: quality_label.to_string(),
            title: if title.is_empty() {
                "未命名会话".into()
            } else {
                title
            },
            display_dir,
            start_ms: sess.started_at_ms,
            end_ms: sess.ended_at_ms,
            start_label: format_local_md_hm(sess.started_at_ms),
            end_label: format_local_md_hm(sess.ended_at_ms),
            span_hours,
            human_msgs: final_typed + final_queued,
            typed_msgs: final_typed,
            queued_msgs: final_queued,
            corr_count,
            intr_count,
            tool_calls,
            tool_errors: tool_errors.max(sess.tool_error_count),
            bin_count: n_bins,
            idle_cap_min: STRIP_IDLE_CAP_MIN,
            strip: strip_chars.into_iter().collect(),
            bins,
            pins,
        })
    }

    /// Build a contrast review pair for any two explicit session IDs (powers `GET /api/today/review?bad=&good=`).
    pub fn build_contrast_review_for_ids(
        &self,
        bad_id: &str,
        good_id: &str,
        task_label: Option<&str>,
    ) -> Result<Option<ContrastReviewPair>, StoreError> {
        let Some(bad_sess) = self.get_session(bad_id)? else {
            return Ok(None);
        };
        let Some(good_sess) = self.get_session(good_id)? else {
            return Ok(None);
        };
        self.assemble_contrast_pair(&bad_sess, &good_sess, task_label)
    }

    /// Select the contrasting bumpy ("坎坷") vs smooth ("较顺") session pair per SPEC §3.7:
    /// - Prefer Claude Code (all 4 signals), else next Agent with a valid pair;
    /// - Bumpy: window human msgs >= REVIEW_BAD_MIN (20), highest (corr + intr) / msgs * 10;
    /// - Smooth: same week, same Agent, window human msgs >= REVIEW_GOOD_MIN (8), lowest rate;
    /// - If no pair satisfies the threshold, return None (never show a bogus pair).
    pub fn pick_contrast_review_pair(
        &self,
        pool: &[&SessionRecord],
        sess_win_stats: &HashMap<String, SessionWindowStats>,
        task_label: Option<&str>,
    ) -> Result<Option<ContrastReviewPair>, StoreError> {
        self.pick_contrast_review_pair_with_thresholds(
            pool,
            sess_win_stats,
            task_label,
            REVIEW_BAD_MIN,
            REVIEW_GOOD_MIN,
        )
    }

    pub fn pick_contrast_review_pair_with_thresholds(
        &self,
        pool: &[&SessionRecord],
        sess_win_stats: &HashMap<String, SessionWindowStats>,
        task_label: Option<&str>,
        min_bad_msgs: i64,
        min_good_msgs: i64,
    ) -> Result<Option<ContrastReviewPair>, StoreError> {
        // SPEC §3.7: rank by Esc per 10 sentences until at least half of the pool's sentences carry
        // J1 labels; keyword-estimated corrections must not pick anything (SPEC §1 item 4).
        let (pool_msgs, pool_labeled) = pool
            .iter()
            .filter_map(|s| sess_win_stats.get(&s.session_id))
            .fold((0_i64, 0_i64), |(m, l), st| {
                (m + st.human_msgs(), l + st.labeled)
            });
        let use_corr = pool_msgs > 0 && pool_labeled * 2 >= pool_msgs;
        // (sentences, friction, friction per 10 sentences, queued share)
        let stats_of = |s: &SessionRecord| -> (i64, i64, f64, f64) {
            let (m, corr, intr, queued) = match sess_win_stats.get(&s.session_id) {
                Some(st) => (st.human_msgs(), st.corr, st.intr, st.queued),
                None => (
                    s.turn_count + s.queued_count,
                    s.user_correction_count,
                    s.user_interrupt_count,
                    s.queued_count,
                ),
            };
            let fric = if use_corr { corr + intr } else { intr };
            let per = |x: i64| if m > 0 { x as f64 / m as f64 } else { 0.0 };
            (m, fric, per(fric) * 10.0, per(queued))
        };

        let mut agent_candidates: Vec<String> =
            vec!["claude-code".into(), "codex".into(), "antigravity".into()];
        for s in pool {
            if !agent_candidates.contains(&s.agent_id) {
                agent_candidates.push(s.agent_id.clone());
            }
        }

        for aid in agent_candidates {
            let of_agent: Vec<&SessionRecord> =
                pool.iter().copied().filter(|s| s.agent_id == aid).collect();
            // Ties: the rough one has the higher queued share, the smooth one the lower (SPEC §3.7).
            let bad = of_agent
                .iter()
                .copied()
                .filter(|s| {
                    let (m, fric, _, _) = stats_of(s);
                    m >= min_bad_msgs && fric > 0
                })
                .max_by(|a, b| {
                    let (ma, _, ra, qa) = stats_of(a);
                    let (mb, _, rb, qb) = stats_of(b);
                    ra.total_cmp(&rb)
                        .then_with(|| qa.total_cmp(&qb))
                        .then_with(|| ma.cmp(&mb))
                });
            let Some(bad_sess) = bad else {
                continue;
            };
            let (_, bad_fric, bad_rate, _) = stats_of(bad_sess);

            let good = of_agent
                .iter()
                .copied()
                .filter(|s| s.session_id != bad_sess.session_id && stats_of(s).0 >= min_good_msgs)
                .min_by(|a, b| {
                    let (ma, _, ra, qa) = stats_of(a);
                    let (mb, _, rb, qb) = stats_of(b);
                    ra.total_cmp(&rb)
                        .then_with(|| qa.total_cmp(&qb))
                        .then_with(|| mb.cmp(&ma))
                });
            let Some(good_sess) = good else {
                continue;
            };
            let (_, good_fric, good_rate, _) = stats_of(good_sess);
            if bad_rate <= good_rate && bad_fric <= good_fric {
                continue;
            }
            return self.assemble_contrast_pair(bad_sess, good_sess, task_label);
        }

        Ok(None)
    }

    fn assemble_contrast_pair(
        &self,
        bad_sess: &SessionRecord,
        good_sess: &SessionRecord,
        task_label: Option<&str>,
    ) -> Result<Option<ContrastReviewPair>, StoreError> {
        let bad_strip = self.build_session_strip(bad_sess, "bad", "坎坷")?;
        let good_strip = self.build_session_strip(good_sess, "good", "较顺")?;

        let same_agent = bad_sess.agent_id == good_sess.agent_id;
        let subtitle = match (task_label, same_agent) {
            (Some(t), true) => format!(
                "「{}」里的两条 {} 会话对照（超过 20 分钟的空闲已折叠），竖条越高代表纠偏或打断越密集。",
                t,
                agent_display_label(&bad_sess.agent_id)
            ),
            (Some(t), false) => format!(
                "「{}」里的两条近期会话对照（超过 20 分钟的空闲已折叠），竖条越高代表纠偏或打断越密集。",
                t
            ),
            (None, true) => format!(
                "近期两条 {} 会话对照（超过 20 分钟的空闲已折叠），竖条越高代表纠偏或打断越密集。",
                agent_display_label(&bad_sess.agent_id)
            ),
            (None, false) => {
                "近期两条顺畅度差异明显的会话对照（超过 20 分钟的空闲已折叠），竖条越高代表纠偏或打断越密集。"
                    .into()
            }
        };

        Ok(Some(ContrastReviewPair {
            headline: "一条坎坷，一条较顺：差在哪里？".into(),
            subtitle,
            bad: bad_strip,
            good: good_strip,
            // SPEC §5.1, §7.3, §9 #4: AI-authored comparison & lessons start honestly as `not_generated` (J3 in P3).
            analysis: ContrastAnalysis::not_generated(),
            caveat: "这是一对真实样本的事实对照，两件事本身难度可能不同；这里给的是供你判断的观察线索，不是绝对结论。".into(),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_model::{EventCore, PayloadPointer, SessionOutcome};

    fn mk_user_ev(
        id: &str,
        sid: &str,
        agent: &str,
        seq: i64,
        ts_ms: i64,
        origin: &str,
        text: &str,
    ) -> EventCore {
        EventCore {
            event_id: id.into(),
            session_id: sid.into(),
            agent_id: agent.into(),
            dotted_order: format!("t1.e{:04}", seq),
            seq,
            ts_ms,
            kind: EventKind::User,
            tool_name: if origin == "queued" {
                Some("queued".into())
            } else {
                None
            },
            is_error: false,
            short_summary: text.into(),
            pointer: PayloadPointer {
                source_path: format!("/tmp/{}.jsonl", sid),
                byte_offset: (seq as u64) * 100,
                byte_len: 50,
                external_ref: None,
            },
            user_origin: Some(origin.into()),
        }
    }

    #[test]
    fn auto_runs_title_follows_the_window() {
        let few = AutoRunBreakdown {
            total: AUTO_FINDING_MIN - 1,
            ..Default::default()
        };
        assert!(auto_runs_finding(&few, 7).is_none());
        let ab = AutoRunBreakdown {
            total: 41,
            cross_review: 41,
            ..Default::default()
        };
        assert_eq!(
            auto_runs_finding(&ab, 7).unwrap().title,
            "这周 AI 还自己跑了 41 次"
        );
        assert_eq!(
            auto_runs_finding(&ab, 30).unwrap().title,
            "近 30 天 AI 还自己跑了 41 次"
        );
    }

    #[test]
    fn per_message_windowing_4week_baseline_and_simpson_safe_length_friction() {
        let mut store = Store::open_in_memory().unwrap();
        let now = now_ms();
        let week_ms = 7_i64 * 24 * 3600 * 1000;
        let today = Local
            .timestamp_millis_opt(now)
            .single()
            .unwrap()
            .date_naive();
        let w0 = local_midnight_ms(today - Duration::days(6));

        let mut sessions = Vec::new();
        let mut events = Vec::new();

        // 2 prior weeks for claude-code with 55 real human events each (10 queued = 18%)
        for w in 1..=2 {
            let sid = format!("cc-prior-{}", w);
            let start = w0 - w * week_ms + 3_600_000;
            sessions.push(SessionRecord {
                session_id: sid.clone(),
                agent_id: "claude-code".into(),
                source_path: format!("/tmp/{}.jsonl", sid),
                directory: Some("/tmp/repo-a".into()),
                started_at_ms: start,
                ended_at_ms: start + 3_600_000,
                event_count: 55,
                turn_count: 45,
                queued_count: 10,
                session_kind: "interactive".into(),
                verdict_label: "smooth".into(),
                outcome: SessionOutcome::Smooth,
                clean_goal: "常规开发任务".into(),
                updated_at_ms: now,
                ..Default::default()
            });
            for i in 0..55i64 {
                let origin = if i < 10 { "queued" } else { "typed" };
                let txt = if i == 20 {
                    "不对，改错了请回退"
                } else {
                    "推进常规任务"
                };
                events.push(mk_user_ev(
                    &format!("{}@{}", sid, i * 100),
                    &sid,
                    "claude-code",
                    i + 1,
                    start + i * 30_000,
                    origin,
                    &format!("{} #{}", txt, i),
                ));
            }
        }

        // Cross-week session spanning 14 days ago -> current week: ONLY msgs in current week count for current week!
        let bad_start = w0 - 10 * 24 * 3600 * 1000;
        let bad_cur = w0 + 3_600_000;
        sessions.push(SessionRecord {
            session_id: "cc-bad".into(),
            agent_id: "claude-code".into(),
            source_path: "/tmp/cc-bad.jsonl".into(),
            directory: Some("/tmp/repo-a".into()),
            started_at_ms: bad_start,
            ended_at_ms: bad_cur + 3_600_000,
            event_count: 70,
            turn_count: 45,
            queued_count: 25,
            user_correction_count: 4,
            user_interrupt_count: 1,
            session_kind: "interactive".into(),
            verdict_label: "failed".into(),
            outcome: SessionOutcome::Unresolved,
            clean_goal: "改版官网首页".into(),
            updated_at_ms: now,
            ..Default::default()
        });
        // 10 old messages in prior week (must NOT inflate current week!)
        for i in 0..10i64 {
            events.push(mk_user_ev(
                &format!("cc-bad@old{}", i),
                "cc-bad",
                "claude-code",
                i + 1,
                bad_start + i * 60_000,
                "typed",
                &format!("旧周消息 {}", i),
            ));
        }
        // 50 current-week messages (25 typed + 25 queued = 50% queued > 18%*1.15!) + 1 injected (must be excluded!)
        for i in 0..50i64 {
            let origin = if i < 25 { "queued" } else { "typed" };
            let txt = if i == 5 || i == 15 {
                "不对，太丑了"
            } else {
                "继续调整版式"
            };
            events.push(mk_user_ev(
                &format!("cc-bad@cur{}", i),
                "cc-bad",
                "claude-code",
                11 + i,
                bad_cur + i * 30_000,
                origin,
                &format!("{} #{}", txt, i),
            ));
        }
        events.push(mk_user_ev(
            "cc-bad@inj",
            "cc-bad",
            "claude-code",
            99,
            bad_cur + 2_000_000,
            "injected",
            "This session is being continued from a previous conversation",
        ));
        // One Esc in cc-bad: before label coverage the review pair is picked by Esc only (SPEC §3.7).
        let mut esc_ev = mk_user_ev(
            "cc-bad@esc",
            "cc-bad",
            "claude-code",
            98,
            bad_cur + 1_000_000,
            "typed",
            "[Request interrupted by user]",
        );
        esc_ev.kind = EventKind::System;
        esc_ev.user_origin = None;
        events.push(esc_ev);

        // Keyword-heavy session with no Esc: corr+intr ranking would pick it as the rough one,
        // but keyword corrections must not rank anything before labels (SPEC §1 item 4).
        let kw_start = w0 + 20_000_000;
        sessions.push(SessionRecord {
            session_id: "cc-kw".into(),
            agent_id: "claude-code".into(),
            source_path: "/tmp/cc-kw.jsonl".into(),
            directory: Some("/tmp/repo-c".into()),
            started_at_ms: kw_start,
            ended_at_ms: kw_start + 900_000,
            event_count: 20,
            turn_count: 18,
            queued_count: 2,
            session_kind: "interactive".into(),
            verdict_label: "smooth".into(),
            outcome: SessionOutcome::Smooth,
            clean_goal: "整理发布说明".into(),
            updated_at_ms: now,
            ..Default::default()
        });
        for i in 0..20i64 {
            let origin = if i < 2 { "queued" } else { "typed" };
            let txt = if (4..10).contains(&i) {
                "不对，太丑了"
            } else {
                "继续整理"
            };
            events.push(mk_user_ev(
                &format!("cc-kw@{}", i),
                "cc-kw",
                "claude-code",
                i + 1,
                kw_start + i * 30_000,
                origin,
                &format!("{} #{}", txt, i),
            ));
        }

        // Smooth Claude Code session in current week (>= 8 msgs, 0 corrections -> qualifies for contrast pair!)
        let good_start = w0 + 10_000_000;
        sessions.push(SessionRecord {
            session_id: "cc-good".into(),
            agent_id: "claude-code".into(),
            source_path: "/tmp/cc-good.jsonl".into(),
            directory: Some("/tmp/repo-b".into()),
            started_at_ms: good_start,
            ended_at_ms: good_start + 600_000,
            event_count: 10,
            turn_count: 8,
            queued_count: 0,
            session_kind: "interactive".into(),
            verdict_label: "smooth".into(),
            outcome: SessionOutcome::Smooth,
            clean_goal: "按清单修复按钮布局".into(),
            updated_at_ms: now,
            ..Default::default()
        });
        for i in 0..8i64 {
            events.push(mk_user_ev(
                &format!("cc-good@{}", i * 100),
                "cc-good",
                "claude-code",
                i + 1,
                good_start + i * 30_000,
                "typed",
                &format!("修复第 {} 项", i + 1),
            ));
        }

        // Small-sample Codex session (5 msgs < 50 -> must return flag = "low_sample")
        let cx_start = w0 + 12_000_000;
        sessions.push(SessionRecord {
            session_id: "cx-small".into(),
            agent_id: "codex".into(),
            source_path: "/tmp/cx.jsonl".into(),
            directory: Some("/tmp/repo-b".into()),
            started_at_ms: cx_start,
            ended_at_ms: cx_start + 300_000,
            event_count: 5,
            turn_count: 5,
            session_kind: "interactive".into(),
            verdict_label: "smooth".into(),
            outcome: SessionOutcome::Smooth,
            clean_goal: "排查脚本报错".into(),
            updated_at_ms: now,
            ..Default::default()
        });
        for i in 0..5i64 {
            events.push(mk_user_ev(
                &format!("cx-small@{}", i * 100),
                "cx-small",
                "codex",
                i + 1,
                cx_start + i * 30_000,
                "typed",
                &format!("脚本排查步骤 {}", i + 1),
            ));
        }

        // Automated guardian run
        sessions.push(SessionRecord {
            session_id: "cx-guard".into(),
            agent_id: "codex".into(),
            source_path: "/tmp/cx-g.jsonl".into(),
            directory: Some("/tmp/repo-b".into()),
            started_at_ms: w0 + 1_000_000,
            ended_at_ms: w0 + 1_100_000,
            event_count: 2,
            turn_count: 1,
            is_subagent: true,
            session_kind: "subagent".into(),
            auto_kind: "guardian".into(),
            clean_goal: "Guardian check".into(),
            updated_at_ms: now,
            ..Default::default()
        });

        store
            .upsert_ingest_batch(&[], &sessions, &events, &[])
            .unwrap();

        // cc-bad was grouped into a task; cc-good was not (SPEC §2: the review item names the task).
        store
            .save_ai_task_cards(&mut [crate::tasks::AiTaskCardRecord {
                card_id: "t1".into(),
                title: "重做官网".into(),
                summary: String::new(),
                role_id: String::new(),
                status: "active".into(),
                source_folders: vec![],
                session_ids: vec!["cc-bad".into()],
                latest_deliverable: String::new(),
                provider: "test".into(),
                window_days: 7,
                sort_order: 0,
                updated_at_ms: 0,
            }])
            .unwrap();

        let all = store.list_all_sessions(None, true).unwrap();
        let bundle = store.compute_window_analytics(7, &all, &[]).unwrap();

        // 1. Per-message windowing: cc-bad's 10 old msgs are NOT in current week!
        // Current week total = 50 (cc-bad) + 8 (cc-good) + 20 (cc-kw) + 5 (cx-small) = 83!
        assert_eq!(bundle.presence.interactive_sessions, 4);
        assert_eq!(bundle.presence.total_msgs, 83);
        assert_eq!(bundle.presence.queued_msgs, 27);
        assert_eq!(
            bundle
                .presence
                .notes
                .excluded
                .injected
                .get("claude-code")
                .copied(),
            Some(1),
            "injected message must be excluded and tracked in notes"
        );
        assert_eq!(bundle.presence.auto_breakdown.total, 1);
        assert_eq!(bundle.presence.auto_breakdown.guardian, 1);
        assert_eq!(bundle.presence.brief_ai.status, "not_generated");

        // 2. Agent checkup: exact 4 vitals (no `cache`!), Claude Code queued_pct flagged `high`, Codex `low_sample`
        let cc = bundle
            .baseline
            .agent_cards
            .iter()
            .find(|c| c.agent_id == "claude-code")
            .unwrap();
        assert_eq!(cc.vitals.len(), 4);
        assert!(cc.vitals.iter().all(|v| v.key != "cache"));
        assert_eq!(cc.verdict.status, "not_generated");
        let q_vital = cc.vitals.iter().find(|v| v.key == "queued_pct").unwrap();
        assert_eq!(q_vital.flag, "high");
        // Keyword corrections: number only, marked rough, no reference band (SPEC §3.5 rule 7).
        let corr = cc.vitals.iter().find(|v| v.key == "corr10").unwrap();
        assert_eq!(corr.source.as_deref(), Some("keyword"));
        assert_eq!(corr.flag, "rough");
        assert!(corr.band_min.is_none() && corr.band_max.is_none());

        let cx = bundle
            .baseline
            .agent_cards
            .iter()
            .find(|c| c.agent_id == "codex")
            .unwrap();
        assert!(!cx.sample_sufficient);
        assert!(cx
            .vitals
            .iter()
            .filter(|v| v.value.is_some())
            .all(|v| v.flag == "low_sample"));

        // 3. `length_friction` hidden when buckets have < 10 sessions (SPEC §3.6)
        assert!(
            bundle
                .baseline
                .findings
                .iter()
                .all(|f| f.detector != "length_friction"),
            "length_friction must stay hidden until every bucket has >= 10 sessions"
        );
        assert!(bundle
            .baseline
            .findings
            .iter()
            .any(|f| f.detector == "queued_share" && f.tip.status == "not_generated"));

        // 4. Featured contrast pair (bad >= 20, good >= 8, honest analysis = not_generated)
        let pair = bundle.featured_contrast.as_ref().unwrap();
        assert_eq!(pair.bad.session_id, "cc-bad");
        assert_eq!(pair.good.session_id, "cc-good");
        assert_eq!(pair.bad.bins.len(), STRIP_BINS);
        assert_eq!(pair.analysis.status, "not_generated");
        assert!(pair.analysis.rows.is_none());
        assert!(pair.analysis.lessons.is_none());

        // 5. 「需要你看一眼」: review, then judged deviations (CC 插话占比, and 打断 against a 0–0 band);
        // the queued-share deviation is told once in the detector's words; keyword 纠偏 never appears;
        // memory is not an attention item; 1 auto run is below the detector threshold.
        let first3 = &bundle.presence.first3;
        let kinds: Vec<&str> = first3.iter().map(|i| i.kind.as_str()).collect();
        assert_eq!(kinds, ["review", "vital", "vital"]);
        let qs = bundle
            .baseline
            .findings
            .iter()
            .find(|f| f.detector == "queued_share")
            .unwrap();
        assert_eq!(
            first3.iter().filter(|i| i.title == qs.title).count(),
            1,
            "{first3:#?}"
        );
        assert!(first3.iter().all(|i| !i.title.contains("纠偏")));
        assert!(!first3[0].detail.contains("纠偏"), "{}", first3[0].detail);
        assert_eq!(first3[0].title, "「重做官网」里有一条会话值得复盘");
        assert!(
            first3[0].detail.contains("对照的较顺那条 8 句"),
            "{}",
            first3[0].detail
        );

        // 6. One vocabulary in code-composed copy (SPEC §8): 句 / 插话 / 会话, never 轮 / 场 / 追问 / 消息 / 返工.
        let mut copy: Vec<&str> = Vec::new();
        for i in first3 {
            copy.extend([i.title.as_str(), i.detail.as_str()]);
        }
        for f in &bundle.baseline.findings {
            copy.extend([f.title.as_str(), f.body.as_str()]);
            copy.extend(f.extra_note.as_deref());
        }
        for c in &bundle.baseline.agent_cards {
            for v in &c.vitals {
                copy.extend([v.label.as_str(), v.subtitle.as_str(), v.band_text.as_str()]);
            }
        }
        for s in &copy {
            for banned in ["轮", "场", "追问", "消息", "返工", "无人值守"] {
                assert!(!s.contains(banned), "banned word {banned:?} in {s:?}");
            }
        }
    }
}
