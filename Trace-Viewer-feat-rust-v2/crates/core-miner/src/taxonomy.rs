use std::collections::{HashMap, HashSet};
use std::path::Path;

use core_model::{now_ms, redact_text, TriageBucket};
use core_store::{derive_task_folder, RoleTaxonomyItem, SessionFilter, Store, TaxonomyApplyReport};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::miner::MineError;
use crate::provider::{extract_json_object, invoke_text_model_with_schema, ProviderKind};

#[derive(Debug, Clone, Serialize)]
pub struct FolderEvidence {
    pub folder_name: String,
    pub task_id: String,
    pub session_count: usize,
    pub high_value_count: usize,
    pub sample_goals: Vec<String>,
    pub artifacts: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TaxonomyPortfolio {
    pub total_substantive: usize,
    pub folder_groups: Vec<FolderEvidence>,
    pub folderless_goals: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct LlmTaxonomyOutput {
    roles: Vec<LlmRoleEntry>,
}

#[derive(Debug, Deserialize)]
struct LlmRoleEntry {
    role_id: String,
    role_title: String,
    role_subtitle: String,
    plot_label: String,
    folder_names: Vec<String>,
    keywords: Vec<String>,
}

fn taxonomy_output_schema() -> serde_json::Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["roles"],
        "properties": {
            "roles": {
                "type": "array",
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["role_id", "role_title", "role_subtitle", "plot_label", "folder_names", "keywords"],
                    "properties": {
                        "role_id": { "type": "string" },
                        "role_title": { "type": "string" },
                        "role_subtitle": { "type": "string" },
                        "plot_label": { "type": "string" },
                        "folder_names": { "type": "array", "items": { "type": "string" } },
                        "keywords": { "type": "array", "items": { "type": "string" } }
                    }
                }
            }
        }
    })
}

fn sanitize_role_id(raw: &str, idx: usize) -> String {
    let slug: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = slug.trim_matches('-').to_string();
    let collapsed = trimmed
        .split('-')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    if collapsed.len() >= 2 && collapsed != "general" && collapsed != "all" {
        collapsed.chars().take(28).collect()
    } else {
        format!("role-{}", idx + 1)
    }
}

fn compact_goal(raw: &str, max_chars: usize) -> String {
    let red = redact_text(raw).redacted;
    let one_line: String = red.split_whitespace().collect::<Vec<_>>().join(" ");
    if one_line.chars().count() <= max_chars {
        one_line
    } else {
        let mut s: String = one_line.chars().take(max_chars).collect();
        s.push('…');
        s
    }
}

/// Collect a compact, privacy-redacted behavioral portfolio from the user's real local DB.
/// Works identically for developers (workspace folders) and non-developers (folderless chats).
pub fn collect_taxonomy_portfolio(db_path: &Path) -> Result<TaxonomyPortfolio, MineError> {
    let store = Store::open(db_path)?;
    let sessions = store.list_sessions(&SessionFilter {
        include_subagents: false,
        limit: 2000,
        ..Default::default()
    })?;

    let substantive: Vec<_> = sessions
        .into_iter()
        .filter(|s| s.triage_bucket != TriageBucket::Noise)
        .collect();
    let total_substantive = substantive.len();

    let mut folder_map: HashMap<String, (String, Vec<core_model::SessionRecord>)> = HashMap::new();
    let mut folderless: Vec<core_model::SessionRecord> = Vec::new();

    for s in substantive {
        let (tid, tname, fpath) = derive_task_folder(&s);
        if fpath.is_some() {
            folder_map
                .entry(tid)
                .or_insert_with(|| (tname, Vec::new()))
                .1
                .push(s);
        } else {
            folderless.push(s);
        }
    }

    let mut folder_groups = Vec::new();
    for (tid, (tname, mut subs)) in folder_map {
        subs.sort_by(|a, b| {
            b.triage_score
                .total_cmp(&a.triage_score)
                .then_with(|| b.ended_at_ms.cmp(&a.ended_at_ms))
        });
        let hv = subs
            .iter()
            .filter(|s| s.triage_bucket == TriageBucket::HighValue)
            .count();
        let mut sample_goals = Vec::new();
        let mut seen_g = HashSet::new();
        for s in &subs {
            let g = compact_goal(&s.clean_goal, 64);
            if g.chars().count() >= 6 && seen_g.insert(g.chars().take(16).collect::<String>()) {
                sample_goals.push(g);
                if sample_goals.len() >= 2 {
                    break;
                }
            }
        }
        let mut artifacts = Vec::new();
        let mut seen_a = HashSet::new();
        for s in subs.iter().take(3) {
            if let Ok((_, arts)) = store.session_deliverable_and_artifacts(&s.session_id) {
                for a in arts {
                    if seen_a.insert(a.clone()) && artifacts.len() < 4 {
                        artifacts.push(a);
                    }
                }
            }
        }
        folder_groups.push(FolderEvidence {
            folder_name: tname,
            task_id: tid,
            session_count: subs.len(),
            high_value_count: hv,
            sample_goals,
            artifacts,
        });
    }
    folder_groups.sort_by(|a, b| {
        b.high_value_count
            .cmp(&a.high_value_count)
            .then_with(|| b.session_count.cmp(&a.session_count))
    });
    folder_groups.truncate(22);

    folderless.sort_by(|a, b| {
        b.triage_score
            .total_cmp(&a.triage_score)
            .then_with(|| b.ended_at_ms.cmp(&a.ended_at_ms))
    });
    let mut folderless_goals = Vec::new();
    let mut seen_fl = HashSet::new();
    for s in folderless {
        let g = compact_goal(&s.clean_goal, 72);
        if g.chars().count() >= 8 && seen_fl.insert(g.chars().take(18).collect::<String>()) {
            folderless_goals.push(g);
            if folderless_goals.len() >= 18 {
                break;
            }
        }
    }

    Ok(TaxonomyPortfolio {
        total_substantive,
        folder_groups,
        folderless_goals,
    })
}

/// Offline zero-cost fallback: builds personalized roles directly from the user's top real folders
/// instead of assuming fixed engineering/finance job titles.
fn build_offline_folder_taxonomy(portfolio: &TaxonomyPortfolio) -> Vec<RoleTaxonomyItem> {
    let now = now_ms();
    let mut roles = Vec::new();
    for (idx, fg) in portfolio.folder_groups.iter().take(5).enumerate() {
        let rid = sanitize_role_id(&fg.folder_name, idx);
        let short_plot: String = fg.folder_name.chars().take(4).collect();
        let subtitle = fg
            .sample_goals
            .first()
            .cloned()
            .unwrap_or_else(|| format!("围绕「{}」开展的专项工作", fg.folder_name));
        let mut keywords = vec![fg.folder_name.clone()];
        for a in &fg.artifacts {
            keywords.push(a.clone());
        }
        roles.push(RoleTaxonomyItem {
            role_id: rid,
            role_title: format!(
                "{} 专项",
                fg.folder_name.chars().take(12).collect::<String>()
            ),
            role_subtitle: compact_goal(&subtitle, 36),
            plot_label: format!("{}田", short_plot),
            folder_keys: vec![fg.task_id.clone(), fg.folder_name.clone()],
            keywords,
            source: "ai".into(),
            updated_at_ms: now,
        });
    }
    roles
}

/// Discover THIS specific user's real occupational roles using AI (Codex CLI / Gemini CLI / API)
/// with ZERO hardcoded persona bias, then persist to SQLite `role_taxonomy` and re-classify all traces.
pub async fn discover_personal_role_taxonomy(
    db_path: &Path,
    preferred: Option<ProviderKind>,
) -> Result<(TaxonomyApplyReport, String), MineError> {
    let portfolio = collect_taxonomy_portfolio(db_path)?;
    if portfolio.folder_groups.is_empty() && portfolio.folderless_goals.is_empty() {
        return Err(MineError::Store(core_store::StoreError::NotFound(
            "本地暂无足够的有效轨迹，请先执行一次增量扫描。".into(),
        )));
    }

    if matches!(preferred, Some(ProviderKind::OfflineHeuristic)) {
        let items = build_offline_folder_taxonomy(&portfolio);
        let mut store = Store::open(db_path)?;
        let report = store.apply_role_taxonomy(&items)?;
        return Ok((report, "offline_heuristic".into()));
    }

    let folder_lines: Vec<String> = portfolio
        .folder_groups
        .iter()
        .map(|fg| {
            format!(
                "- 目录「{}」(重点 {} 条 / 高价值 {} 条 | 常见文件: {})\n  代表任务: {}",
                fg.folder_name,
                fg.session_count,
                fg.high_value_count,
                if fg.artifacts.is_empty() {
                    "无".into()
                } else {
                    fg.artifacts.join(", ")
                },
                if fg.sample_goals.is_empty() {
                    "（口语短指令）".into()
                } else {
                    fg.sample_goals.join(" ; ")
                }
            )
        })
        .collect();

    let fl_lines: Vec<String> = portfolio
        .folderless_goals
        .iter()
        .map(|g| format!("- {}", g))
        .collect();

    let prompt = format!(
        r#"你是用户的个人工作图谱归纳师。你绝对不要预设用户的职业身份（他可能是工程师、设计师、投资人、市场运营、学生、律师、创业者或任何跨界角色）。

请严格根据下面这份从他本机真实 AI 轨迹里提取出的脱敏工作清单（共 {} 条有效协作），反向归纳出**这个人当前真正在扮演的 4 到 6 个核心工作角色 / 职业帽子**：

【按工作目录聚合的主要项目（共 {} 个）】
{}

【无目录的跨场景代表对话（共 {} 条）】
{}

要求（全部使用自然大白话，严禁学术黑话）：
1. 归纳出 4 到 6 个彼此尽量不重叠的角色（`roles` 数组）：
   - `role_id`：简洁英文短横线 slug（如 `ai-product-design`、`equity-research`、`content-growth`，不可用 `general`）。
   - `role_title`：精准好懂的中文角色名（4~10字，直接反映他实际在干的活，不要套用假大空头衔）。
   - `role_subtitle`：一句话说清他在这个角色里主要负责什么产出（<=32字）。
   - `plot_label`：3~5字的牧场地块短名（如 `投研田`、`官网田`、`工具田`）。
   - `folder_names`：把上面【按工作目录聚合的主要项目】里属于该角色的目录名原样填入（尽量覆盖绝大多数目录，确保同目录任务不会掉进杂项）。
   - `keywords`：8~15 个中英文高频触发词（用来给未来没有目录的新对话做 0ms 自动归类，覆盖他真实用到的产品名、工具名、主题词）。

只返回严格 JSON。"#,
        portfolio.total_substantive,
        folder_lines.len(),
        if folder_lines.is_empty() {
            "（无目录型项目）".into()
        } else {
            folder_lines.join("\n")
        },
        fl_lines.len(),
        if fl_lines.is_empty() {
            "（无）".into()
        } else {
            fl_lines.join("\n")
        },
    );

    let (raw, used) =
        invoke_text_model_with_schema(preferred, &prompt, Some(taxonomy_output_schema())).await?;
    let parsed: LlmTaxonomyOutput = serde_json::from_str(extract_json_object(&raw))?;

    // Map exact folder names back to both `task_id` and `folder_name` for bulletproof matching
    let name_to_tid: HashMap<String, String> = portfolio
        .folder_groups
        .iter()
        .map(|fg| (fg.folder_name.to_lowercase(), fg.task_id.clone()))
        .collect();

    let now = now_ms();
    let mut seen_ids = HashSet::new();
    let mut items = Vec::new();
    for (idx, r) in parsed.roles.into_iter().take(7).enumerate() {
        let mut rid = sanitize_role_id(&r.role_id, idx);
        while !seen_ids.insert(rid.clone()) {
            rid = format!("{}-{}", rid, idx + 1);
        }
        let mut fkeys = Vec::new();
        for fname in r.folder_names {
            let trimmed = fname.trim().to_string();
            if trimmed.is_empty() {
                continue;
            }
            if let Some(tid) = name_to_tid.get(&trimmed.to_lowercase()) {
                fkeys.push(tid.clone());
            }
            fkeys.push(trimmed);
        }
        let keywords: Vec<String> = r
            .keywords
            .into_iter()
            .map(|k| k.trim().to_string())
            .filter(|k| !k.is_empty())
            .take(18)
            .collect();
        let plot_raw = r.plot_label.trim();
        let plot_label = if plot_raw.is_empty() {
            format!("{}田", r.role_title.chars().take(4).collect::<String>())
        } else {
            plot_raw.to_string()
        };
        items.push(RoleTaxonomyItem {
            role_id: rid,
            role_title: redact_text(&r.role_title).redacted,
            role_subtitle: redact_text(&r.role_subtitle).redacted,
            plot_label: redact_text(&plot_label).redacted,
            folder_keys: fkeys,
            keywords,
            source: "ai".into(),
            updated_at_ms: now,
        });
    }

    if items.is_empty() {
        return Err(MineError::Provider(
            crate::provider::ProviderError::BadOutput("AI 未返回有效的职业角色列表".into()),
        ));
    }

    let mut store = Store::open(db_path)?;
    let report = store.apply_role_taxonomy(&items)?;
    Ok((report, format!("{:?}", used)))
}
