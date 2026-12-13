use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

pub fn new_id() -> String {
    Uuid::now_v7().to_string()
}

pub fn now_ms() -> i64 {
    Utc::now().timestamp_millis()
}

pub fn format_ts_ms(ms: i64) -> String {
    DateTime::<Utc>::from_timestamp_millis(ms)
        .map(|dt| dt.to_rfc3339())
        .unwrap_or_default()
}

/// Agent source identifier. Kept extensible for future local & community sources.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AgentKind {
    ClaudeCode,
    Codex,
    Antigravity,
    Grok,
    Cursor,
    OpenCode,
    #[serde(other)]
    Other,
}

impl AgentKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::ClaudeCode => "claude-code",
            Self::Codex => "codex",
            Self::Antigravity => "antigravity",
            Self::Grok => "grok",
            Self::Cursor => "cursor",
            Self::OpenCode => "opencode",
            Self::Other => "other",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "claude-code" | "claude_code" | "claude" => Self::ClaudeCode,
            "codex" => Self::Codex,
            "antigravity" => Self::Antigravity,
            "grok" => Self::Grok,
            "cursor" => Self::Cursor,
            "opencode" | "open-code" => Self::OpenCode,
            _ => Self::Other,
        }
    }
}

/// Event kind inside the `events_core` lean hot table (Langfuse v4 inspired).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    User,
    Assistant,
    ToolCall,
    ToolResult,
    Error,
    System,
}

impl EventKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Assistant => "assistant",
            Self::ToolCall => "tool_call",
            Self::ToolResult => "tool_result",
            Self::Error => "error",
            Self::System => "system",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s {
            "user" | "user_message" => Self::User,
            "assistant" | "agent_text" => Self::Assistant,
            "tool_call" => Self::ToolCall,
            "tool_result" => Self::ToolResult,
            "error" => Self::Error,
            _ => Self::System,
        }
    }
}

/// Zero-copy pointer to raw payload on disk (JSONL byte slice or SQLite row pointer).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PayloadPointer {
    pub source_path: String,
    pub byte_offset: u64,
    pub byte_len: u32,
    /// Optional secondary key for SQLite-backed sources (e.g. `traces.db:events:<id>`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub external_ref: Option<String>,
}

/// Lean hot event row stored in `events_core`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EventCore {
    pub event_id: String,
    pub session_id: String,
    pub agent_id: String,
    /// LangSmith-style prefix-sortable hierarchical path (`turn001.seq0004`).
    pub dotted_order: String,
    pub seq: i64,
    pub ts_ms: i64,
    pub kind: EventKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    pub is_error: bool,
    /// Compact <=240 char preview sufficient for timelines, triage & search.
    pub short_summary: String,
    pub pointer: PayloadPointer,
    /// User message origin: `"typed"` | `"queued"` | `"injected"` | `None` (non-user event).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_origin: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TriageBucket {
    Noise,
    Candidate,
    HighValue,
}

impl TriageBucket {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Noise => "noise",
            Self::Candidate => "candidate",
            Self::HighValue => "high_value",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s {
            "high_value" => Self::HighValue,
            "candidate" => Self::Candidate,
            _ => Self::Noise,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionOutcome {
    Smooth,
    Recovered,
    Unresolved,
    Unknown,
}

impl SessionOutcome {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Smooth => "smooth",
            Self::Recovered => "recovered",
            Self::Unresolved => "unresolved",
            Self::Unknown => "unknown",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s {
            "smooth" | "success" => Self::Smooth,
            "recovered" | "partial" => Self::Recovered,
            "unresolved" | "failure" => Self::Unresolved,
            _ => Self::Unknown,
        }
    }
}

/// Hivemind-inspired Error & Fix pair extracted into L1 session digest.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ErrorFixEntry {
    pub error_signal: String,
    pub fix_action: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event_seq: Option<i64>,
}

/// L1 Session Digest stored as JSON inside `sessions.digest_json`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SessionDigest {
    pub goal: String,
    pub summary: String,
    #[serde(default)]
    pub key_turning_point: String,
    #[serde(default)]
    pub errors_and_fixes: Vec<ErrorFixEntry>,
    #[serde(default)]
    pub workstream_label: String,
    #[serde(default)]
    pub user_corrections: u32,
    #[serde(default)]
    pub tool_errors: u32,
}

pub const CURRENT_DERIVE_VERSION: i32 = 5;

fn default_session_kind() -> String {
    "interactive".to_string()
}

fn default_token_source() -> String {
    "none".to_string()
}

fn default_verdict_label() -> String {
    "unknown".to_string()
}

fn default_verdict_source() -> String {
    "rule".to_string()
}

fn default_derive_version() -> i32 {
    CURRENT_DERIVE_VERSION
}

/// First-class multi-turn Session (LangSmith Thread equivalent).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionRecord {
    pub session_id: String,
    pub agent_id: String,
    pub source_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub directory: Option<String>,
    pub started_at_ms: i64,
    pub ended_at_ms: i64,
    pub event_count: i64,
    pub turn_count: i64,
    pub error_count: i64,
    pub user_correction_count: i64,
    pub is_subagent: bool,
    pub triage_score: f64,
    pub triage_bucket: TriageBucket,
    #[serde(default)]
    pub triage_reasons: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cluster_id: Option<String>,
    pub clean_goal: String,
    pub outcome: SessionOutcome,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digest: Option<SessionDigest>,
    pub updated_at_ms: i64,
    // ---- P0 Fact Layer ----
    /// `"interactive"` | `"automated"` | `"subagent"` | `"noise"`
    #[serde(default = "default_session_kind")]
    pub session_kind: String,
    #[serde(default)]
    pub real_input_tokens: i64,
    #[serde(default)]
    pub real_output_tokens: i64,
    #[serde(default)]
    pub real_cache_tokens: i64,
    /// `"usage"` | `"estimated"` | `"none"`
    #[serde(default = "default_token_source")]
    pub token_source: String,
    /// Sum of consecutive event timestamp deltas, each capped at 300 seconds (5 min).
    #[serde(default)]
    pub active_duration_secs: i64,
    #[serde(default)]
    pub user_interrupt_count: i64,
    #[serde(default)]
    pub agent_error_count: i64,
    #[serde(default)]
    pub tool_error_count: i64,
    /// `"smooth"` | `"recovered"` | `"failed"` | `"unknown"`
    #[serde(default = "default_verdict_label")]
    pub verdict_label: String,
    /// `"rule"` | `"llm"` | `"human"`
    #[serde(default = "default_verdict_source")]
    pub verdict_source: String,
    #[serde(default)]
    pub verdict_confidence: f64,
    #[serde(default = "default_derive_version")]
    pub derive_version: i32,
    /// Number of mid-turn queued interjections sent while Agent was running (e.g. Claude Code `queued_command`).
    #[serde(default)]
    pub queued_count: i64,
    /// Automated/subagent classification: `""` | `"exec"` | `"cross_review"` | `"subagent"` | `"guardian"` | `"scheduled"` | `"other"`.
    #[serde(default)]
    pub auto_kind: String,
    /// Parent/fork conversation ID (display metadata only — never used as subagent filter).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_session_id: Option<String>,
}

impl Default for SessionRecord {
    fn default() -> Self {
        Self {
            session_id: String::new(),
            agent_id: String::new(),
            source_path: String::new(),
            directory: None,
            started_at_ms: 0,
            ended_at_ms: 0,
            event_count: 0,
            turn_count: 0,
            error_count: 0,
            user_correction_count: 0,
            is_subagent: false,
            triage_score: 0.0,
            triage_bucket: TriageBucket::Noise,
            triage_reasons: Vec::new(),
            cluster_id: None,
            clean_goal: String::new(),
            outcome: SessionOutcome::Unknown,
            digest: None,
            updated_at_ms: 0,
            session_kind: default_session_kind(),
            real_input_tokens: 0,
            real_output_tokens: 0,
            real_cache_tokens: 0,
            token_source: default_token_source(),
            active_duration_secs: 0,
            user_interrupt_count: 0,
            agent_error_count: 0,
            tool_error_count: 0,
            verdict_label: default_verdict_label(),
            verdict_source: default_verdict_source(),
            verdict_confidence: 0.0,
            derive_version: CURRENT_DERIVE_VERSION,
            queued_count: 0,
            auto_kind: String::new(),
            parent_session_id: None,
        }
    }
}

/// Incremental ingest watermark per source file or SQLite DB.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IngestCursor {
    pub source_path: String,
    pub agent_id: String,
    pub inode: u64,
    pub byte_offset: u64,
    pub last_rowid: i64,
    pub mtime_ns: i64,
    pub updated_at_ms: i64,
}

// ============================================================================
// L2 PLAYBOOK CARD + FUTURE COMMUNITY / PLANET SHARING CONTRACTS
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlaybookOrigin {
    Local,
    Community,
}

impl PlaybookOrigin {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::Community => "community",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s {
            "community" => Self::Community,
            _ => Self::Local,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlaybookVisibility {
    Private,
    RedactedReady,
    Published,
}

impl PlaybookVisibility {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Private => "private",
            Self::RedactedReady => "redacted_ready",
            Self::Published => "published",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s {
            "redacted_ready" => Self::RedactedReady,
            "published" => Self::Published,
            _ => Self::Private,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlaybookStatus {
    Candidate,
    Confirmed,
    Proven,
    Archived,
}

impl PlaybookStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Candidate => "candidate",
            Self::Confirmed => "confirmed",
            Self::Proven => "proven",
            Self::Archived => "archived",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s {
            "confirmed" => Self::Confirmed,
            "proven" => Self::Proven,
            "archived" => Self::Archived,
            _ => Self::Candidate,
        }
    }
}

/// Strictly compact 4-part Strategy Gene card (~150-220 chars/words, arXiv:2604.15097).
/// Designed to be completely self-contained and free of private raw paths/secrets.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PlaybookBody {
    pub title: String,
    /// When to apply (trigger condition).
    pub when_to_use: String,
    /// Concrete recommended action.
    pub do_this: String,
    /// Pitfall to avoid.
    pub avoid: String,
    /// Explicit exclusion boundary to prevent over-generalization hurting strong models.
    pub dont_use_when: String,
}

impl PlaybookBody {
    pub fn content_hash(&self) -> String {
        let canonical = format!(
            "{}\n{}\n{}\n{}\n{}",
            self.title.trim(),
            self.when_to_use.trim(),
            self.do_this.trim(),
            self.avoid.trim(),
            self.dont_use_when.trim()
        );
        let mut hasher = Sha256::new();
        hasher.update(canonical.as_bytes());
        hex::encode(hasher.finalize())[..24].to_string()
    }

    pub fn char_count(&self) -> usize {
        self.title.chars().count()
            + self.when_to_use.chars().count()
            + self.do_this.chars().count()
            + self.avoid.chars().count()
            + self.dont_use_when.chars().count()
    }

    pub fn to_prompt_snippet(&self) -> String {
        format!(
            "【{}】\n- 适用：{}\n- 做法：{}\n- 避坑：{}\n- 别乱用：{}",
            self.title.trim(),
            self.when_to_use.trim(),
            self.do_this.trim(),
            self.avoid.trim(),
            self.dont_use_when.trim()
        )
    }

    /// Positive retrieval text only (`dont_use_when` is deliberately excluded so it never
    /// creates false-positive FTS hits; exclusion gating uses `self.dont_use_when` directly).
    pub fn searchable_text(&self) -> String {
        format!(
            "{} {} {} {}",
            self.title, self.when_to_use, self.do_this, self.avoid
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlaybookEvidence {
    pub card_id: String,
    pub session_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event_seq: Option<i64>,
    pub quote_excerpt: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlaybookCard {
    pub card_id: String,
    pub version: i32,
    pub content_hash: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supersedes_id: Option<String>,
    pub origin: PlaybookOrigin,
    /// Namespace: "local" today; "planet:<slug>" when community sharing connects.
    pub collection_id: String,
    pub visibility: PlaybookVisibility,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author_ref: Option<String>,
    pub status: PlaybookStatus,
    pub body: PlaybookBody,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workstream: Option<String>,
    pub evidence_count: i64,
    pub reuse_count: i64,
    pub no_rework_count: i64,
    /// Future peer-verified counts (zero locally, additive when community sync arrives).
    pub peer_reuse_count: i64,
    pub peer_no_rework_count: i64,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
}

impl PlaybookCard {
    pub fn new_local_candidate(body: PlaybookBody, workstream: Option<String>) -> Self {
        let now = now_ms();
        let hash = body.content_hash();
        Self {
            card_id: new_id(),
            version: 1,
            content_hash: hash,
            supersedes_id: None,
            origin: PlaybookOrigin::Local,
            collection_id: "local".to_string(),
            visibility: PlaybookVisibility::Private,
            author_ref: None,
            status: PlaybookStatus::Candidate,
            body,
            workstream,
            evidence_count: 1,
            reuse_count: 0,
            no_rework_count: 0,
            peer_reuse_count: 0,
            peer_no_rework_count: 0,
            created_at_ms: now,
            updated_at_ms: now,
        }
    }
}

// ============================================================================
// DECOUPLED SCORES (LANGFUSE) + RECALL OUTCOMES (HIVEMIND SHADOW->ON)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScoreSource {
    LocalRule,
    LocalLlm,
    LocalHuman,
    PeerVerified,
}

impl ScoreSource {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::LocalRule => "local_rule",
            Self::LocalLlm => "local_llm",
            Self::LocalHuman => "local_human",
            Self::PeerVerified => "peer_verified",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s {
            "local_llm" => Self::LocalLlm,
            "local_human" => Self::LocalHuman,
            "peer_verified" => Self::PeerVerified,
            _ => Self::LocalRule,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScoreRecord {
    pub id: String,
    pub target_type: String, // "session" | "playbook" | "event"
    pub target_id: String,
    pub source: ScoreSource,
    pub name: String,
    pub value: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    pub created_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskReviewCacheEntry {
    pub task_id: String,
    pub input_hash: String,
    pub provider: String,
    pub review_json: String,
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecallMode {
    ManualCopy,
    Shadow,
    On,
}

impl RecallMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::ManualCopy => "manual_copy",
            Self::Shadow => "shadow",
            Self::On => "on",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecallVerdict {
    NoRework,
    Reworked,
    Unknown,
}

impl RecallVerdict {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::NoRework => "no_rework",
            Self::Reworked => "reworked",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecallOutcome {
    pub id: String,
    pub card_id: String,
    pub mode: RecallMode,
    pub query_text: String,
    pub matched_score: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub follow_up_session_id: Option<String>,
    pub outcome: RecallVerdict,
    pub created_at_ms: i64,
}

/// Honest status envelope for every AI-authored copy block (SPEC §2, §5.1, §7.2).
/// Never substitutes hardcoded prose templates for model judgment.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiText {
    /// `"ready"` | `"stale"` | `"not_generated"` | `"failed"`
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generated_at_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl AiText {
    pub fn not_generated() -> Self {
        Self {
            status: "not_generated".to_string(),
            text: None,
            generated_at_ms: None,
            provider: None,
            error: None,
        }
    }
}

impl Default for AiText {
    fn default() -> Self {
        Self::not_generated()
    }
}

/// Audit log row for `overview_runs` (numbers refresh, J1 labels, J2 overview text, J3 review).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OverviewRunRecord {
    pub run_id: String,
    /// `"numbers"` | `"labels"` | `"overview_text"` | `"review"`
    pub kind: String,
    /// `"timer"` | `"click"` | `"startup"`
    pub trigger: String,
    pub started_at_ms: i64,
    pub finished_at_ms: i64,
    /// `"ok"` | `"skipped"` | `"failed"` | `"paused"` | `"over_budget"`
    pub outcome: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_hash: Option<String>,
    pub prompt_chars: i64,
    pub output_chars: i64,
    pub input_tokens: i64,
    pub output_tokens: i64,
}
