use std::collections::HashSet;
use std::path::Path;

use core_model::{
    new_id, now_ms, tokenize_for_fts, AutoPromptRules, EventCore, EventKind, IngestCursor,
    OverviewRunRecord, PayloadPointer, PlaybookBody, PlaybookCard, PlaybookEvidence,
    PlaybookOrigin, PlaybookStatus, PlaybookVisibility, RecallOutcome, ScoreRecord, ScoreSource,
    SessionDigest, SessionOutcome, SessionRecord, TaskReviewCacheEntry, TriageBucket,
};
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::schema::{INIT_SQL, SCHEMA_VERSION};

const SESSION_SELECT_COLS: &str = "session_id, agent_id, source_path, directory, started_at_ms, ended_at_ms, \
    event_count, turn_count, error_count, user_correction_count, is_subagent, \
    triage_score, triage_bucket, triage_reasons_json, cluster_id, clean_goal, \
    outcome, digest_json, updated_at_ms, \
    session_kind, real_input_tokens, real_output_tokens, real_cache_tokens, token_source, \
    active_duration_secs, user_interrupt_count, agent_error_count, tool_error_count, \
    verdict_label, verdict_source, verdict_confidence, derive_version, queued_count, auto_kind, parent_session_id";

const SESSION_SELECT_COLS_S: &str = "s.session_id, s.agent_id, s.source_path, s.directory, s.started_at_ms, s.ended_at_ms, \
    s.event_count, s.turn_count, s.error_count, s.user_correction_count, s.is_subagent, \
    s.triage_score, s.triage_bucket, s.triage_reasons_json, s.cluster_id, s.clean_goal, \
    s.outcome, s.digest_json, s.updated_at_ms, \
    s.session_kind, s.real_input_tokens, s.real_output_tokens, s.real_cache_tokens, s.token_source, \
    s.active_duration_secs, s.user_interrupt_count, s.agent_error_count, s.tool_error_count, \
    s.verdict_label, s.verdict_source, s.verdict_confidence, s.derive_version, s.queued_count, s.auto_kind, s.parent_session_id";

pub fn normalize_verdict_label(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "smooth" | "good" | "success" => "smooth",
        "recovered" | "partial" => "recovered",
        "failed" | "bad" | "unresolved" | "failure" => "failed",
        // Still being worked on: neither done nor failed, so every success rate leaves it out (outcome unknown).
        "ongoing" | "in_progress" => "ongoing",
        _ => "unknown",
    }
}

fn verdict_label_to_outcome(label: &str) -> &'static str {
    match label {
        "smooth" => "smooth",
        "recovered" => "recovered",
        "failed" => "unresolved",
        _ => "unknown",
    }
}

fn verdict_label_to_score_value(label: &str) -> f64 {
    match label {
        "smooth" => 1.0,
        "recovered" => 0.75,
        "failed" => 0.0,
        _ => 0.5,
    }
}

fn playbook_status_rank(status: &str) -> i32 {
    match status {
        "proven" => 3,
        "confirmed" => 2,
        "candidate" => 1,
        _ => 0,
    }
}

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("SQLite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Raw payload file missing: {0}")]
    PayloadMissing(String),
    #[error("Record not found: {0}")]
    NotFound(String),
    #[error("{0}")]
    Invalid(String),
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SessionFilter {
    pub agent_id: Option<String>,
    pub bucket: Option<String>,
    pub cluster_id: Option<String>,
    pub include_subagents: bool,
    pub since_ms: Option<i64>,
    pub query: Option<String>,
    pub limit: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkstreamSummary {
    pub cluster_id: String,
    pub label: String,
    pub session_count: i64,
    pub high_value_count: i64,
    pub error_sessions: i64,
    pub correction_total: i64,
    pub latest_ts_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OverviewStats {
    pub total_sessions: i64,
    pub recent_30d_sessions: i64,
    pub high_value_sessions: i64,
    pub candidate_sessions: i64,
    pub noise_sessions: i64,
    pub total_events_core: i64,
    pub total_playbooks: i64,
    pub pending_review_playbooks: i64,
    pub confirmed_playbooks: i64,
    pub proven_playbooks: i64,
    pub shadow_hits_total: i64,
    pub db_size_bytes: u64,
    pub agent_counts: Vec<(String, i64)>,
    pub workstreams: Vec<WorkstreamSummary>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewAction {
    Confirm,
    Archive,
    Prove,
}

pub struct Store {
    conn: Connection,
    db_path: Option<String>,
}

impl Store {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, StoreError> {
        let p = path.as_ref();
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(p)?;
        conn.execute_batch(INIT_SQL)?;
        Self::run_migrations(&conn)?;
        Ok(Self {
            conn,
            db_path: Some(p.to_string_lossy().into_owned()),
        })
    }

    pub fn open_in_memory() -> Result<Self, StoreError> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch(INIT_SQL)?;
        Self::run_migrations(&conn)?;
        Ok(Self {
            conn,
            db_path: None,
        })
    }

    fn table_columns(conn: &Connection, table: &str) -> Result<HashSet<String>, StoreError> {
        let mut stmt = conn.prepare(&format!("PRAGMA table_info({})", table))?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(1))?;
        let mut cols = HashSet::new();
        for r in rows {
            cols.insert(r?);
        }
        Ok(cols)
    }

    /// Idempotent forward-compatible schema migration for existing `.sqlite3` files.
    fn run_migrations(conn: &Connection) -> Result<(), StoreError> {
        let sess_cols = Self::table_columns(conn, "sessions")?;
        let sess_additions: &[(&str, &str)] = &[
            ("session_kind", "TEXT NOT NULL DEFAULT 'interactive'"),
            ("real_input_tokens", "INTEGER NOT NULL DEFAULT 0"),
            ("real_output_tokens", "INTEGER NOT NULL DEFAULT 0"),
            ("real_cache_tokens", "INTEGER NOT NULL DEFAULT 0"),
            ("token_source", "TEXT NOT NULL DEFAULT 'none'"),
            ("active_duration_secs", "INTEGER NOT NULL DEFAULT 0"),
            ("user_interrupt_count", "INTEGER NOT NULL DEFAULT 0"),
            ("agent_error_count", "INTEGER NOT NULL DEFAULT 0"),
            ("tool_error_count", "INTEGER NOT NULL DEFAULT 0"),
            ("verdict_label", "TEXT NOT NULL DEFAULT 'unknown'"),
            ("verdict_source", "TEXT NOT NULL DEFAULT 'rule'"),
            ("verdict_confidence", "REAL NOT NULL DEFAULT 0.0"),
            ("derive_version", "INTEGER NOT NULL DEFAULT 1"),
            ("queued_count", "INTEGER NOT NULL DEFAULT 0"),
            ("auto_kind", "TEXT NOT NULL DEFAULT ''"),
            ("parent_session_id", "TEXT"),
        ];
        let mut added_session_cols = false;
        for (col, def) in sess_additions {
            if !sess_cols.contains(*col) {
                conn.execute(
                    &format!("ALTER TABLE sessions ADD COLUMN {} {}", col, def),
                    [],
                )?;
                added_session_cols = true;
            }
        }
        if added_session_cols {
            let _ = conn.execute(
                "UPDATE sessions SET session_kind = 'subagent' WHERE is_subagent = 1 AND session_kind = 'interactive'",
                [],
            );
            let _ = conn.execute(
                "UPDATE sessions SET session_kind = 'noise' WHERE is_subagent = 0 AND turn_count = 0 AND session_kind = 'interactive'",
                [],
            );
        }

        conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_sessions_kind_ended ON sessions(session_kind, ended_at_ms DESC)",
            [],
        )?;
        conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_sessions_verdict ON sessions(verdict_label, ended_at_ms DESC)",
            [],
        )?;

        let score_cols = Self::table_columns(conn, "scores")?;
        if !score_cols.contains("label") {
            conn.execute("ALTER TABLE scores ADD COLUMN label TEXT", [])?;
        }

        let event_cols = Self::table_columns(conn, "events_core")?;
        if !event_cols.is_empty() && !event_cols.contains("user_origin") {
            conn.execute("ALTER TABLE events_core ADD COLUMN user_origin TEXT", [])?;
            let _ = conn.execute(
                "UPDATE events_core SET user_origin = 'queued' WHERE kind = 'user' AND user_origin IS NULL AND tool_name = 'queued'",
                [],
            );
            let _ = conn.execute(
                "UPDATE events_core SET user_origin = 'typed' WHERE kind = 'user' AND user_origin IS NULL",
                [],
            );
        }
        conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_events_agent_ts ON events_core(agent_id, ts_ms)",
            [],
        )?;

        conn.execute(
            "CREATE TABLE IF NOT EXISTS task_review_cache (
                task_id TEXT PRIMARY KEY,
                input_hash TEXT NOT NULL,
                provider TEXT NOT NULL,
                review_json TEXT NOT NULL,
                updated_at_ms INTEGER NOT NULL
            )",
            [],
        )?;

        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS message_labels (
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
            CREATE TABLE IF NOT EXISTS overview_ai (
                section TEXT PRIMARY KEY,
                input_hash TEXT NOT NULL,
                payload_json TEXT NOT NULL,
                run_id TEXT NOT NULL,
                generated_at_ms INTEGER NOT NULL
            );",
        )?;

        // Seed editable data-driven prompt classification rules & home AI defaults if absent.
        let has_rules: Option<String> = conn
            .query_row(
                "SELECT value FROM meta WHERE key = 'auto_prompt_rules_json'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        if has_rules.is_none() {
            if let Ok(json_str) = serde_json::to_string(&AutoPromptRules::default()) {
                conn.execute(
                    "INSERT OR IGNORE INTO meta(key, value) VALUES('auto_prompt_rules_json', ?1)",
                    [json_str],
                )?;
            }
        }
        conn.execute(
            "INSERT OR IGNORE INTO meta(key, value) VALUES('overview_ai_auto', '0')",
            [],
        )?;
        conn.execute(
            "INSERT OR IGNORE INTO meta(key, value) VALUES('overview_ai_daily_cap', '8')",
            [],
        )?;

        // D1 one-time migration: remap legacy `session_id:seq` event_ids to stable
        // `{session_id}@{byte_offset}` (or `.{sub_idx}` for multi-event lines) in `playbook_evidence`
        // and `events_core`, then clear `task_review_cache`.
        let ev_migrated: Option<String> = conn
            .query_row(
                "SELECT value FROM meta WHERE key = 'event_id_v4_migrated'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        if ev_migrated.as_deref() != Some("1") {
            let mut stmt = conn.prepare(
                "SELECT event_id, session_id, byte_offset, seq
                 FROM events_core
                 WHERE external_ref IS NULL
                   AND event_id NOT LIKE '%@%'
                   AND event_id NOT LIKE '%:row%'
                 ORDER BY session_id ASC, byte_offset ASC, seq ASC",
            )?;
            let legacy_rows: Vec<(String, String, i64, i64)> = stmt
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
                .collect::<Result<Vec<_>, _>>()?;

            if !legacy_rows.is_empty() {
                let mut grouped: std::collections::BTreeMap<(String, i64), Vec<(String, i64)>> =
                    std::collections::BTreeMap::new();
                for (eid, sid, off, seq) in legacy_rows {
                    grouped.entry((sid, off)).or_default().push((eid, seq));
                }

                let mut old_to_new: std::collections::HashMap<String, String> =
                    std::collections::HashMap::new();
                let mut seq_to_new: std::collections::HashMap<(String, i64), String> =
                    std::collections::HashMap::new();
                for ((sid, off), items) in grouped {
                    if items.len() == 1 {
                        let (old_id, seq) = &items[0];
                        let new_id = format!("{}@{}", sid, off);
                        old_to_new.insert(old_id.clone(), new_id.clone());
                        seq_to_new.insert((sid, *seq), new_id);
                    } else {
                        for (sub_idx, (old_id, seq)) in items.into_iter().enumerate() {
                            let new_id = format!("{}@{}.{}", sid, off, sub_idx);
                            old_to_new.insert(old_id, new_id.clone());
                            seq_to_new.insert((sid.clone(), seq), new_id);
                        }
                    }
                }

                // Remap playbook_evidence first
                let mut pe_stmt = conn
                    .prepare("SELECT id, session_id, event_id, event_seq FROM playbook_evidence")?;
                let pe_rows: Vec<(i64, String, Option<String>, Option<i64>)> = pe_stmt
                    .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
                    .collect::<Result<Vec<_>, _>>()?;
                let mut pe_upd =
                    conn.prepare("UPDATE playbook_evidence SET event_id = ?1 WHERE id = ?2")?;
                for (pe_id, sid, eid_opt, seq_opt) in pe_rows {
                    let mapped = eid_opt
                        .as_deref()
                        .and_then(|eid| old_to_new.get(eid))
                        .or_else(|| seq_opt.and_then(|sq| seq_to_new.get(&(sid, sq))));
                    if let Some(new_eid) = mapped {
                        pe_upd.execute(params![new_eid, pe_id])?;
                    }
                }

                // Update events_core in-place so deleted-source sessions also carry migrated IDs
                let mut ev_upd = conn.prepare(
                    "UPDATE OR IGNORE events_core SET event_id = ?1 WHERE event_id = ?2",
                )?;
                for (old_id, new_id) in &old_to_new {
                    ev_upd.execute(params![new_id, old_id])?;
                }
            }

            conn.execute("DELETE FROM task_review_cache", [])?;
            conn.execute(
                "INSERT OR REPLACE INTO meta(key, value) VALUES('event_id_v4_migrated', '1')",
                [],
            )?;
        }

        // D8 one-time migration: archive legacy boilerplate offline template cards
        let d8_done: Option<String> = conn
            .query_row(
                "SELECT value FROM meta WHERE key = 'archived_template_cards_v1'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        if d8_done.as_deref() != Some("1") {
            conn.execute(
                "UPDATE playbooks
                 SET status = 'archived'
                 WHERE status != 'archived'
                   AND (
                     title LIKE '%复盘候选卡'
                     OR title LIKE '%避坑复盘'
                     OR do_this LIKE '开工先确保「%」，改完跑一次真实命令校验再交付'
                     OR do_this = '动手前先对齐目标范围与验收标准，分小步交付并及时自检。'
                   )",
                [],
            )?;
            conn.execute(
                "INSERT OR REPLACE INTO meta(key, value) VALUES('archived_template_cards_v1', '1')",
                [],
            )?;
        }

        // Rebuild playbooks_fts once on upgrade so `dont_use_when` is removed from positive FTS text.
        let fts_clean: Option<String> = conn
            .query_row(
                "SELECT value FROM meta WHERE key = 'fts_no_dont_use_when'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        if fts_clean.as_deref() != Some("1") {
            let mut stmt = conn.prepare(
                "SELECT card_id, collection_id, title, when_to_use, do_this, avoid FROM playbooks",
            )?;
            let rows: Vec<(String, String, String, String, String, String)> = stmt
                .query_map([], |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                    ))
                })?
                .collect::<Result<Vec<_>, _>>()?;
            conn.execute("DELETE FROM playbooks_fts", [])?;
            let mut ins = conn.prepare(
                "INSERT INTO playbooks_fts(card_id, collection_id, tokens) VALUES(?1, ?2, ?3)",
            )?;
            for (cid, col_id, title, when, do_this, avoid) in rows {
                let positive = format!("{} {} {} {}", title, when, do_this, avoid);
                let tokens = tokenize_for_fts(&positive);
                if !tokens.is_empty() {
                    ins.execute(params![cid, col_id, tokens])?;
                }
            }
            conn.execute(
                "INSERT OR REPLACE INTO meta(key, value) VALUES('fts_no_dont_use_when', '1')",
                [],
            )?;
        }

        conn.execute(
            "INSERT OR REPLACE INTO meta(key, value) VALUES('schema_version', ?1)",
            [SCHEMA_VERSION.to_string()],
        )?;
        Ok(())
    }

    pub fn get_meta(&self, key: &str) -> Result<Option<String>, StoreError> {
        self.conn
            .query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0))
            .optional()
            .map_err(StoreError::from)
    }

    pub fn set_meta(&mut self, key: &str, value: &str) -> Result<(), StoreError> {
        self.conn.execute(
            "INSERT OR REPLACE INTO meta(key, value) VALUES(?1, ?2)",
            params![key, value],
        )?;
        Ok(())
    }

    pub fn load_auto_prompt_rules(&self) -> AutoPromptRules {
        let raw = self.get_meta("auto_prompt_rules_json").ok().flatten();
        AutoPromptRules::from_json_or_default(raw.as_deref())
    }

    pub fn record_overview_run(&mut self, run: &OverviewRunRecord) -> Result<(), StoreError> {
        self.conn.execute(
            "INSERT OR REPLACE INTO overview_runs(
                run_id, kind, trigger, started_at_ms, finished_at_ms, outcome, error,
                provider, model, input_hash, prompt_chars, output_chars, input_tokens, output_tokens
             ) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)",
            params![
                run.run_id,
                run.kind,
                run.trigger,
                run.started_at_ms,
                run.finished_at_ms,
                run.outcome,
                run.error,
                run.provider,
                run.model,
                run.input_hash,
                run.prompt_chars,
                run.output_chars,
                run.input_tokens,
                run.output_tokens,
            ],
        )?;
        Ok(())
    }

    /// Record a numbers refresh outcome and advance `overview_refreshed_at_ms` / `overview_prev_refreshed_at_ms` on success.
    pub fn record_numbers_refresh(
        &mut self,
        trigger: &str,
        started_at_ms: i64,
        finished_at_ms: i64,
        error: Option<&str>,
    ) -> Result<(), StoreError> {
        let outcome = if error.is_some() { "failed" } else { "ok" };
        self.record_overview_run(&OverviewRunRecord {
            run_id: new_id(),
            kind: "numbers".into(),
            trigger: trigger.into(),
            started_at_ms,
            finished_at_ms,
            outcome: outcome.into(),
            error: error.map(|s| s.to_string()),
            provider: None,
            model: None,
            input_hash: None,
            prompt_chars: 0,
            output_chars: 0,
            input_tokens: 0,
            output_tokens: 0,
        })?;
        if error.is_none() {
            if let Some(prev) = self.get_meta("overview_refreshed_at_ms")? {
                if !prev.is_empty() {
                    self.set_meta("overview_prev_refreshed_at_ms", &prev)?;
                }
            }
            self.set_meta("overview_refreshed_at_ms", &finished_at_ms.to_string())?;
        }
        Ok(())
    }

    pub fn last_numbers_refresh_error(&self) -> Result<Option<String>, StoreError> {
        let row: Option<(String, Option<String>)> = self
            .conn
            .query_row(
                "SELECT outcome, error FROM overview_runs
                 WHERE kind = 'numbers'
                 ORDER BY finished_at_ms DESC LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        match row {
            Some((outcome, err)) if outcome == "failed" => {
                Ok(err.or_else(|| Some("后台刷新失败".into())))
            }
            _ => Ok(None),
        }
    }

    /// Load persisted `message_labels` keyed by `event_id` -> `(label, source)`.
    pub fn load_all_message_labels(
        &self,
    ) -> Result<std::collections::HashMap<String, (String, String)>, StoreError> {
        let mut stmt = self
            .conn
            .prepare("SELECT event_id, label, source FROM message_labels")?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                (r.get::<_, String>(1)?, r.get::<_, String>(2)?),
            ))
        })?;
        let mut out = std::collections::HashMap::new();
        for r in rows {
            let (k, v) = r?;
            out.insert(k, v);
        }
        Ok(out)
    }

    /// Return `source_path`s of sessions whose `derive_version < target_version`.
    pub fn list_stale_session_paths(
        &self,
        target_version: i32,
    ) -> Result<HashSet<String>, StoreError> {
        let mut stmt = self
            .conn
            .prepare("SELECT DISTINCT source_path FROM sessions WHERE derive_version < ?1")?;
        let rows = stmt.query_map([target_version], |r| r.get::<_, String>(0))?;
        let mut out = HashSet::new();
        for r in rows {
            out.insert(r?);
        }
        Ok(out)
    }

    /// Count cursor/opencode bridge sessions still at `derive_version < target_version`.
    pub fn count_stale_bridge_sessions(&self, target_version: i32) -> Result<i64, StoreError> {
        let c: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM sessions
             WHERE agent_id IN ('cursor', 'opencode') AND derive_version < ?1",
            [target_version],
            |r| r.get(0),
        )?;
        Ok(c)
    }

    pub(crate) fn conn_ref(&self) -> &Connection {
        &self.conn
    }

    pub(crate) fn conn_mut(&mut self) -> &mut Connection {
        &mut self.conn
    }

    pub fn db_size_bytes(&self) -> u64 {
        self.db_path
            .as_ref()
            .and_then(|p| std::fs::metadata(p).ok())
            .map(|m| m.len())
            .unwrap_or(0)
    }

    // ------------------------------------------------------------------------
    // Cursors
    // ------------------------------------------------------------------------

    pub fn get_cursor(&self, source_path: &str) -> Result<Option<IngestCursor>, StoreError> {
        self.conn
            .query_row(
                "SELECT source_path, agent_id, inode, byte_offset, last_rowid, mtime_ns, updated_at_ms
                 FROM ingest_cursors WHERE source_path = ?1",
                [source_path],
                |r| {
                    Ok(IngestCursor {
                        source_path: r.get(0)?,
                        agent_id: r.get(1)?,
                        inode: r.get::<_, i64>(2)? as u64,
                        byte_offset: r.get::<_, i64>(3)? as u64,
                        last_rowid: r.get(4)?,
                        mtime_ns: r.get(5)?,
                        updated_at_ms: r.get(6)?,
                    })
                },
            )
            .optional()
            .map_err(StoreError::from)
    }

    pub fn load_all_cursors(
        &self,
    ) -> Result<std::collections::HashMap<String, IngestCursor>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT source_path, agent_id, inode, byte_offset, last_rowid, mtime_ns, updated_at_ms
             FROM ingest_cursors",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(IngestCursor {
                source_path: r.get(0)?,
                agent_id: r.get(1)?,
                inode: r.get::<_, i64>(2)? as u64,
                byte_offset: r.get::<_, i64>(3)? as u64,
                last_rowid: r.get(4)?,
                mtime_ns: r.get(5)?,
                updated_at_ms: r.get(6)?,
            })
        })?;
        let mut map = std::collections::HashMap::new();
        for row in rows {
            let c = row?;
            map.insert(c.source_path.clone(), c);
        }
        Ok(map)
    }

    // ------------------------------------------------------------------------
    // Batch transactional ingestion (blazing fast SQLite WAL writes)
    // ------------------------------------------------------------------------

    pub fn upsert_ingest_batch(
        &mut self,
        cursors: &[IngestCursor],
        sessions: &[SessionRecord],
        events: &[EventCore],
        rule_scores: &[ScoreRecord],
    ) -> Result<(), StoreError> {
        let tx = self.conn.transaction()?;

        {
            let mut stmt = tx.prepare_cached(
                "INSERT INTO ingest_cursors(source_path, agent_id, inode, byte_offset, last_rowid, mtime_ns, updated_at_ms)
                 VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT(source_path) DO UPDATE SET
                   agent_id=excluded.agent_id,
                   inode=excluded.inode,
                   byte_offset=excluded.byte_offset,
                   last_rowid=excluded.last_rowid,
                   mtime_ns=excluded.mtime_ns,
                   updated_at_ms=excluded.updated_at_ms",
            )?;
            for c in cursors {
                stmt.execute(params![
                    c.source_path,
                    c.agent_id,
                    c.inode as i64,
                    c.byte_offset as i64,
                    c.last_rowid,
                    c.mtime_ns,
                    c.updated_at_ms,
                ])?;
            }
        }

        {
            // A re-ingest keeps your call and the AI judge's (`set_llm_verdict`) while the session has not grown;
            // once it has, the AI's call and your 还在做 give way to the rule until judged again. Your other calls always stay.
            let mut s_stmt = tx.prepare_cached(
                "INSERT INTO sessions(
                    session_id, agent_id, source_path, directory, started_at_ms, ended_at_ms,
                    event_count, turn_count, error_count, user_correction_count, is_subagent,
                    triage_score, triage_bucket, triage_reasons_json, cluster_id, clean_goal,
                    outcome, digest_json, updated_at_ms,
                    session_kind, real_input_tokens, real_output_tokens, real_cache_tokens, token_source,
                    active_duration_secs, user_interrupt_count, agent_error_count, tool_error_count,
                    verdict_label, verdict_source, verdict_confidence, derive_version, queued_count, auto_kind, parent_session_id
                 ) VALUES(
                    ?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,
                    ?20,?21,?22,?23,?24,?25,?26,?27,?28,?29,?30,?31,?32,?33,?34,?35
                 )
                 ON CONFLICT(session_id) DO UPDATE SET
                    source_path = excluded.source_path,
                    directory = COALESCE(excluded.directory, sessions.directory),
                    started_at_ms = CASE WHEN excluded.started_at_ms > 0 THEN excluded.started_at_ms ELSE sessions.started_at_ms END,
                    ended_at_ms = CASE WHEN excluded.ended_at_ms > 0 THEN excluded.ended_at_ms ELSE sessions.ended_at_ms END,
                    event_count = excluded.event_count,
                    turn_count = excluded.turn_count,
                    error_count = excluded.error_count,
                    user_correction_count = excluded.user_correction_count,
                    is_subagent = excluded.is_subagent,
                    triage_score = excluded.triage_score,
                    triage_bucket = excluded.triage_bucket,
                    triage_reasons_json = excluded.triage_reasons_json,
                    cluster_id = COALESCE(excluded.cluster_id, sessions.cluster_id),
                    clean_goal = excluded.clean_goal,
                    outcome = CASE WHEN ((sessions.verdict_source = 'human' AND sessions.verdict_label != 'ongoing') OR (sessions.verdict_source IN ('human', 'llm') AND sessions.event_count = excluded.event_count)) THEN sessions.outcome ELSE excluded.outcome END,
                    digest_json = excluded.digest_json,
                    updated_at_ms = excluded.updated_at_ms,
                    session_kind = excluded.session_kind,
                    real_input_tokens = excluded.real_input_tokens,
                    real_output_tokens = excluded.real_output_tokens,
                    real_cache_tokens = excluded.real_cache_tokens,
                    token_source = excluded.token_source,
                    active_duration_secs = excluded.active_duration_secs,
                    user_interrupt_count = excluded.user_interrupt_count,
                    agent_error_count = excluded.agent_error_count,
                    tool_error_count = excluded.tool_error_count,
                    verdict_label = CASE WHEN ((sessions.verdict_source = 'human' AND sessions.verdict_label != 'ongoing') OR (sessions.verdict_source IN ('human', 'llm') AND sessions.event_count = excluded.event_count)) THEN sessions.verdict_label ELSE excluded.verdict_label END,
                    verdict_source = CASE WHEN ((sessions.verdict_source = 'human' AND sessions.verdict_label != 'ongoing') OR (sessions.verdict_source IN ('human', 'llm') AND sessions.event_count = excluded.event_count)) THEN sessions.verdict_source ELSE excluded.verdict_source END,
                    verdict_confidence = CASE WHEN ((sessions.verdict_source = 'human' AND sessions.verdict_label != 'ongoing') OR (sessions.verdict_source IN ('human', 'llm') AND sessions.event_count = excluded.event_count)) THEN sessions.verdict_confidence ELSE excluded.verdict_confidence END,
                    derive_version = excluded.derive_version,
                    queued_count = excluded.queued_count,
                    auto_kind = excluded.auto_kind,
                    parent_session_id = COALESCE(excluded.parent_session_id, sessions.parent_session_id)",
            )?;
            let mut fts_del =
                tx.prepare_cached("DELETE FROM sessions_fts WHERE session_id = ?1")?;
            let mut fts_ins =
                tx.prepare_cached("INSERT INTO sessions_fts(session_id, tokens) VALUES(?1, ?2)")?;

            for s in sessions {
                let reasons_json = serde_json::to_string(&s.triage_reasons)?;
                let digest_json = s.digest.as_ref().map(serde_json::to_string).transpose()?;
                s_stmt.execute(params![
                    s.session_id,
                    s.agent_id,
                    s.source_path,
                    s.directory,
                    s.started_at_ms,
                    s.ended_at_ms,
                    s.event_count,
                    s.turn_count,
                    s.error_count,
                    s.user_correction_count,
                    if s.is_subagent { 1 } else { 0 },
                    s.triage_score,
                    s.triage_bucket.as_str(),
                    reasons_json,
                    s.cluster_id,
                    s.clean_goal,
                    s.outcome.as_str(),
                    digest_json,
                    s.updated_at_ms,
                    s.session_kind,
                    s.real_input_tokens,
                    s.real_output_tokens,
                    s.real_cache_tokens,
                    s.token_source,
                    s.active_duration_secs,
                    s.user_interrupt_count,
                    s.agent_error_count,
                    s.tool_error_count,
                    s.verdict_label,
                    s.verdict_source,
                    s.verdict_confidence,
                    s.derive_version,
                    s.queued_count,
                    s.auto_kind,
                    s.parent_session_id,
                ])?;

                let mut text_for_fts = s.clean_goal.clone();
                if let Some(d) = &s.digest {
                    text_for_fts.push(' ');
                    text_for_fts.push_str(&d.summary);
                    for ef in &d.errors_and_fixes {
                        text_for_fts.push(' ');
                        text_for_fts.push_str(&ef.error_signal);
                        text_for_fts.push(' ');
                        text_for_fts.push_str(&ef.fix_action);
                    }
                }
                let tokens = tokenize_for_fts(&text_for_fts);
                fts_del.execute([&s.session_id])?;
                if !tokens.is_empty() {
                    fts_ins.execute(params![s.session_id, tokens])?;
                }
            }
        }

        {
            let mut replace_event_sessions: HashSet<&str> = HashSet::new();
            for e in events {
                replace_event_sessions.insert(e.session_id.as_str());
            }
            for s in sessions {
                if s.event_count == 0 {
                    replace_event_sessions.insert(s.session_id.as_str());
                }
            }
            if !replace_event_sessions.is_empty() {
                let mut del_ev =
                    tx.prepare_cached("DELETE FROM events_core WHERE session_id = ?1")?;
                for sid in replace_event_sessions {
                    del_ev.execute([sid])?;
                }
            }

            let mut e_stmt = tx.prepare_cached(
                "INSERT INTO events_core(
                    event_id, session_id, agent_id, dotted_order, seq, ts_ms, kind,
                    tool_name, is_error, short_summary, source_path, byte_offset, byte_len, external_ref, user_origin
                 ) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15)
                 ON CONFLICT(event_id) DO UPDATE SET
                    dotted_order = excluded.dotted_order,
                    seq = excluded.seq,
                    ts_ms = excluded.ts_ms,
                    kind = excluded.kind,
                    tool_name = excluded.tool_name,
                    is_error = excluded.is_error,
                    short_summary = excluded.short_summary,
                    source_path = excluded.source_path,
                    byte_offset = excluded.byte_offset,
                    byte_len = excluded.byte_len,
                    external_ref = excluded.external_ref,
                    user_origin = excluded.user_origin",
            )?;
            for e in events {
                let effective_origin = if e.kind == EventKind::User {
                    e.user_origin.clone().or_else(|| {
                        if e.tool_name.as_deref() == Some("queued") {
                            Some("queued".into())
                        } else {
                            Some("typed".into())
                        }
                    })
                } else {
                    None
                };
                e_stmt.execute(params![
                    e.event_id,
                    e.session_id,
                    e.agent_id,
                    e.dotted_order,
                    e.seq,
                    e.ts_ms,
                    e.kind.as_str(),
                    e.tool_name,
                    if e.is_error { 1 } else { 0 },
                    e.short_summary,
                    e.pointer.source_path,
                    e.pointer.byte_offset as i64,
                    e.pointer.byte_len as i64,
                    e.pointer.external_ref,
                    effective_origin,
                ])?;
            }
        }

        {
            let mut sc_stmt = tx.prepare_cached(
                "INSERT OR REPLACE INTO scores(id, target_type, target_id, source, name, value, label, note, created_at_ms)
                 VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)",
            )?;
            for sc in rule_scores {
                sc_stmt.execute(params![
                    sc.id,
                    sc.target_type,
                    sc.target_id,
                    sc.source.as_str(),
                    sc.name,
                    sc.value,
                    sc.label,
                    sc.note,
                    sc.created_at_ms,
                ])?;
            }
        }

        tx.commit()?;
        Ok(())
    }

    pub fn update_session_digest(
        &mut self,
        session_id: &str,
        outcome: SessionOutcome,
        cluster_id: Option<&str>,
        digest: &SessionDigest,
    ) -> Result<(), StoreError> {
        let tx = self.conn.transaction()?;
        let digest_json = serde_json::to_string(digest)?;
        let now = now_ms();
        tx.execute(
            "UPDATE sessions
             SET outcome = ?2,
                 cluster_id = COALESCE(?3, cluster_id),
                 clean_goal = CASE WHEN length(?4) > 0 THEN ?4 ELSE clean_goal END,
                 digest_json = ?5,
                 mined_at_ms = ?6,
                 updated_at_ms = ?6
             WHERE session_id = ?1",
            params![
                session_id,
                outcome.as_str(),
                cluster_id,
                digest.goal,
                digest_json,
                now,
            ],
        )?;

        let mut text = format!(
            "{} {} {} {}",
            digest.goal, digest.summary, digest.key_turning_point, digest.workstream_label
        );
        for ef in &digest.errors_and_fixes {
            text.push(' ');
            text.push_str(&ef.error_signal);
            text.push(' ');
            text.push_str(&ef.fix_action);
        }
        let tokens = tokenize_for_fts(&text);
        if !tokens.is_empty() {
            tx.execute(
                "DELETE FROM sessions_fts WHERE session_id = ?1",
                [session_id],
            )?;
            tx.execute(
                "INSERT INTO sessions_fts(session_id, tokens) VALUES(?1, ?2)",
                params![session_id, tokens],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    // ------------------------------------------------------------------------
    // Session Queries
    // ------------------------------------------------------------------------

    pub fn count_sessions(&self) -> Result<i64, StoreError> {
        let c: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM sessions", [], |r| r.get(0))?;
        Ok(c)
    }

    pub fn get_session(&self, session_id: &str) -> Result<Option<SessionRecord>, StoreError> {
        let sql = format!(
            "SELECT {} FROM sessions WHERE session_id = ?1",
            SESSION_SELECT_COLS
        );
        self.conn
            .query_row(&sql, [session_id], Self::map_session)
            .optional()
            .map_err(StoreError::from)
    }

    pub fn list_all_sessions(
        &self,
        since_ms: Option<i64>,
        include_subagents: bool,
    ) -> Result<Vec<SessionRecord>, StoreError> {
        let mut sql = format!("SELECT {} FROM sessions WHERE 1=1", SESSION_SELECT_COLS);
        let mut bind: Vec<rusqlite::types::Value> = Vec::new();
        if !include_subagents {
            sql.push_str(" AND is_subagent = 0 AND session_kind != 'subagent'");
        }
        if let Some(since) = since_ms {
            sql.push_str(" AND ended_at_ms >= ?");
            bind.push(since.into());
        }
        sql.push_str(" ORDER BY ended_at_ms DESC");
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(bind), Self::map_session)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn list_sessions(&self, filter: &SessionFilter) -> Result<Vec<SessionRecord>, StoreError> {
        let mut sql = format!("SELECT {} FROM sessions WHERE 1=1", SESSION_SELECT_COLS);
        let mut bind: Vec<rusqlite::types::Value> = Vec::new();

        if !filter.include_subagents {
            sql.push_str(" AND is_subagent = 0");
        }
        if let Some(agent) = &filter.agent_id {
            if !agent.is_empty() {
                sql.push_str(" AND agent_id = ?");
                bind.push(agent.clone().into());
            }
        }
        if let Some(bucket) = &filter.bucket {
            if !bucket.is_empty() {
                sql.push_str(" AND triage_bucket = ?");
                bind.push(bucket.clone().into());
            }
        }
        if let Some(cluster) = &filter.cluster_id {
            if !cluster.is_empty() {
                sql.push_str(" AND cluster_id = ?");
                bind.push(cluster.clone().into());
            }
        }
        if let Some(since) = filter.since_ms {
            sql.push_str(" AND ended_at_ms >= ?");
            bind.push(since.into());
        }
        if let Some(q) = &filter.query {
            let trimmed = q.trim();
            if !trimmed.is_empty() {
                sql.push_str(" AND (clean_goal LIKE ? OR source_path LIKE ? OR agent_id LIKE ?)");
                let pat = format!("%{}%", trimmed);
                bind.push(pat.clone().into());
                bind.push(pat.clone().into());
                bind.push(pat.into());
            }
        }

        sql.push_str(" ORDER BY CASE triage_bucket WHEN 'high_value' THEN 0 WHEN 'candidate' THEN 1 ELSE 2 END, ended_at_ms DESC LIMIT ?");
        let lim = if filter.limit == 0 { 100 } else { filter.limit } as i64;
        bind.push(lim.into());

        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(bind), Self::map_session)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn list_unmined_high_value_sessions(
        &self,
        limit: usize,
    ) -> Result<Vec<SessionRecord>, StoreError> {
        let sql = format!(
            "SELECT {}
             FROM sessions
             WHERE is_subagent = 0
               AND triage_bucket IN ('high_value', 'candidate')
               AND mined_at_ms IS NULL
             ORDER BY triage_score DESC, ended_at_ms DESC
             LIMIT ?1",
            SESSION_SELECT_COLS
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map([limit as i64], Self::map_session)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    /// Record a human verdict on a session (`smooth` | `recovered` | `failed` | `unknown`).
    /// Writes a decoupled `scores(source='local_human', name='verdict', label=...)` entry and
    /// sets the session's active verdict (human verdicts always win over rule/LLM re-ingests).
    pub fn set_human_verdict(
        &mut self,
        session_id: &str,
        label: &str,
        note: Option<&str>,
    ) -> Result<SessionRecord, StoreError> {
        let norm_label = normalize_verdict_label(label);
        let outcome = verdict_label_to_outcome(norm_label);
        let val = verdict_label_to_score_value(norm_label);
        let now = now_ms();

        let tx = self.conn.transaction()?;
        let changed = tx.execute(
            "UPDATE sessions
             SET verdict_label = ?2,
                 verdict_source = 'human',
                 verdict_confidence = 1.0,
                 outcome = ?3,
                 updated_at_ms = ?4
             WHERE session_id = ?1",
            params![session_id, norm_label, outcome, now],
        )?;
        if changed == 0 {
            return Err(StoreError::NotFound(session_id.to_string()));
        }
        tx.execute(
            "INSERT INTO scores(id, target_type, target_id, source, name, value, label, note, created_at_ms)
             VALUES(?1, 'session', ?2, ?3, 'verdict', ?4, ?5, ?6, ?7)",
            params![
                new_id(),
                session_id,
                ScoreSource::LocalHuman.as_str(),
                val,
                norm_label,
                note,
                now,
            ],
        )?;
        tx.commit()?;

        self.get_session(session_id)?
            .ok_or_else(|| StoreError::NotFound(session_id.to_string()))
    }

    /// Record an LLM judge verdict (`smooth` | `recovered` | `failed` | `unknown`).
    /// Writes `scores(source='local_llm', name='verdict', label=...)` and updates the session
    /// ONLY if no human verdict exists on the session.
    pub fn set_llm_verdict(
        &mut self,
        session_id: &str,
        label: &str,
        confidence: f64,
        note: Option<&str>,
    ) -> Result<SessionRecord, StoreError> {
        let norm_label = normalize_verdict_label(label);
        let outcome = verdict_label_to_outcome(norm_label);
        let conf = confidence.clamp(0.0, 1.0);
        let now = now_ms();

        let tx = self.conn.transaction()?;
        let exists: Option<String> = tx
            .query_row(
                "SELECT verdict_source FROM sessions WHERE session_id = ?1",
                [session_id],
                |r| r.get(0),
            )
            .optional()?;
        let Some(cur_source) = exists else {
            return Err(StoreError::NotFound(session_id.to_string()));
        };
        tx.execute(
            "INSERT INTO scores(id, target_type, target_id, source, name, value, label, note, created_at_ms)
             VALUES(?1, 'session', ?2, ?3, 'verdict', ?4, ?5, ?6, ?7)",
            params![
                new_id(),
                session_id,
                ScoreSource::LocalLlm.as_str(),
                conf,
                norm_label,
                note,
                now,
            ],
        )?;
        if cur_source != "human" {
            tx.execute(
                "UPDATE sessions
                 SET verdict_label = ?2,
                     verdict_source = 'llm',
                     verdict_confidence = ?3,
                     outcome = ?4,
                     updated_at_ms = ?5
                 WHERE session_id = ?1",
                params![session_id, norm_label, conf, outcome, now],
            )?;
        }
        tx.commit()?;

        self.get_session(session_id)?
            .ok_or_else(|| StoreError::NotFound(session_id.to_string()))
    }

    pub fn list_session_scores(&self, session_id: &str) -> Result<Vec<ScoreRecord>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, target_type, target_id, source, name, value, label, note, created_at_ms
             FROM scores
             WHERE target_type = 'session' AND target_id = ?1
             ORDER BY created_at_ms DESC",
        )?;
        let rows = stmt.query_map([session_id], |r| {
            Ok(ScoreRecord {
                id: r.get(0)?,
                target_type: r.get(1)?,
                target_id: r.get(2)?,
                source: ScoreSource::from_str_lossy(&r.get::<_, String>(3)?),
                name: r.get(4)?,
                value: r.get(5)?,
                label: r.get(6)?,
                note: r.get(7)?,
                created_at_ms: r.get(8)?,
            })
        })?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    // ------------------------------------------------------------------------
    // Task Evidence-Pack Review Cache
    // ------------------------------------------------------------------------

    pub fn get_task_review_cache(
        &self,
        task_id: &str,
        input_hash: Option<&str>,
    ) -> Result<Option<TaskReviewCacheEntry>, StoreError> {
        let entry = self
            .conn
            .query_row(
                "SELECT task_id, input_hash, provider, review_json, updated_at_ms
                 FROM task_review_cache WHERE task_id = ?1",
                [task_id],
                |r| {
                    Ok(TaskReviewCacheEntry {
                        task_id: r.get(0)?,
                        input_hash: r.get(1)?,
                        provider: r.get(2)?,
                        review_json: r.get(3)?,
                        updated_at_ms: r.get(4)?,
                    })
                },
            )
            .optional()?;
        match (entry, input_hash) {
            (Some(e), Some(expected)) if e.input_hash != expected => Ok(None),
            (other, _) => Ok(other),
        }
    }

    pub fn save_task_review_cache(
        &mut self,
        task_id: &str,
        input_hash: &str,
        provider: &str,
        review_json: &str,
    ) -> Result<(), StoreError> {
        self.conn.execute(
            "INSERT INTO task_review_cache(task_id, input_hash, provider, review_json, updated_at_ms)
             VALUES(?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(task_id) DO UPDATE SET
                input_hash = excluded.input_hash,
                provider = excluded.provider,
                review_json = excluded.review_json,
                updated_at_ms = excluded.updated_at_ms",
            params![task_id, input_hash, provider, review_json, now_ms()],
        )?;
        Ok(())
    }

    pub fn get_session_events(
        &self,
        session_id: &str,
        dotted_prefix: Option<&str>,
        limit: usize,
        offset: usize,
    ) -> Result<Vec<EventCore>, StoreError> {
        let lim = if limit == 0 { 300 } else { limit } as i64;
        let off = offset as i64;
        let mut out = Vec::new();
        if let Some(prefix) = dotted_prefix {
            let pat = format!("{}%", prefix);
            let mut stmt = self.conn.prepare(
                "SELECT e.event_id, e.session_id, e.agent_id, e.dotted_order, e.seq, e.ts_ms, e.kind,
                        e.tool_name, e.is_error, e.short_summary,
                        CASE WHEN length(e.source_path) > 0 THEN e.source_path ELSE s.source_path END,
                        e.byte_offset, e.byte_len, e.external_ref, e.user_origin
                 FROM events_core e
                 JOIN sessions s ON s.session_id = e.session_id
                 WHERE e.session_id = ?1 AND e.dotted_order LIKE ?2
                 ORDER BY e.dotted_order ASC, e.seq ASC
                 LIMIT ?3 OFFSET ?4",
            )?;
            let rows = stmt.query_map(params![session_id, pat, lim, off], Self::map_event)?;
            for r in rows {
                out.push(r?);
            }
        } else {
            let mut stmt = self.conn.prepare(
                "SELECT e.event_id, e.session_id, e.agent_id, e.dotted_order, e.seq, e.ts_ms, e.kind,
                        e.tool_name, e.is_error, e.short_summary,
                        CASE WHEN length(e.source_path) > 0 THEN e.source_path ELSE s.source_path END,
                        e.byte_offset, e.byte_len, e.external_ref, e.user_origin
                 FROM events_core e
                 JOIN sessions s ON s.session_id = e.session_id
                 WHERE e.session_id = ?1
                 ORDER BY e.dotted_order ASC, e.seq ASC
                 LIMIT ?2 OFFSET ?3",
            )?;
            let rows = stmt.query_map(params![session_id, lim, off], Self::map_event)?;
            for r in rows {
                out.push(r?);
            }
        }
        Ok(out)
    }

    pub fn get_event(&self, event_id: &str) -> Result<Option<EventCore>, StoreError> {
        self.conn
            .query_row(
                "SELECT e.event_id, e.session_id, e.agent_id, e.dotted_order, e.seq, e.ts_ms, e.kind,
                        e.tool_name, e.is_error, e.short_summary,
                        CASE WHEN length(e.source_path) > 0 THEN e.source_path ELSE s.source_path END,
                        e.byte_offset, e.byte_len, e.external_ref, e.user_origin
                 FROM events_core e
                 JOIN sessions s ON s.session_id = e.session_id
                 WHERE e.event_id = ?1",
                [event_id],
                Self::map_event,
            )
            .optional()
            .map_err(StoreError::from)
    }

    // ------------------------------------------------------------------------
    // Playbooks & Annotation Queue (L2 + Future Community Sharing Contract)
    // ------------------------------------------------------------------------

    pub fn get_playbook(&self, card_id: &str) -> Result<Option<PlaybookCard>, StoreError> {
        self.conn
            .query_row(
                "SELECT card_id, version, content_hash, supersedes_id, origin, collection_id,
                        visibility, author_ref, status, title, when_to_use, do_this, avoid,
                        dont_use_when, workstream, evidence_count, reuse_count, no_rework_count,
                        peer_reuse_count, peer_no_rework_count, created_at_ms, updated_at_ms
                 FROM playbooks WHERE card_id = ?1",
                [card_id],
                Self::map_playbook,
            )
            .optional()
            .map_err(StoreError::from)
    }

    pub fn find_playbook_by_hash(
        &self,
        collection_id: &str,
        content_hash: &str,
    ) -> Result<Option<PlaybookCard>, StoreError> {
        self.conn
            .query_row(
                "SELECT card_id, version, content_hash, supersedes_id, origin, collection_id,
                        visibility, author_ref, status, title, when_to_use, do_this, avoid,
                        dont_use_when, workstream, evidence_count, reuse_count, no_rework_count,
                        peer_reuse_count, peer_no_rework_count, created_at_ms, updated_at_ms
                 FROM playbooks
                 WHERE collection_id = ?1 AND content_hash = ?2 AND status != 'archived'
                 LIMIT 1",
                params![collection_id, content_hash],
                Self::map_playbook,
            )
            .optional()
            .map_err(StoreError::from)
    }

    /// Upsert a Playbook card with strict `(collection_id, content_hash)` deduplication.
    /// Identical content never inserts a second card; instead evidences merge into the existing
    /// canonical card. Positive FTS5 index deliberately excludes `dont_use_when`.
    /// Returns the canonical `card_id` stored in SQLite.
    pub fn upsert_playbook(
        &mut self,
        card: &PlaybookCard,
        evidences: &[PlaybookEvidence],
    ) -> Result<String, StoreError> {
        let tx = self.conn.transaction()?;
        let effective_hash = card.body.content_hash();

        let existing_by_hash: Option<(String, String)> = tx
            .query_row(
                "SELECT card_id, status FROM playbooks
                 WHERE collection_id = ?1 AND content_hash = ?2 AND status != 'archived'
                 LIMIT 1",
                params![card.collection_id, effective_hash],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;

        let canonical_id = if let Some((existing_id, existing_status)) = existing_by_hash {
            let final_status = if playbook_status_rank(card.status.as_str())
                > playbook_status_rank(&existing_status)
            {
                card.status.as_str()
            } else {
                existing_status.as_str()
            };
            tx.execute(
                "UPDATE playbooks SET
                    supersedes_id = COALESCE(?2, supersedes_id),
                    status = ?3,
                    workstream = COALESCE(workstream, ?4),
                    evidence_count = MAX(evidence_count, ?5),
                    reuse_count = MAX(reuse_count, ?6),
                    no_rework_count = MAX(no_rework_count, ?7),
                    peer_reuse_count = MAX(peer_reuse_count, ?8),
                    peer_no_rework_count = MAX(peer_no_rework_count, ?9),
                    updated_at_ms = MAX(updated_at_ms, ?10)
                 WHERE card_id = ?1",
                params![
                    existing_id,
                    card.supersedes_id,
                    final_status,
                    card.workstream,
                    card.evidence_count,
                    card.reuse_count,
                    card.no_rework_count,
                    card.peer_reuse_count,
                    card.peer_no_rework_count,
                    card.updated_at_ms,
                ],
            )?;
            existing_id
        } else {
            tx.execute(
                "INSERT INTO playbooks(
                    card_id, version, content_hash, supersedes_id, origin, collection_id,
                    visibility, author_ref, status, title, when_to_use, do_this, avoid,
                    dont_use_when, workstream, evidence_count, reuse_count, no_rework_count,
                    peer_reuse_count, peer_no_rework_count, created_at_ms, updated_at_ms
                 ) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,?22)
                 ON CONFLICT(card_id) DO UPDATE SET
                    version=excluded.version,
                    content_hash=excluded.content_hash,
                    supersedes_id=COALESCE(excluded.supersedes_id, playbooks.supersedes_id),
                    visibility=excluded.visibility,
                    status=excluded.status,
                    title=excluded.title,
                    when_to_use=excluded.when_to_use,
                    do_this=excluded.do_this,
                    avoid=excluded.avoid,
                    dont_use_when=excluded.dont_use_when,
                    workstream=COALESCE(excluded.workstream, playbooks.workstream),
                    evidence_count=MAX(playbooks.evidence_count, excluded.evidence_count),
                    reuse_count=MAX(playbooks.reuse_count, excluded.reuse_count),
                    no_rework_count=MAX(playbooks.no_rework_count, excluded.no_rework_count),
                    peer_reuse_count=MAX(playbooks.peer_reuse_count, excluded.peer_reuse_count),
                    peer_no_rework_count=MAX(playbooks.peer_no_rework_count, excluded.peer_no_rework_count),
                    updated_at_ms=excluded.updated_at_ms",
                params![
                    card.card_id,
                    card.version,
                    effective_hash,
                    card.supersedes_id,
                    card.origin.as_str(),
                    card.collection_id,
                    card.visibility.as_str(),
                    card.author_ref,
                    card.status.as_str(),
                    card.body.title,
                    card.body.when_to_use,
                    card.body.do_this,
                    card.body.avoid,
                    card.body.dont_use_when,
                    card.workstream,
                    card.evidence_count,
                    card.reuse_count,
                    card.no_rework_count,
                    card.peer_reuse_count,
                    card.peer_no_rework_count,
                    card.created_at_ms,
                    card.updated_at_ms,
                ],
            )?;
            card.card_id.clone()
        };

        for ev in evidences {
            tx.execute(
                "INSERT OR IGNORE INTO playbook_evidence(card_id, session_id, event_id, event_seq, quote_excerpt)
                 VALUES(?1, ?2, ?3, ?4, ?5)",
                params![
                    canonical_id,
                    ev.session_id,
                    ev.event_id,
                    ev.event_seq,
                    ev.quote_excerpt,
                ],
            )?;
        }

        // Sync evidence count accurately
        let ev_count: i64 = tx.query_row(
            "SELECT COUNT(DISTINCT session_id) FROM playbook_evidence WHERE card_id = ?1",
            [&canonical_id],
            |r| r.get(0),
        )?;
        if ev_count > 0 {
            tx.execute(
                "UPDATE playbooks SET evidence_count = ?2 WHERE card_id = ?1",
                params![canonical_id, ev_count],
            )?;
        }

        // Update FTS5 index (strictly positive text ONLY: title + when_to_use + do_this + avoid;
        // `dont_use_when` is excluded here so recall.rs can use it exclusively as a veto/demotion gate).
        tx.execute(
            "DELETE FROM playbooks_fts WHERE card_id = ?1",
            [&canonical_id],
        )?;
        let positive_text = format!(
            "{} {} {} {}",
            card.body.title, card.body.when_to_use, card.body.do_this, card.body.avoid
        );
        let tokens = tokenize_for_fts(&positive_text);
        if !tokens.is_empty() {
            tx.execute(
                "INSERT INTO playbooks_fts(card_id, collection_id, tokens) VALUES(?1, ?2, ?3)",
                params![canonical_id, card.collection_id, tokens],
            )?;
        }

        tx.commit()?;
        Ok(canonical_id)
    }

    pub fn list_playbooks(
        &self,
        collections: &[String],
        status: Option<PlaybookStatus>,
        limit: usize,
    ) -> Result<Vec<PlaybookCard>, StoreError> {
        let mut sql = String::from(
            "SELECT card_id, version, content_hash, supersedes_id, origin, collection_id,
                    visibility, author_ref, status, title, when_to_use, do_this, avoid,
                    dont_use_when, workstream, evidence_count, reuse_count, no_rework_count,
                    peer_reuse_count, peer_no_rework_count, created_at_ms, updated_at_ms
             FROM playbooks WHERE 1=1",
        );
        let mut bind: Vec<rusqlite::types::Value> = Vec::new();
        if !collections.is_empty() {
            let ph = vec!["?"; collections.len()].join(",");
            sql.push_str(&format!(" AND collection_id IN ({})", ph));
            for c in collections {
                bind.push(c.clone().into());
            }
        }
        if let Some(st) = status {
            sql.push_str(" AND status = ?");
            bind.push(st.as_str().to_string().into());
        } else {
            sql.push_str(" AND status != 'archived'");
        }
        sql.push_str(" ORDER BY CASE status WHEN 'proven' THEN 0 WHEN 'confirmed' THEN 1 WHEN 'candidate' THEN 2 ELSE 3 END, evidence_count DESC, updated_at_ms DESC LIMIT ?");
        bind.push((if limit == 0 { 100 } else { limit } as i64).into());

        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(bind), Self::map_playbook)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn get_playbook_evidence(
        &self,
        card_id: &str,
    ) -> Result<Vec<PlaybookEvidence>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT card_id, session_id, event_id, event_seq, quote_excerpt
             FROM playbook_evidence WHERE card_id = ?1 ORDER BY id ASC LIMIT 8",
        )?;
        let rows = stmt.query_map([card_id], |r| {
            Ok(PlaybookEvidence {
                card_id: r.get(0)?,
                session_id: r.get(1)?,
                event_id: r.get(2)?,
                event_seq: r.get(3)?,
                quote_excerpt: r.get(4)?,
            })
        })?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    /// 1-keystroke Annotation Queue decision (`Y` Confirm, `N` Archive, `P` Prove).
    /// Writes both updated playbook status and a decoupled `scores(source=local_human)` entry.
    pub fn review_playbook(
        &mut self,
        card_id: &str,
        action: ReviewAction,
        note: Option<&str>,
    ) -> Result<PlaybookCard, StoreError> {
        let now = now_ms();
        let (new_status, score_name, score_val) = match action {
            ReviewAction::Confirm => (PlaybookStatus::Confirmed, "human_review", 1.0),
            ReviewAction::Archive => (PlaybookStatus::Archived, "human_review", 0.0),
            ReviewAction::Prove => (PlaybookStatus::Proven, "human_proven", 1.0),
        };
        let tx = self.conn.transaction()?;
        let changed = tx.execute(
            "UPDATE playbooks SET status = ?2, updated_at_ms = ?3 WHERE card_id = ?1",
            params![card_id, new_status.as_str(), now],
        )?;
        if changed == 0 {
            return Err(StoreError::NotFound(card_id.to_string()));
        }
        tx.execute(
            "INSERT INTO scores(id, target_type, target_id, source, name, value, note, created_at_ms)
             VALUES(?1, 'playbook', ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                new_id(),
                card_id,
                ScoreSource::LocalHuman.as_str(),
                score_name,
                score_val,
                note,
                now,
            ],
        )?;
        tx.commit()?;

        self.conn
            .query_row(
                "SELECT card_id, version, content_hash, supersedes_id, origin, collection_id,
                        visibility, author_ref, status, title, when_to_use, do_this, avoid,
                        dont_use_when, workstream, evidence_count, reuse_count, no_rework_count,
                        peer_reuse_count, peer_no_rework_count, created_at_ms, updated_at_ms
                 FROM playbooks WHERE card_id = ?1",
                [card_id],
                Self::map_playbook,
            )
            .map_err(StoreError::from)
    }

    pub fn record_recall_outcome(&mut self, rec: &RecallOutcome) -> Result<(), StoreError> {
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO recall_outcomes(id, card_id, mode, query_text, matched_score, follow_up_session_id, outcome, created_at_ms)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
            params![
                rec.id,
                rec.card_id,
                rec.mode.as_str(),
                rec.query_text,
                rec.matched_score,
                rec.follow_up_session_id,
                rec.outcome.as_str(),
                rec.created_at_ms,
            ],
        )?;
        let inc_no_rework = if matches!(rec.outcome, core_model::RecallVerdict::NoRework) {
            1
        } else {
            0
        };
        let inc_reuse = if matches!(
            rec.mode,
            core_model::RecallMode::ManualCopy | core_model::RecallMode::On
        ) {
            1
        } else {
            0
        };
        if inc_reuse > 0 || inc_no_rework > 0 {
            tx.execute(
                "UPDATE playbooks
                 SET reuse_count = reuse_count + ?2,
                     no_rework_count = no_rework_count + ?3,
                     status = CASE WHEN no_rework_count + ?3 >= 1 THEN 'proven' ELSE status END,
                     updated_at_ms = ?4
                 WHERE card_id = ?1",
                params![rec.card_id, inc_reuse, inc_no_rework, now_ms()],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    // ------------------------------------------------------------------------
    // FTS5 helpers used by `recall.rs`
    // ------------------------------------------------------------------------

    pub(crate) fn fts_playbook_candidates(
        &self,
        fts_expr: &str,
        collections: &[String],
        limit: usize,
    ) -> Result<Vec<PlaybookCard>, StoreError> {
        if fts_expr.is_empty() {
            return Ok(Vec::new());
        }
        let mut sql = String::from(
            "SELECT p.card_id, p.version, p.content_hash, p.supersedes_id, p.origin, p.collection_id,
                    p.visibility, p.author_ref, p.status, p.title, p.when_to_use, p.do_this, p.avoid,
                    p.dont_use_when, p.workstream, p.evidence_count, p.reuse_count, p.no_rework_count,
                    p.peer_reuse_count, p.peer_no_rework_count, p.created_at_ms, p.updated_at_ms
             FROM playbooks_fts f
             JOIN playbooks p ON p.card_id = f.card_id
             WHERE playbooks_fts MATCH ?1 AND p.status != 'archived'",
        );
        let mut bind: Vec<rusqlite::types::Value> = vec![fts_expr.to_string().into()];
        if !collections.is_empty() {
            let ph = vec!["?"; collections.len()].join(",");
            sql.push_str(&format!(" AND p.collection_id IN ({})", ph));
            for c in collections {
                bind.push(c.clone().into());
            }
        }
        sql.push_str(" ORDER BY bm25(playbooks_fts) ASC LIMIT ?");
        bind.push((limit as i64).into());

        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(bind), Self::map_playbook)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub(crate) fn fts_session_candidates(
        &self,
        fts_expr: &str,
        limit: usize,
    ) -> Result<Vec<SessionRecord>, StoreError> {
        if fts_expr.is_empty() {
            return Ok(Vec::new());
        }
        let sql = format!(
            "SELECT {}
             FROM sessions_fts f
             JOIN sessions s ON s.session_id = f.session_id
             WHERE sessions_fts MATCH ?1 AND s.is_subagent = 0
             ORDER BY bm25(sessions_fts) ASC
             LIMIT ?2",
            SESSION_SELECT_COLS_S
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params![fts_expr, limit as i64], Self::map_session)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    // ------------------------------------------------------------------------
    // Dashboard / Onboarding Overview
    // ------------------------------------------------------------------------

    pub fn overview_stats(&self) -> Result<OverviewStats, StoreError> {
        let cutoff_30d = now_ms() - 30_i64 * 24 * 3600 * 1000;
        let total_sessions: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM sessions WHERE is_subagent = 0",
            [],
            |r| r.get(0),
        )?;
        let recent_30d_sessions: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM sessions WHERE is_subagent = 0 AND ended_at_ms >= ?1",
            [cutoff_30d],
            |r| r.get(0),
        )?;
        let high_value_sessions: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM sessions WHERE is_subagent = 0 AND triage_bucket = 'high_value'",
            [],
            |r| r.get(0),
        )?;
        let candidate_sessions: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM sessions WHERE is_subagent = 0 AND triage_bucket = 'candidate'",
            [],
            |r| r.get(0),
        )?;
        let noise_sessions: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM sessions WHERE is_subagent = 0 AND triage_bucket = 'noise'",
            [],
            |r| r.get(0),
        )?;
        let total_events_core: i64 =
            self.conn
                .query_row("SELECT COUNT(*) FROM events_core", [], |r| r.get(0))?;
        let total_playbooks: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM playbooks WHERE status != 'archived'",
            [],
            |r| r.get(0),
        )?;
        let pending_review_playbooks: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM playbooks WHERE status = 'candidate'",
            [],
            |r| r.get(0),
        )?;
        let confirmed_playbooks: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM playbooks WHERE status = 'confirmed'",
            [],
            |r| r.get(0),
        )?;
        let proven_playbooks: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM playbooks WHERE status = 'proven'",
            [],
            |r| r.get(0),
        )?;
        let shadow_hits_total: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM recall_outcomes WHERE mode = 'shadow'",
            [],
            |r| r.get(0),
        )?;

        let mut agent_stmt = self.conn.prepare(
            "SELECT agent_id, COUNT(*) AS n FROM sessions WHERE is_subagent = 0 GROUP BY agent_id ORDER BY n DESC",
        )?;
        let agent_counts = agent_stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?
            .collect::<Result<Vec<_>, _>>()?;

        let mut ws_stmt = self.conn.prepare(
            "SELECT COALESCE(cluster_id, 'general') AS cid,
                    COUNT(*) AS n,
                    SUM(CASE WHEN triage_bucket = 'high_value' THEN 1 ELSE 0 END) AS hv,
                    SUM(CASE WHEN error_count > 0 THEN 1 ELSE 0 END) AS errs,
                    SUM(user_correction_count) AS corr,
                    MAX(ended_at_ms) AS latest
             FROM sessions
             WHERE is_subagent = 0 AND triage_bucket != 'noise'
             GROUP BY cid
             ORDER BY hv DESC, n DESC
             LIMIT 8",
        )?;
        let workstreams = ws_stmt
            .query_map([], |r| {
                let cid: String = r.get(0)?;
                Ok(WorkstreamSummary {
                    label: workstream_display_label(&cid).to_string(),
                    cluster_id: cid,
                    session_count: r.get(1)?,
                    high_value_count: r.get(2)?,
                    error_sessions: r.get(3)?,
                    correction_total: r.get(4)?,
                    latest_ts_ms: r.get(5)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;

        Ok(OverviewStats {
            total_sessions,
            recent_30d_sessions,
            high_value_sessions,
            candidate_sessions,
            noise_sessions,
            total_events_core,
            total_playbooks,
            pending_review_playbooks,
            confirmed_playbooks,
            proven_playbooks,
            shadow_hits_total,
            db_size_bytes: self.db_size_bytes(),
            agent_counts,
            workstreams,
        })
    }

    // ------------------------------------------------------------------------
    // Row mappers
    // ------------------------------------------------------------------------

    fn map_session(r: &Row<'_>) -> rusqlite::Result<SessionRecord> {
        let reasons_str: String = r.get(13)?;
        let digest_str: Option<String> = r.get(17)?;
        Ok(SessionRecord {
            session_id: r.get(0)?,
            agent_id: r.get(1)?,
            source_path: r.get(2)?,
            directory: r.get(3)?,
            started_at_ms: r.get(4)?,
            ended_at_ms: r.get(5)?,
            event_count: r.get(6)?,
            turn_count: r.get(7)?,
            error_count: r.get(8)?,
            user_correction_count: r.get(9)?,
            is_subagent: r.get::<_, i64>(10)? != 0,
            triage_score: r.get(11)?,
            triage_bucket: TriageBucket::from_str_lossy(&r.get::<_, String>(12)?),
            triage_reasons: serde_json::from_str(&reasons_str).unwrap_or_default(),
            cluster_id: r.get(14)?,
            clean_goal: r.get(15)?,
            outcome: SessionOutcome::from_str_lossy(&r.get::<_, String>(16)?),
            digest: digest_str.and_then(|s| serde_json::from_str(&s).ok()),
            updated_at_ms: r.get(18)?,
            session_kind: r.get(19)?,
            real_input_tokens: r.get(20)?,
            real_output_tokens: r.get(21)?,
            real_cache_tokens: r.get(22)?,
            token_source: r.get(23)?,
            active_duration_secs: r.get(24)?,
            user_interrupt_count: r.get(25)?,
            agent_error_count: r.get(26)?,
            tool_error_count: r.get(27)?,
            verdict_label: r.get(28)?,
            verdict_source: r.get(29)?,
            verdict_confidence: r.get(30)?,
            derive_version: r.get(31)?,
            queued_count: r.get(32)?,
            auto_kind: r.get(33)?,
            parent_session_id: r.get(34)?,
        })
    }

    fn map_event(r: &Row<'_>) -> rusqlite::Result<EventCore> {
        Ok(EventCore {
            event_id: r.get(0)?,
            session_id: r.get(1)?,
            agent_id: r.get(2)?,
            dotted_order: r.get(3)?,
            seq: r.get(4)?,
            ts_ms: r.get(5)?,
            kind: EventKind::from_str_lossy(&r.get::<_, String>(6)?),
            tool_name: r.get(7)?,
            is_error: r.get::<_, i64>(8)? != 0,
            short_summary: r.get(9)?,
            pointer: PayloadPointer {
                source_path: r.get(10)?,
                byte_offset: r.get::<_, i64>(11)? as u64,
                byte_len: r.get::<_, i64>(12)? as u32,
                external_ref: r.get(13)?,
            },
            user_origin: r.get(14)?,
        })
    }

    fn map_playbook(r: &Row<'_>) -> rusqlite::Result<PlaybookCard> {
        Ok(PlaybookCard {
            card_id: r.get(0)?,
            version: r.get(1)?,
            content_hash: r.get(2)?,
            supersedes_id: r.get(3)?,
            origin: PlaybookOrigin::from_str_lossy(&r.get::<_, String>(4)?),
            collection_id: r.get(5)?,
            visibility: PlaybookVisibility::from_str_lossy(&r.get::<_, String>(6)?),
            author_ref: r.get(7)?,
            status: PlaybookStatus::from_str_lossy(&r.get::<_, String>(8)?),
            body: PlaybookBody {
                title: r.get(9)?,
                when_to_use: r.get(10)?,
                do_this: r.get(11)?,
                avoid: r.get(12)?,
                dont_use_when: r.get(13)?,
            },
            workstream: r.get(14)?,
            evidence_count: r.get(15)?,
            reuse_count: r.get(16)?,
            no_rework_count: r.get(17)?,
            peer_reuse_count: r.get(18)?,
            peer_no_rework_count: r.get(19)?,
            created_at_ms: r.get(20)?,
            updated_at_ms: r.get(21)?,
        })
    }
}

pub fn workstream_display_label(cluster_id: &str) -> &'static str {
    match cluster_id {
        "ui-design" => "界面原型与前端交互",
        "debug-ops" => "工具排错与本地环境",
        "research-writing" => "调研分析与内容写作",
        "data-backend" => "数据管线与后端开发",
        "agent-workflow" => "AI 工作流与自动化",
        _ => "综合探索与日常任务",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recall::{GateConfig, RecallQuery};

    #[test]
    fn playbook_upsert_review_and_4gate_recall_work_end_to_end() {
        let mut store = Store::open_in_memory().unwrap();
        let card = PlaybookCard::new_local_candidate(
            PlaybookBody {
                title: "本地接口 503 超时先查真实阻塞文件".into(),
                when_to_use: "排查本地服务接口 503 超时或 Cursor 620MB 数据库阻塞时".into(),
                do_this: "先用只读脚本查表结构与阻塞文件，改为直读索引加后台异步刷新".into(),
                avoid: "不要盲目调大 timeout 或加静默重试掩盖 503 超时根因".into(),
                dont_use_when: "单行语法报错或明确空指针时直接修即可".into(),
            },
            Some("debug-ops".into()),
        );
        let ev = PlaybookEvidence {
            card_id: card.card_id.clone(),
            session_id: "sess-1".into(),
            event_id: None,
            event_seq: Some(12),
            quote_excerpt: "拉列表耗时 12 秒报 503，发现 Cursor state.vscdb 620MB 阻塞".into(),
        };
        store.upsert_playbook(&card, &[ev]).unwrap();
        let confirmed = store
            .review_playbook(&card.card_id, ReviewAction::Confirm, Some("很准"))
            .unwrap();
        assert_eq!(confirmed.status, PlaybookStatus::Confirmed);

        let mut q = RecallQuery::local_interactive("排查本地接口 503 超时 阻塞问题");
        q.gate = GateConfig::interactive_search();
        let res = store.recall(&q).unwrap();
        assert!(!res.playbooks.is_empty());
        assert_eq!(res.playbooks[0].card.card_id, card.card_id);
        assert!(res.copy_snippet.contains("503"));
    }

    #[test]
    fn community_collection_isolation_and_union_search() {
        let mut store = Store::open_in_memory().unwrap();
        let mut planet_card = PlaybookCard::new_local_candidate(
            PlaybookBody {
                title: "Tailwind 弹窗必须锁死 hidden 隐藏态".into(),
                when_to_use: "用 Tailwind CSS 和原生 hidden 属性控制弹窗显隐时".into(),
                do_this: "在样式顶部写死 [hidden] display none important".into(),
                avoid: "不要让 flex 覆盖 hidden 导致遮罩盖住首页".into(),
                dont_use_when: "使用 React 条件渲染时无需此条".into(),
            },
            Some("ui-design".into()),
        );
        planet_card.origin = PlaybookOrigin::Community;
        planet_card.collection_id = "planet:product-design".into();
        planet_card.status = PlaybookStatus::Proven;
        planet_card.peer_reuse_count = 53;
        planet_card.peer_no_rework_count = 51;
        store.upsert_playbook(&planet_card, &[]).unwrap();

        // Searching local-only must NOT leak community card
        let local_res = store
            .recall(&RecallQuery::local_interactive("Tailwind 弹窗 hidden 遮罩"))
            .unwrap();
        assert!(local_res.playbooks.is_empty());

        // Searching local + joined planet finds it immediately with zero engine rewrite!
        let mut union_q = RecallQuery::local_interactive("Tailwind 弹窗 hidden 遮罩");
        union_q.collections = vec!["local".into(), "planet:product-design".into()];
        let union_res = store.recall(&union_q).unwrap();
        assert_eq!(union_res.playbooks.len(), 1);
        assert_eq!(
            union_res.playbooks[0].card.origin,
            PlaybookOrigin::Community
        );
    }

    #[test]
    fn playbook_content_hash_dedups_and_excludes_dont_use_when_from_fts() {
        let mut store = Store::open_in_memory().unwrap();
        let body = PlaybookBody {
            title: "数据库迁移前先检查列是否存在".into(),
            when_to_use: "给已有 SQLite 库新增字段做兼容升级时".into(),
            do_this: "先读 PRAGMA table_info 再对缺失列执行 ALTER TABLE".into(),
            avoid: "不要直接执行无条件的 ALTER TABLE 导致老库打开崩溃".into(),
            dont_use_when: "ZEBRA_UNIQUE_VETO_TOKEN 纯内存临时测试无需迁移".into(),
        };
        let card1 = PlaybookCard::new_local_candidate(body.clone(), Some("data-backend".into()));
        let card2 = PlaybookCard::new_local_candidate(body.clone(), Some("data-backend".into()));
        assert_ne!(card1.card_id, card2.card_id);

        let ev1 = PlaybookEvidence {
            card_id: card1.card_id.clone(),
            session_id: "sess-a".into(),
            event_id: None,
            event_seq: Some(1),
            quote_excerpt: "老库打开报 duplicate column".into(),
        };
        let ev2 = PlaybookEvidence {
            card_id: card2.card_id.clone(),
            session_id: "sess-b".into(),
            event_id: None,
            event_seq: Some(2),
            quote_excerpt: "二次点击保存不能出两张卡".into(),
        };

        let id1 = store.upsert_playbook(&card1, &[ev1]).unwrap();
        let id2 = store.upsert_playbook(&card2, &[ev2]).unwrap();
        assert_eq!(id1, card1.card_id);
        assert_eq!(
            id2, card1.card_id,
            "duplicate content_hash must reuse first card_id"
        );

        let all = store.list_playbooks(&["local".into()], None, 50).unwrap();
        assert_eq!(
            all.len(),
            1,
            "identical content must never insert a second card"
        );
        assert_eq!(
            all[0].evidence_count, 2,
            "evidences from duplicate submit should merge"
        );

        // Positive FTS search must find title/do_this terms, NOT dont_use_when terms!
        let pos_hits = store
            .fts_playbook_candidates("pragma OR sqlite", &["local".into()], 10)
            .unwrap();
        assert_eq!(pos_hits.len(), 1);

        let veto_hits = store
            .fts_playbook_candidates("zebra_unique_veto_token", &["local".into()], 10)
            .unwrap();
        assert!(
            veto_hits.is_empty(),
            "dont_use_when must NEVER appear in positive playbooks_fts index"
        );
    }

    #[test]
    fn legacy_v2_db_migrates_safely_and_reingest_respects_human_verdict() {
        let dir = std::env::temp_dir().join(format!("trace-mig-test-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("legacy_v2.sqlite3");

        // 1. Create a genuine legacy v2 schema (missing 13 session columns, scores.label, task_review_cache)
        {
            let conn = Connection::open(&db_path).unwrap();
            conn.execute_batch(
                "CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
                 INSERT INTO meta VALUES('schema_version', '2');
                 CREATE TABLE sessions (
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
                    updated_at_ms INTEGER NOT NULL
                 );
                 CREATE TABLE scores (
                    id TEXT PRIMARY KEY,
                    target_type TEXT NOT NULL,
                    target_id TEXT NOT NULL,
                    source TEXT NOT NULL,
                    name TEXT NOT NULL,
                    value REAL NOT NULL,
                    note TEXT,
                    created_at_ms INTEGER NOT NULL
                 );
                 INSERT INTO sessions(session_id, agent_id, source_path, turn_count, clean_goal, outcome, updated_at_ms)
                 VALUES('s-old', 'claude-code', '/tmp/a.jsonl', 3, '<command-name>/clear</command-name>', 'smooth', 1000);",
            )
            .unwrap();
        }

        // 2. Open with Store::open -> must migrate safely without error!
        let mut store = Store::open(&db_path).unwrap();
        let old = store.get_session("s-old").unwrap().unwrap();
        assert_eq!(old.derive_version, 1);
        assert_eq!(old.session_kind, "interactive");

        // 3. Re-ingest overwrites stale derived fields (`clean_goal`, `outcome`, `tokens`, etc.)
        let mut updated = old.clone();
        updated.clean_goal = "真实目标标题".into();
        updated.turn_count = 4;
        updated.real_output_tokens = 12345;
        updated.token_source = "usage".into();
        updated.active_duration_secs = 420;
        updated.verdict_label = "recovered".into();
        updated.verdict_source = "rule".into();
        updated.outcome = SessionOutcome::Recovered;
        updated.derive_version = core_model::CURRENT_DERIVE_VERSION;
        store
            .upsert_ingest_batch(&[], &[updated.clone()], &[], &[])
            .unwrap();
        let after = store.get_session("s-old").unwrap().unwrap();
        assert_eq!(after.clean_goal, "真实目标标题");
        assert_eq!(after.real_output_tokens, 12345);
        assert_eq!(after.verdict_label, "recovered");
        assert_eq!(after.outcome, SessionOutcome::Recovered);
        assert_eq!(after.derive_version, core_model::CURRENT_DERIVE_VERSION);

        // 4. Human verdict overrides rule and survives subsequent re-ingest!
        let judged = store
            .set_human_verdict("s-old", "failed", Some("用户确认翻车"))
            .unwrap();
        assert_eq!(judged.verdict_label, "failed");
        assert_eq!(judged.verdict_source, "human");
        assert_eq!(judged.outcome, SessionOutcome::Unresolved);

        let mut reingest = updated.clone();
        reingest.verdict_label = "smooth".into();
        reingest.outcome = SessionOutcome::Smooth;
        reingest.real_output_tokens = 20000;
        store
            .upsert_ingest_batch(&[], &[reingest], &[], &[])
            .unwrap();
        let preserved = store.get_session("s-old").unwrap().unwrap();
        assert_eq!(
            preserved.verdict_label, "failed",
            "human verdict must always win"
        );
        assert_eq!(preserved.verdict_source, "human");
        assert_eq!(preserved.outcome, SessionOutcome::Unresolved);
        assert_eq!(
            preserved.real_output_tokens, 20000,
            "non-verdict facts still refresh"
        );

        // 5. Task review cache respects input_hash
        store
            .save_task_review_cache("task:demo", "hash-v1", "codex", "{\"ok\":true}")
            .unwrap();
        assert!(store
            .get_task_review_cache("task:demo", Some("hash-v1"))
            .unwrap()
            .is_some());
        assert!(store
            .get_task_review_cache("task:demo", Some("hash-v2"))
            .unwrap()
            .is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn d8_archives_existing_template_cards_and_offline_review_emits_no_cards() {
        let dir = std::env::temp_dir().join(format!("trace-d8-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("d8.sqlite3");

        {
            let mut store = Store::open(&db_path).unwrap();
            let real_card = PlaybookCard::new_local_candidate(
                PlaybookBody {
                    title: "市值异常先核原表单位".into(),
                    when_to_use: "核对财报单位时".into(),
                    do_this: "先查原表货币和量纲再算估值".into(),
                    avoid: "不要混用百万和十亿".into(),
                    dont_use_when: "纯文本整理".into(),
                },
                Some("research".into()),
            );
            let tpl1 = PlaybookCard::new_local_candidate(
                PlaybookBody {
                    title: "Traces 复盘候选卡".into(),
                    when_to_use: "在「Traces」执行多步修改或排查时".into(),
                    do_this: "开工先确保「先核实目标范围再动手」，改完跑一次真实命令校验再交付"
                        .into(),
                    avoid: "出现纠偏连续 2 次未解决时不要盲改".into(),
                    dont_use_when: "纯概念问答".into(),
                },
                Some("debug".into()),
            );
            let tpl2 = PlaybookCard::new_local_candidate(
                PlaybookBody {
                    title: "首页改版 避坑复盘".into(),
                    when_to_use: "处理同类任务时".into(),
                    do_this: "动手前先对齐目标范围与验收标准，分小步交付并及时自检。".into(),
                    avoid: "不要违背边界".into(),
                    dont_use_when: "简单查询".into(),
                },
                Some("ui".into()),
            );
            store.upsert_playbook(&real_card, &[]).unwrap();
            store.upsert_playbook(&tpl1, &[]).unwrap();
            store.upsert_playbook(&tpl2, &[]).unwrap();
            // Simulate a pre-migration DB where D8 has not yet run
            store
                .conn_mut()
                .execute(
                    "DELETE FROM meta WHERE key = 'archived_template_cards_v1'",
                    [],
                )
                .unwrap();
        }

        // Re-open triggers migration D8
        let store = Store::open(&db_path).unwrap();
        let active = store.list_playbooks(&["local".into()], None, 50).unwrap();
        assert_eq!(
            active.len(),
            1,
            "only real card should remain active, got: {:?}",
            active.iter().map(|c| &c.body.title).collect::<Vec<_>>()
        );
        assert_eq!(active[0].body.title, "市值异常先核原表单位");

        // Offline review must NOT emit template candidate cards
        let pkt = crate::tasks::EvidencePacket {
            task_id: "dir:/tmp/demo".into(),
            task_name: "demo".into(),
            role_id: "general".into(),
            role_title: "综合".into(),
            window_days: 30,
            input_hash: "h1".into(),
            feature_comparisons: vec![],
            sessions: vec![
                crate::tasks::EvidencePacketSession {
                    session_id: "s1".into(),
                    agent_id: "codex".into(),
                    goal: "修复路由".into(),
                    verdict_label: "recovered".into(),
                    verdict_source: "rule".into(),
                    turn_count: 3,
                    correction_count: 1,
                    interrupt_count: 0,
                    agent_error_count: 0,
                    tool_error_count: 0,
                    events: vec![crate::tasks::EvidenceEventSample {
                        event_id: "s1@10".into(),
                        event_seq: 1,
                        kind: "user".into(),
                        tool_name: None,
                        is_error: false,
                        role_hint: "turning_point".into(),
                        text: "不对，改错了".into(),
                    }],
                },
                crate::tasks::EvidencePacketSession {
                    session_id: "s2".into(),
                    agent_id: "codex".into(),
                    goal: "加单测".into(),
                    verdict_label: "smooth".into(),
                    verdict_source: "rule".into(),
                    turn_count: 2,
                    correction_count: 0,
                    interrupt_count: 0,
                    agent_error_count: 0,
                    tool_error_count: 0,
                    events: vec![crate::tasks::EvidenceEventSample {
                        event_id: "s2@10".into(),
                        event_seq: 1,
                        kind: "user".into(),
                        tool_name: None,
                        is_error: false,
                        role_hint: "goal".into(),
                        text: "补齐单测".into(),
                    }],
                },
            ],
        };
        let rev = crate::tasks::build_evidence_offline_review(&pkt);
        assert!(
            rev.candidate_cards.is_empty(),
            "D8: offline review must not generate template candidate cards"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn d1_migration_remaps_playbook_evidence_event_ids_and_clears_review_cache() {
        let dir = std::env::temp_dir().join(format!("trace-d1-mig-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("d1_mig.sqlite3");

        {
            let mut store = Store::open(&db_path).unwrap();
            let now = now_ms();
            let sess = SessionRecord {
                session_id: "claude:s1".into(),
                agent_id: "claude-code".into(),
                source_path: "/tmp/s1.jsonl".into(),
                updated_at_ms: now,
                ..Default::default()
            };
            let evs = vec![
                EventCore {
                    event_id: "claude:s1:1".into(),
                    session_id: "claude:s1".into(),
                    agent_id: "claude-code".into(),
                    dotted_order: "t1.e1".into(),
                    seq: 1,
                    ts_ms: now - 10_000,
                    kind: EventKind::User,
                    tool_name: None,
                    is_error: false,
                    short_summary: "hello".into(),
                    pointer: PayloadPointer {
                        source_path: "/tmp/s1.jsonl".into(),
                        byte_offset: 0,
                        byte_len: 50,
                        external_ref: None,
                    },
                    user_origin: Some("typed".into()),
                },
                EventCore {
                    event_id: "claude:s1:2".into(),
                    session_id: "claude:s1".into(),
                    agent_id: "claude-code".into(),
                    dotted_order: "t1.e2".into(),
                    seq: 2,
                    ts_ms: now - 5_000,
                    kind: EventKind::ToolCall,
                    tool_name: Some("read".into()),
                    is_error: false,
                    short_summary: "read a.rs".into(),
                    pointer: PayloadPointer {
                        source_path: "/tmp/s1.jsonl".into(),
                        byte_offset: 120,
                        byte_len: 80,
                        external_ref: None,
                    },
                    user_origin: None,
                },
                EventCore {
                    event_id: "claude:s1:3".into(),
                    session_id: "claude:s1".into(),
                    agent_id: "claude-code".into(),
                    dotted_order: "t1.e3".into(),
                    seq: 3,
                    ts_ms: now - 5_000,
                    kind: EventKind::Assistant,
                    tool_name: None,
                    is_error: false,
                    short_summary: "done".into(),
                    pointer: PayloadPointer {
                        source_path: "/tmp/s1.jsonl".into(),
                        byte_offset: 120,
                        byte_len: 80,
                        external_ref: None,
                    },
                    user_origin: None,
                },
            ];
            store.upsert_ingest_batch(&[], &[sess], &evs, &[]).unwrap();

            let card = PlaybookCard::new_local_candidate(
                PlaybookBody {
                    title: "有效卡片".into(),
                    when_to_use: "测试".into(),
                    do_this: "按步骤执行".into(),
                    avoid: "不跳过校验".into(),
                    dont_use_when: "无关".into(),
                },
                None,
            );
            let pe = PlaybookEvidence {
                card_id: card.card_id.clone(),
                session_id: "claude:s1".into(),
                event_id: Some("claude:s1:3".into()),
                event_seq: Some(3),
                quote_excerpt: "done".into(),
            };
            store.upsert_playbook(&card, &[pe]).unwrap();
            store
                .save_task_review_cache("dir:/tmp/app", "h1", "codex", "{}")
                .unwrap();
            // Simulate pre-D1 DB
            store
                .conn_mut()
                .execute("DELETE FROM meta WHERE key = 'event_id_v4_migrated'", [])
                .unwrap();
        }

        let store = Store::open(&db_path).unwrap();
        // 1. task_review_cache cleared
        assert!(store
            .get_task_review_cache("dir:/tmp/app", None)
            .unwrap()
            .is_none());
        // 2. events_core migrated to byte_offset format
        let evs = store.get_session_events("claude:s1", None, 20, 0).unwrap();
        assert_eq!(evs[0].event_id, "claude:s1@0");
        assert_eq!(evs[1].event_id, "claude:s1@120.0");
        assert_eq!(evs[2].event_id, "claude:s1@120.1");
        // 3. playbook_evidence.event_id remapped accurately!
        let cards = store.list_playbooks(&["local".into()], None, 10).unwrap();
        let ev_links = store.get_playbook_evidence(&cards[0].card_id).unwrap();
        assert_eq!(ev_links[0].event_id.as_deref(), Some("claude:s1@120.1"));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
