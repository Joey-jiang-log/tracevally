pub const SCHEMA_VERSION: i32 = 4;

pub const INIT_SQL: &str = r#"
PRAGMA journal_mode = WAL;
PRAGMA synchronous = NORMAL;
PRAGMA foreign_keys = ON;
PRAGMA busy_timeout = 5000;

CREATE TABLE IF NOT EXISTS meta (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);

-- 1. Multi-source incremental ingest cursors (inode + byte_offset / SQLite rowid)
CREATE TABLE IF NOT EXISTS ingest_cursors (
    source_path TEXT PRIMARY KEY,
    agent_id TEXT NOT NULL,
    inode INTEGER NOT NULL DEFAULT 0,
    byte_offset INTEGER NOT NULL DEFAULT 0,
    last_rowid INTEGER NOT NULL DEFAULT 0,
    mtime_ns INTEGER NOT NULL DEFAULT 0,
    updated_at_ms INTEGER NOT NULL
);

-- 2. First-class multi-turn Sessions (LangSmith Thread equivalent)
CREATE TABLE IF NOT EXISTS sessions (
    session_id TEXT PRIMARY KEY,
    agent_id TEXT NOT NULL,
    source_path TEXT NOT NULL,
    directory TEXT,
    started_at_ms INTEGER NOT NULL DEFAULT 0,
    ended_at_ms INTEGER NOT NULL DEFAULT 0,
    event_count INTEGER NOT NULL DEFAULT 0,
    turn_count INTEGER NOT NULL DEFAULT 0,
    error_count INTEGER NOT NULL DEFAULT 0,
    user_correction_count INTEGER NOT NULL DEFAULT 0,
    is_subagent INTEGER NOT NULL DEFAULT 0,
    triage_score REAL NOT NULL DEFAULT 0.0,
    triage_bucket TEXT NOT NULL DEFAULT 'noise',
    triage_reasons_json TEXT NOT NULL DEFAULT '[]',
    cluster_id TEXT,
    clean_goal TEXT NOT NULL DEFAULT '',
    outcome TEXT NOT NULL DEFAULT 'unknown',
    digest_json TEXT,
    mined_at_ms INTEGER,
    updated_at_ms INTEGER NOT NULL,
    session_kind TEXT NOT NULL DEFAULT 'interactive',
    real_input_tokens INTEGER NOT NULL DEFAULT 0,
    real_output_tokens INTEGER NOT NULL DEFAULT 0,
    real_cache_tokens INTEGER NOT NULL DEFAULT 0,
    token_source TEXT NOT NULL DEFAULT 'none',
    active_duration_secs INTEGER NOT NULL DEFAULT 0,
    user_interrupt_count INTEGER NOT NULL DEFAULT 0,
    agent_error_count INTEGER NOT NULL DEFAULT 0,
    tool_error_count INTEGER NOT NULL DEFAULT 0,
    verdict_label TEXT NOT NULL DEFAULT 'unknown',
    verdict_source TEXT NOT NULL DEFAULT 'rule',
    verdict_confidence REAL NOT NULL DEFAULT 0.0,
    derive_version INTEGER NOT NULL DEFAULT 5,
    queued_count INTEGER NOT NULL DEFAULT 0,
    auto_kind TEXT NOT NULL DEFAULT '',
    parent_session_id TEXT
);

CREATE INDEX IF NOT EXISTS idx_sessions_ended ON sessions(ended_at_ms DESC);
CREATE INDEX IF NOT EXISTS idx_sessions_triage ON sessions(triage_bucket, triage_score DESC, ended_at_ms DESC);
CREATE INDEX IF NOT EXISTS idx_sessions_agent ON sessions(agent_id, ended_at_ms DESC);
CREATE INDEX IF NOT EXISTS idx_sessions_cluster ON sessions(cluster_id, ended_at_ms DESC);

-- 3. Lean hot events table + dotted_order + external zero-copy payload pointers (Langfuse v4 + LangSmith)
CREATE TABLE IF NOT EXISTS events_core (
    event_id TEXT PRIMARY KEY,
    session_id TEXT NOT NULL,
    agent_id TEXT NOT NULL,
    dotted_order TEXT NOT NULL,
    seq INTEGER NOT NULL,
    ts_ms INTEGER NOT NULL DEFAULT 0,
    kind TEXT NOT NULL,
    tool_name TEXT,
    is_error INTEGER NOT NULL DEFAULT 0,
    short_summary TEXT NOT NULL DEFAULT '',
    source_path TEXT NOT NULL,
    byte_offset INTEGER NOT NULL DEFAULT 0,
    byte_len INTEGER NOT NULL DEFAULT 0,
    external_ref TEXT,
    user_origin TEXT,
    FOREIGN KEY(session_id) REFERENCES sessions(session_id) ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS idx_events_session_dotted ON events_core(session_id, dotted_order);
CREATE INDEX IF NOT EXISTS idx_events_session_seq ON events_core(session_id, seq);
CREATE INDEX IF NOT EXISTS idx_events_session_error ON events_core(session_id, is_error) WHERE is_error = 1;
CREATE INDEX IF NOT EXISTS idx_events_agent_ts ON events_core(agent_id, ts_ms);

-- 4. L2 Playbook Cards (150-220 char 4-part cards + community/Planet sharing contract)
CREATE TABLE IF NOT EXISTS playbooks (
    card_id TEXT PRIMARY KEY,
    version INTEGER NOT NULL DEFAULT 1,
    content_hash TEXT NOT NULL,
    supersedes_id TEXT,
    origin TEXT NOT NULL DEFAULT 'local',
    collection_id TEXT NOT NULL DEFAULT 'local',
    visibility TEXT NOT NULL DEFAULT 'private',
    author_ref TEXT,
    status TEXT NOT NULL DEFAULT 'candidate',
    title TEXT NOT NULL,
    when_to_use TEXT NOT NULL,
    do_this TEXT NOT NULL,
    avoid TEXT NOT NULL,
    dont_use_when TEXT NOT NULL,
    workstream TEXT,
    evidence_count INTEGER NOT NULL DEFAULT 1,
    reuse_count INTEGER NOT NULL DEFAULT 0,
    no_rework_count INTEGER NOT NULL DEFAULT 0,
    peer_reuse_count INTEGER NOT NULL DEFAULT 0,
    peer_no_rework_count INTEGER NOT NULL DEFAULT 0,
    created_at_ms INTEGER NOT NULL,
    updated_at_ms INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_playbooks_collection_status ON playbooks(collection_id, status, updated_at_ms DESC);
CREATE INDEX IF NOT EXISTS idx_playbooks_hash ON playbooks(content_hash);

-- Strictly local private evidence links (never exported when sharing a Playbook card)
CREATE TABLE IF NOT EXISTS playbook_evidence (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    card_id TEXT NOT NULL,
    session_id TEXT NOT NULL,
    event_id TEXT,
    event_seq INTEGER,
    quote_excerpt TEXT NOT NULL DEFAULT '',
    UNIQUE(card_id, session_id, event_seq),
    FOREIGN KEY(card_id) REFERENCES playbooks(card_id) ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS idx_evidence_card ON playbook_evidence(card_id);

-- 5. Decoupled multi-source Scores (Langfuse) + Recall Outcomes (Hivemind shadow->on)
CREATE TABLE IF NOT EXISTS scores (
    id TEXT PRIMARY KEY,
    target_type TEXT NOT NULL,
    target_id TEXT NOT NULL,
    source TEXT NOT NULL,
    name TEXT NOT NULL,
    value REAL NOT NULL,
    label TEXT,
    note TEXT,
    created_at_ms INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_scores_target ON scores(target_type, target_id, source);

CREATE TABLE IF NOT EXISTS recall_outcomes (
    id TEXT PRIMARY KEY,
    card_id TEXT NOT NULL,
    mode TEXT NOT NULL,
    query_text TEXT NOT NULL,
    matched_score REAL NOT NULL DEFAULT 0.0,
    follow_up_session_id TEXT,
    outcome TEXT NOT NULL DEFAULT 'unknown',
    created_at_ms INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_recall_card ON recall_outcomes(card_id, created_at_ms DESC);
CREATE INDEX IF NOT EXISTS idx_recall_mode ON recall_outcomes(mode, created_at_ms DESC);

-- Bilingual tokenized FTS5 indexes for <5ms candidate retrieval
CREATE VIRTUAL TABLE IF NOT EXISTS playbooks_fts USING fts5(
    card_id UNINDEXED,
    collection_id UNINDEXED,
    tokens,
    tokenize = 'unicode61 remove_diacritics 2'
);

CREATE VIRTUAL TABLE IF NOT EXISTS sessions_fts USING fts5(
    session_id UNINDEXED,
    tokens,
    tokenize = 'unicode61 remove_diacritics 2'
);

-- Persisted Role AI Coaching & Optimization Plans (instant rule + Codex/Gemini deep diagnosis)
CREATE TABLE IF NOT EXISTS role_coach_cache (
    role_id TEXT PRIMARY KEY,
    provider TEXT NOT NULL,
    plan_json TEXT NOT NULL,
    updated_at_ms INTEGER NOT NULL
);

-- AI-discovered or user-customized personal Occupational Role Taxonomy (replaces hardcoded personas)
CREATE TABLE IF NOT EXISTS role_taxonomy (
    role_id TEXT PRIMARY KEY,
    role_title TEXT NOT NULL,
    role_subtitle TEXT NOT NULL,
    plot_label TEXT NOT NULL,
    folder_keys_json TEXT NOT NULL DEFAULT '[]',
    keywords_json TEXT NOT NULL DEFAULT '[]',
    sort_order INTEGER NOT NULL DEFAULT 0,
    source TEXT NOT NULL DEFAULT 'ai',
    updated_at_ms INTEGER NOT NULL
);

-- Persisted Task Evidence-Pack Reviews (keyed by task_id, invalidated when input_hash changes)
CREATE TABLE IF NOT EXISTS task_review_cache (
    task_id TEXT PRIMARY KEY,
    input_hash TEXT NOT NULL,
    provider TEXT NOT NULL,
    review_json TEXT NOT NULL,
    updated_at_ms INTEGER NOT NULL
);

-- Agent-organized Semantic Task Cards (groups real sessions by work matter across/within folders)
CREATE TABLE IF NOT EXISTS ai_task_cards (
    card_id TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    summary TEXT NOT NULL,
    role_id TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'active',
    source_folders_json TEXT NOT NULL DEFAULT '[]',
    session_ids_json TEXT NOT NULL DEFAULT '[]',
    latest_deliverable TEXT NOT NULL DEFAULT '',
    provider TEXT NOT NULL DEFAULT 'offline_heuristic',
    window_days INTEGER NOT NULL DEFAULT 30,
    sort_order INTEGER NOT NULL DEFAULT 0,
    updated_at_ms INTEGER NOT NULL
);

-- What you set on each AI task card (做到哪了 / 什么状态 / 精力). Keyed by card_id, which
-- save_ai_task_cards carries across re-organizing; organizing never writes this table.
CREATE TABLE IF NOT EXISTS task_settings (
    task_id TEXT PRIMARY KEY,
    stage TEXT NOT NULL DEFAULT '',
    posture TEXT NOT NULL DEFAULT '',
    energy TEXT NOT NULL DEFAULT '',
    ack_sig TEXT NOT NULL DEFAULT '',
    updated_at_ms INTEGER NOT NULL
);

-- Per-message LLM / human semantic labels (SPEC §5.2 J1, §6)
CREATE TABLE IF NOT EXISTS message_labels (
    event_id TEXT PRIMARY KEY,
    session_id TEXT NOT NULL,
    label TEXT NOT NULL,
    reason TEXT,
    source TEXT NOT NULL DEFAULT 'llm',
    provider TEXT,
    model TEXT,
    created_at_ms INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_message_labels_session ON message_labels(session_id);

-- Audit log for every numbers refresh and AI generation run (SPEC §5.6, §6)
CREATE TABLE IF NOT EXISTS overview_runs (
    run_id TEXT PRIMARY KEY,
    kind TEXT NOT NULL,
    trigger TEXT NOT NULL,
    started_at_ms INTEGER NOT NULL,
    finished_at_ms INTEGER NOT NULL,
    outcome TEXT NOT NULL,
    error TEXT,
    provider TEXT,
    model TEXT,
    input_hash TEXT,
    prompt_chars INTEGER NOT NULL DEFAULT 0,
    output_chars INTEGER NOT NULL DEFAULT 0,
    input_tokens INTEGER NOT NULL DEFAULT 0,
    output_tokens INTEGER NOT NULL DEFAULT 0
);

CREATE INDEX IF NOT EXISTS idx_overview_runs_kind_time ON overview_runs(kind, started_at_ms DESC);

-- Cached AI-authored overview copy sections (SPEC §5.2 J2, §6)
CREATE TABLE IF NOT EXISTS overview_ai (
    section TEXT PRIMARY KEY,
    input_hash TEXT NOT NULL,
    payload_json TEXT NOT NULL,
    run_id TEXT NOT NULL,
    generated_at_ms INTEGER NOT NULL
);
"#;
