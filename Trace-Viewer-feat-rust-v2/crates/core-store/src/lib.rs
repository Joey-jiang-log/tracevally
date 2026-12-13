pub mod analytics;
pub mod db;
pub mod home;
pub mod payload;
pub mod recall;
pub mod schema;
pub mod tasks;
pub mod trace;

use std::path::PathBuf;

/// Resolve the default local SQLite database path.
/// New installs use `~/Library/Application Support/Trace Valley/engine.sqlite3`;
/// existing installations seamlessly continue using `Trace Viewer v2/engine.sqlite3`
/// so local history, verdicts, and memory cards are never lost.
pub fn default_db_path() -> PathBuf {
    let home = std::env::var("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("/tmp"));
    let preferred = home.join("Library/Application Support/Trace Valley/engine.sqlite3");
    if preferred.exists() {
        return preferred;
    }
    let legacy = home.join("Library/Application Support/Trace Viewer v2/engine.sqlite3");
    if legacy.exists() {
        return legacy;
    }
    preferred
}

pub use analytics::{
    compute_active_duration_secs, AgentBaselineCard, AutoOnlyFolderRow, AutoRunBreakdown,
    BaselineCheckup, BaselineFinding, ContrastAnalysis, ContrastDiffRow, ContrastLesson,
    ContrastReviewPair, DailyPresenceBar, ExcludedCounts, First3Item, FolderRecentSession,
    FolderTraceRow, LengthAgentGroup, LengthBucketBar, OverviewNotes, PresenceSummary,
    SessionStripData, StripBinCell, StripMomentPin, VitalMetricRow,
};
pub use db::{OverviewStats, ReviewAction, SessionFilter, Store, StoreError, WorkstreamSummary};
pub use home::{
    FocusAreaItem, HomeAtlas, HomeBrief, RoleCard, RoleTaxonomyItem, RoleThread,
    TaxonomyApplyReport, TodayAiSettingsMeta, TodayRefreshMeta, WikiExportReport,
};
pub use payload::read_raw_payload;
pub use recall::{GateConfig, GateReport, PlaybookHit, RecallQuery, RecallResponse, SessionHit};
pub use tasks::{
    classify_execution_mode, derive_task_folder, AiTaskCardRecord, FarmBoard, FarmSession,
    FarmTask, SubtaskExecutionMode, SubtaskItem, TaskBoard, TaskGroupDetail, TaskGroupSummary,
    TaskSettings,
};
