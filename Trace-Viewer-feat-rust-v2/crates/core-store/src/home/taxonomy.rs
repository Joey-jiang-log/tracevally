use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use core_model::{
    now_ms, redact_text, PlaybookCard, PlaybookStatus, SessionOutcome, SessionRecord, TriageBucket,
};
use rusqlite::params;
use serde::{Deserialize, Serialize};

use crate::db::{Store, StoreError};
use crate::tasks::{clean_natural_quote, derive_task_folder};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoleThread {
    pub session_id: String,
    pub agent_id: String,
    pub title: String,
    pub outcome: String,
    pub ended_at_ms: i64,
    pub error_count: i64,
    pub correction_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoleCard {
    pub role_id: String,
    pub role_title: String,
    pub role_subtitle: String,
    pub plot_label: String,
    pub energy_share_pct: f64,
    pub session_count: i64,
    pub recent_30d_count: i64,
    pub high_value_count: i64,
    pub smooth_rate_pct: f64,
    pub error_count: i64,
    pub correction_count: i64,
    pub friction_level: String, // "low" | "medium" | "high"
    pub main_threads: Vec<RoleThread>,
    pub friction_signals: Vec<String>,
    pub playbook_count: i64,
    pub confirmed_playbook_count: i64,
    pub top_playbook_titles: Vec<String>,
    pub agent_mix: Vec<(String, i64)>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HomeBrief {
    pub total_sessions: i64,
    pub substantive_sessions: i64,
    pub noise_filtered_pct: f64,
    pub recent_30d_sessions: i64,
    pub high_value_sessions: i64,
    pub total_playbooks: i64,
    pub pending_review_playbooks: i64,
    pub confirmed_or_proven_playbooks: i64,
    pub headline_insight: String,
    pub friction_callout: String,
    pub db_size_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoleTaxonomyItem {
    pub role_id: String,
    pub role_title: String,
    pub role_subtitle: String,
    pub plot_label: String,
    #[serde(default)]
    pub folder_keys: Vec<String>,
    #[serde(default)]
    pub keywords: Vec<String>,
    #[serde(default = "default_tax_source")]
    pub source: String, // "ai" | "user" | "default"
    #[serde(default)]
    pub updated_at_ms: i64,
}

fn default_tax_source() -> String {
    "ai".into()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaxonomyApplyReport {
    pub roles_saved: usize,
    pub sessions_reclassified: usize,
    pub general_before_pct: f64,
    pub general_after_pct: f64,
    pub roles: Vec<RoleTaxonomyItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HomeAtlas {
    pub brief: HomeBrief,
    pub roles: Vec<RoleCard>,
    pub taxonomy_source: String, // "ai" | "user" | "default"
    pub wiki_dir: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WikiExportReport {
    pub wiki_dir: String,
    pub files_written: usize,
    pub roles_written: usize,
    pub playbooks_written: usize,
}

/// Universal neutral cold-start defaults before AI discovers the user's personal role taxonomy.
pub fn role_meta(cluster_id: &str) -> (&'static str, &'static str) {
    match cluster_id {
        "ui-design" => (
            "界面与体验设计",
            "界面原型、排版布局、视觉风格与交互流程打磨",
        ),
        "agent-workflow" => (
            "AI 流程与自动化",
            "多 Agent 协作、记忆沉淀、提示词工程与自动化工具链",
        ),
        "debug-ops" => (
            "工程构建与排错",
            "环境排查、性能调优、代码构建打包与发布验收",
        ),
        "research-writing" => ("调研与内容写作", "资料检索、深度分析、文档总结与表达润色"),
        "data-backend" => (
            "数据与脚本工具",
            "数据整理、接口开发、数据库设计与批处理脚本",
        ),
        _ => ("综合探索与杂项", "跨主题问题拆解、快速试错与日常多工具协作"),
    }
}

fn default_plot_label(role_id: &str, role_title: &str) -> String {
    match role_id {
        "ui-design" => "设计田".into(),
        "agent-workflow" => "流程田".into(),
        "debug-ops" => "工程田".into(),
        "research-writing" => "写作田".into(),
        "data-backend" => "数据田".into(),
        "general" => "探索田".into(),
        _ => {
            let short: String = role_title.chars().take(4).collect();
            format!("{}田", short)
        }
    }
}

/// Strip noisy URLs, prompt boilerplate, and raw local paths so Role Home cards show clean human intent.
fn clean_thread_title(raw: &str) -> String {
    let mut s = redact_text(raw).redacted;
    for prefix in [
        "1. Primary Request and Intent:",
        "Primary Request and Intent:",
        "**Role.**",
        "<local-command-caveat>",
        "The user wants to",
        "Fetch and follow the instructions at",
    ] {
        if let Some(rest) = s.strip_prefix(prefix) {
            s = rest.trim().to_string();
        }
    }
    s = s.replace("**", "").replace("<LOCAL_PATH>", "");
    let without_urls: String = s
        .split_whitespace()
        .filter(|tok| !tok.starts_with("http://") && !tok.starts_with("https://"))
        .collect::<Vec<_>>()
        .join(" ");
    if without_urls.chars().count() >= 6 {
        s = without_urls;
    }
    let trimmed = s.trim();
    if trimmed.chars().count() <= 46 {
        trimmed.to_string()
    } else {
        let mut out: String = trimmed.chars().take(46).collect();
        out.push('…');
        out
    }
}

impl Store {
    pub fn list_role_taxonomy(&self) -> Result<Vec<RoleTaxonomyItem>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT role_id, role_title, role_subtitle, plot_label, folder_keys_json, keywords_json, source, updated_at_ms
             FROM role_taxonomy ORDER BY sort_order ASC, updated_at_ms DESC",
        )?;
        let rows = stmt.query_map([], |r| {
            let fjson: String = r.get(4)?;
            let kjson: String = r.get(5)?;
            Ok(RoleTaxonomyItem {
                role_id: r.get(0)?,
                role_title: r.get(1)?,
                role_subtitle: r.get(2)?,
                plot_label: r.get(3)?,
                folder_keys: serde_json::from_str(&fjson).unwrap_or_default(),
                keywords: serde_json::from_str(&kjson).unwrap_or_default(),
                source: r.get(6)?,
                updated_at_ms: r.get(7)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn resolve_role_meta(&self, role_id: &str) -> (String, String, String) {
        if role_id.is_empty() || role_id == "all" {
            return (
                "全部职业角色".into(),
                "跨角色综合视图".into(),
                "全部田".into(),
            );
        }
        if let Ok((t, sub, plot)) = self.conn_ref().query_row(
            "SELECT role_title, role_subtitle, plot_label FROM role_taxonomy WHERE role_id = ?1",
            [role_id],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            },
        ) {
            return (t, sub, plot);
        }
        let (t, sub) = role_meta(role_id);
        (
            t.to_string(),
            sub.to_string(),
            default_plot_label(role_id, t),
        )
    }

    /// Resolve a session's effective `role_id` strictly within the active taxonomy.
    /// When a custom `role_taxonomy` exists, stale built-in default IDs (e.g. `ui-design`, `agent-workflow`)
    /// are dynamically mapped into the active taxonomy so old default roles never mix with user/AI roles.
    pub fn effective_role_id_for_session(s: &SessionRecord, tax: &[RoleTaxonomyItem]) -> String {
        let raw = s.cluster_id.as_deref().unwrap_or("general");
        if tax.is_empty() {
            return raw.to_string();
        }
        if raw != "general" && tax.iter().any(|r| r.role_id == raw) {
            return raw.to_string();
        }
        Self::classify_session_against_taxonomy(s, tax)
    }

    /// Match a session against the user's saved AI/user taxonomy:
    /// Tier 1: Strong folder/project inheritance (eliminates spilling "继续改一下" into general).
    /// Tier 2: Personalized keyword scoring across goal + directory + folder name.
    fn classify_session_against_taxonomy(s: &SessionRecord, tax: &[RoleTaxonomyItem]) -> String {
        let (task_id, task_name, _) = derive_task_folder(s);
        let task_name_lc = task_name.to_lowercase();
        let task_id_lc = task_id.to_lowercase();

        // Tier 1: Exact folder or task name ownership
        for role in tax {
            if role.role_id == "general" {
                continue;
            }
            for fk in &role.folder_keys {
                let fk_lc = fk.trim().to_lowercase();
                if fk_lc.is_empty() {
                    continue;
                }
                if fk_lc == task_id_lc
                    || fk_lc == task_name_lc
                    || (!task_name_lc.is_empty()
                        && task_name_lc.contains(&fk_lc)
                        && fk_lc.len() >= 4)
                    || (fk_lc.contains(&task_name_lc) && task_name_lc.len() >= 4)
                {
                    return role.role_id.clone();
                }
            }
        }

        // Tier 2: Personalized keyword scoring
        let mut bag = s.clean_goal.to_lowercase();
        bag.push(' ');
        bag.push_str(&task_name_lc);
        if let Some(d) = &s.directory {
            bag.push(' ');
            bag.push_str(&d.to_lowercase());
        }

        let mut best_id: Option<String> = None;
        let mut best_hits = 0usize;
        for role in tax {
            if role.role_id == "general" {
                continue;
            }
            let hits = role
                .keywords
                .iter()
                .filter(|kw| {
                    let k = kw.trim().to_lowercase();
                    !k.is_empty() && bag.contains(&k)
                })
                .count();
            if hits > best_hits {
                best_hits = hits;
                best_id = Some(role.role_id.clone());
            }
        }
        best_id.unwrap_or_else(|| "general".to_string())
    }

    /// Save AI-discovered (or user-edited) personal role taxonomy and reclassify all local sessions
    /// in a single fast SQLite transaction (<15ms for 2,000+ sessions).
    pub fn apply_role_taxonomy(
        &mut self,
        items: &[RoleTaxonomyItem],
    ) -> Result<TaxonomyApplyReport, StoreError> {
        let now = now_ms();
        let sessions = self.list_sessions(&crate::db::SessionFilter {
            include_subagents: false,
            limit: 5000,
            ..Default::default()
        })?;
        let sub_sessions: Vec<_> = sessions
            .iter()
            .filter(|s| s.triage_bucket != TriageBucket::Noise)
            .collect();
        let sub_total = sub_sessions.len().max(1) as f64;
        let general_before = sub_sessions
            .iter()
            .filter(|s| s.cluster_id.as_deref().unwrap_or("general") == "general")
            .count();

        let mut reassignments: Vec<(String, String)> = Vec::with_capacity(sessions.len());
        let mut general_after = 0usize;
        for s in &sessions {
            let new_cid = Self::classify_session_against_taxonomy(s, items);
            if s.triage_bucket != TriageBucket::Noise && new_cid == "general" {
                general_after += 1;
            }
            reassignments.push((s.session_id.clone(), new_cid));
        }

        let tx = self.conn_mut().transaction()?;
        tx.execute("DELETE FROM role_taxonomy", [])?;
        for (idx, item) in items.iter().enumerate() {
            let fjson = serde_json::to_string(&item.folder_keys)?;
            let kjson = serde_json::to_string(&item.keywords)?;
            let plot = if item.plot_label.trim().is_empty() {
                default_plot_label(&item.role_id, &item.role_title)
            } else {
                item.plot_label.trim().to_string()
            };
            tx.execute(
                "INSERT INTO role_taxonomy(role_id, role_title, role_subtitle, plot_label, folder_keys_json, keywords_json, sort_order, source, updated_at_ms)
                 VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    item.role_id,
                    item.role_title,
                    item.role_subtitle,
                    plot,
                    fjson,
                    kjson,
                    idx as i64,
                    item.source,
                    now
                ],
            )?;
        }
        {
            let mut upd =
                tx.prepare("UPDATE sessions SET cluster_id = ?2 WHERE session_id = ?1")?;
            for (sid, cid) in &reassignments {
                upd.execute(params![sid, cid])?;
            }
        }
        tx.execute("DELETE FROM role_coach_cache", [])?;
        tx.commit()?;

        Ok(TaxonomyApplyReport {
            roles_saved: items.len(),
            sessions_reclassified: reassignments.len(),
            general_before_pct: ((general_before as f64 / sub_total) * 1000.0).round() / 10.0,
            general_after_pct: ((general_after as f64 / sub_total) * 1000.0).round() / 10.0,
            roles: self.list_role_taxonomy()?,
        })
    }

    /// Re-apply saved personalized taxonomy to newly ingested sessions (<10ms).
    pub fn reclassify_with_saved_taxonomy(&mut self) -> Result<usize, StoreError> {
        let tax = self.list_role_taxonomy()?;
        if tax.is_empty() {
            return Ok(0);
        }
        let sessions = self.list_sessions(&crate::db::SessionFilter {
            include_subagents: false,
            limit: 5000,
            ..Default::default()
        })?;
        let mut updates = Vec::new();
        for s in &sessions {
            let next = Self::classify_session_against_taxonomy(s, &tax);
            if s.cluster_id.as_deref() != Some(next.as_str()) {
                updates.push((s.session_id.clone(), next));
            }
        }
        if updates.is_empty() {
            return Ok(0);
        }
        let tx = self.conn_mut().transaction()?;
        {
            let mut upd =
                tx.prepare("UPDATE sessions SET cluster_id = ?2 WHERE session_id = ?1")?;
            for (sid, cid) in &updates {
                upd.execute(params![sid, cid])?;
            }
        }
        tx.commit()?;
        Ok(updates.len())
    }

    /// Compute role-grouped summary cards and portable Wiki export metadata (`GET /api/home`).
    pub fn home_atlas(&self, wiki_dir: &Path) -> Result<HomeAtlas, StoreError> {
        let overview = self.overview_stats()?;
        let tax_rows = self.list_role_taxonomy()?;
        let taxonomy_source = tax_rows
            .first()
            .map(|r| r.source.clone())
            .unwrap_or_else(|| "default".into());
        let cutoff_30d = now_ms() - 30_i64 * 24 * 3600 * 1000;

        let all_substantive = self.list_all_sessions(None, false)?;
        let substantive: Vec<_> = all_substantive
            .into_iter()
            .filter(|s| s.triage_bucket != TriageBucket::Noise && s.turn_count > 0)
            .collect();

        let playbooks = self.list_playbooks(&["local".into()], None, 200)?;

        let mut by_role: HashMap<String, Vec<SessionRecord>> = HashMap::new();
        for s in substantive {
            let cid = Self::effective_role_id_for_session(&s, &tax_rows);
            by_role.entry(cid).or_default().push(s);
        }

        let mut pb_by_role: HashMap<String, Vec<PlaybookCard>> = HashMap::new();
        for card in &playbooks {
            let cid = card.workstream.clone().unwrap_or_else(|| "general".into());
            pb_by_role.entry(cid).or_default().push(card.clone());
        }

        let total_sub = (overview.high_value_sessions + overview.candidate_sessions).max(1) as f64;
        let mut roles = Vec::new();

        for (role_id, mut list) in by_role {
            list.sort_by(|a, b| {
                b.triage_score
                    .total_cmp(&a.triage_score)
                    .then_with(|| b.ended_at_ms.cmp(&a.ended_at_ms))
            });

            let session_count = list.len() as i64;
            let recent_30d_count =
                list.iter().filter(|s| s.ended_at_ms >= cutoff_30d).count() as i64;
            let high_value_count = list
                .iter()
                .filter(|s| s.triage_bucket == TriageBucket::HighValue)
                .count() as i64;
            let truly_smooth = list
                .iter()
                .filter(|s| {
                    matches!(s.outcome, SessionOutcome::Smooth)
                        && s.user_correction_count == 0
                        && s.error_count <= 1
                })
                .count() as f64;
            let smooth_rate_pct = ((truly_smooth / (session_count.max(1) as f64)) * 100.0).round();

            let error_count: i64 = list.iter().map(|s| s.error_count).sum();
            let correction_count: i64 = list.iter().map(|s| s.user_correction_count).sum();
            let friction_density = (correction_count as f64 * 2.0 + error_count as f64 * 0.4)
                / (session_count.max(1) as f64);
            let friction_level = if friction_density >= 3.5 || correction_count >= 15 {
                "high"
            } else if friction_density >= 1.4 || correction_count >= 4 {
                "medium"
            } else {
                "low"
            }
            .to_string();

            let mut main_threads = Vec::new();
            let mut seen_titles = HashSet::new();
            for s in &list {
                if main_threads.len() >= 3 {
                    break;
                }
                let cleaned = clean_thread_title(&s.clean_goal);
                if cleaned.chars().count() < 6 {
                    continue;
                }
                let key: String = cleaned.chars().take(16).collect();
                if !seen_titles.insert(key) {
                    continue;
                }
                main_threads.push(RoleThread {
                    session_id: s.session_id.clone(),
                    agent_id: s.agent_id.clone(),
                    title: cleaned,
                    outcome: s.outcome.as_str().to_string(),
                    ended_at_ms: s.ended_at_ms,
                    error_count: s.error_count,
                    correction_count: s.user_correction_count,
                });
            }

            let mut friction_signals = Vec::new();
            let mut seen_fric = HashSet::new();
            for s in &list {
                if friction_signals.len() >= 2 {
                    break;
                }
                if let Some(d) = &s.digest {
                    if !d.key_turning_point.is_empty() {
                        if let Some(clean) = clean_natural_quote(&d.key_turning_point, 46) {
                            let k: String = clean.chars().take(18).collect();
                            if clean.chars().count() >= 8 && seen_fric.insert(k) {
                                friction_signals.push(clean);
                            }
                        }
                    }
                }
            }
            if friction_signals.is_empty() && (correction_count > 0 || error_count > 0) {
                friction_signals.push(format!(
                    "累计出现 {} 次报错与 {} 次中途纠正，建议优先提炼该角色避坑卡",
                    error_count, correction_count
                ));
            }

            let mut agent_map: HashMap<String, i64> = HashMap::new();
            for s in &list {
                *agent_map.entry(s.agent_id.clone()).or_insert(0) += 1;
            }
            let mut agent_mix: Vec<(String, i64)> = agent_map.into_iter().collect();
            agent_mix.sort_by_key(|a| std::cmp::Reverse(a.1));
            agent_mix.truncate(3);

            let role_pbs = pb_by_role.get(&role_id).cloned().unwrap_or_default();
            let playbook_count = role_pbs.len() as i64;
            let confirmed_playbook_count = role_pbs
                .iter()
                .filter(|c| matches!(c.status, PlaybookStatus::Confirmed | PlaybookStatus::Proven))
                .count() as i64;
            let top_playbook_titles = role_pbs
                .iter()
                .take(2)
                .map(|c| c.body.title.clone())
                .collect();

            let (role_title, role_subtitle, plot_label) = self.resolve_role_meta(&role_id);
            let energy_share_pct = (((session_count as f64) / total_sub) * 1000.0).round() / 10.0;

            roles.push(RoleCard {
                role_id,
                role_title,
                role_subtitle,
                plot_label,
                energy_share_pct,
                session_count,
                recent_30d_count,
                high_value_count,
                smooth_rate_pct,
                error_count,
                correction_count,
                friction_level,
                main_threads,
                friction_signals,
                playbook_count,
                confirmed_playbook_count,
                top_playbook_titles,
                agent_mix,
            });
        }

        roles.sort_by(|a, b| {
            let a_gen = a.role_id == "general";
            let b_gen = b.role_id == "general";
            a_gen
                .cmp(&b_gen)
                .then_with(|| b.high_value_count.cmp(&a.high_value_count))
                .then_with(|| b.session_count.cmp(&a.session_count))
        });

        let concrete_roles: Vec<&RoleCard> =
            roles.iter().filter(|r| r.role_id != "general").collect();
        let headline_insight = if concrete_roles.len() >= 2 {
            format!(
                "你的高价值 AI 协作主要集中在「{}」（{} 条）和「{}」（{} 条）；系统已自动折叠 {:.0}% 单轮闲聊噪声。",
                concrete_roles[0].role_title,
                concrete_roles[0].session_count,
                concrete_roles[1].role_title,
                concrete_roles[1].session_count,
                (overview.noise_sessions as f64 / overview.total_sessions.max(1) as f64) * 100.0
            )
        } else if let Some(first) = roles.first() {
            format!(
                "当前主要投入在「{}」（{} 条重点会话），可点击下方角色卡向下钻取或提炼经验卡。",
                first.role_title, first.session_count
            )
        } else {
            "还没读到本机的对话记录，按 ⌘R 读一次，就能生成你的职业角色总览。".into()
        };

        let highest_friction = roles
            .iter()
            .filter(|r| r.role_id != "general")
            .max_by_key(|r| r.correction_count * 3 + r.error_count);
        let friction_callout = if let Some(hf) = highest_friction {
            format!(
                "当前最容易返工的角色是「{}」（累计中途纠偏 {} 次 / 报错 {} 次），最值得优先沉淀避坑经验卡。",
                hf.role_title, hf.correction_count, hf.error_count
            )
        } else {
            "目前未检测到明显高频返工点。".into()
        };

        let brief = HomeBrief {
            total_sessions: overview.total_sessions,
            substantive_sessions: overview.high_value_sessions + overview.candidate_sessions,
            noise_filtered_pct: ((overview.noise_sessions as f64
                / overview.total_sessions.max(1) as f64)
                * 1000.0)
                .round()
                / 10.0,
            recent_30d_sessions: overview.recent_30d_sessions,
            high_value_sessions: overview.high_value_sessions,
            total_playbooks: overview.total_playbooks,
            pending_review_playbooks: overview.pending_review_playbooks,
            confirmed_or_proven_playbooks: overview.confirmed_playbooks + overview.proven_playbooks,
            headline_insight,
            friction_callout,
            db_size_bytes: overview.db_size_bytes,
        };

        Ok(HomeAtlas {
            brief,
            roles,
            taxonomy_source,
            wiki_dir: wiki_dir.to_string_lossy().into_owned(),
        })
    }

    /// Portable Markdown Knowledge Wiki export (`POST /api/wiki/export`).
    pub fn export_markdown_wiki(&self, wiki_dir: &Path) -> Result<WikiExportReport, StoreError> {
        let atlas = self.home_atlas(wiki_dir)?;
        let roles_dir = wiki_dir.join("roles");
        let cards_dir = wiki_dir.join("playbooks");
        std::fs::create_dir_all(&roles_dir)?;
        std::fs::create_dir_all(&cards_dir)?;

        let mut files_written = 0usize;

        let mut index_md = format!(
            "# 个人 AI 工作总览（Trace Valley Wiki）\n\n> {}\n> {}\n\n## 按职业角色分布\n\n| 角色 | 重点会话 | 高价值 | 报错 / 纠偏 | 已沉淀经验卡 |\n| :--- | ---: | ---: | ---: | ---: |\n",
            atlas.brief.headline_insight, atlas.brief.friction_callout
        );
        for r in &atlas.roles {
            index_md.push_str(&format!(
                "| [{}](./roles/{}.md) | {} | {} | {} / {} | {} |\n",
                r.role_title,
                r.role_id,
                r.session_count,
                r.high_value_count,
                r.error_count,
                r.correction_count,
                r.playbook_count
            ));
        }
        std::fs::write(wiki_dir.join("INDEX.md"), index_md)?;
        files_written += 1;

        for r in &atlas.roles {
            let mut md = format!(
                "# {}\n\n{}\n\n- 重点会话：{}（近 30 天 {}，高价值 {}）\n- 报错 / 纠偏：{} / {}\n- 已沉淀经验卡：{}（已确认 {}）\n\n## 近期主线\n\n",
                r.role_title,
                r.role_subtitle,
                r.session_count,
                r.recent_30d_count,
                r.high_value_count,
                r.error_count,
                r.correction_count,
                r.playbook_count,
                r.confirmed_playbook_count
            );
            for t in &r.main_threads {
                md.push_str(&format!("- `[{}]` {}\n", t.agent_id, t.title));
            }
            if !r.friction_signals.is_empty() {
                md.push_str("\n## 高频坑位信号\n\n");
                for f in &r.friction_signals {
                    md.push_str(&format!("- {}\n", f));
                }
            }
            std::fs::write(roles_dir.join(format!("{}.md", r.role_id)), md)?;
            files_written += 1;
        }

        let cards = self.list_playbooks(&["local".into()], None, 200)?;
        for c in &cards {
            let safe_id = c.card_id.chars().take(12).collect::<String>();
            let path: PathBuf = cards_dir.join(format!("{}-{}.md", c.status.as_str(), safe_id));
            let md = format!(
                "---\ncard_id: {}\nversion: {}\nstatus: {}\ncollection_id: {}\norigin: {}\nvisibility: {}\nworkstream: {}\ncontent_hash: {}\n---\n\n# {}\n\n## 遇到什么情况\n{}\n\n## 正确怎么做\n{}\n\n## 千万别踩什么坑\n{}\n\n## 什么时候别乱用\n{}\n",
                c.card_id,
                c.version,
                c.status.as_str(),
                c.collection_id,
                c.origin.as_str(),
                c.visibility.as_str(),
                c.workstream.as_deref().unwrap_or("general"),
                c.content_hash,
                c.body.title,
                c.body.when_to_use,
                c.body.do_this,
                c.body.avoid,
                c.body.dont_use_when,
            );
            std::fs::write(path, md)?;
            files_written += 1;
        }

        Ok(WikiExportReport {
            wiki_dir: wiki_dir.to_string_lossy().into_owned(),
            files_written,
            roles_written: atlas.roles.len(),
            playbooks_written: cards.len(),
        })
    }
}
