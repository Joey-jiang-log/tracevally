//! Return-to-work catch-up brief (`回来接着干`): when you step away from your Mac for ~10 minutes
//! (or open the Home Stage), a fast model reads your hottest live/recent sessions, exact breakpoints,
//! edited files, and saved playbooks, then produces concise, grounded next moves you can trigger in one click.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use core_model::{now_ms, redact_text, PlaybookStatus};
use core_store::tasks::{clamp_chars, FarmSession, FarmTask, JudgeDigest};
use core_store::Store;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::miner::MineError;
use crate::provider::{
    detect_providers, extract_json_object, fast_model_label, invoke_fast_json, ProviderKind,
};

const MAX_THREADS: usize = 4;
const RECENT_LOOKBACK_MS: i64 = 48 * 3600 * 1000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CatchupCandidate {
    pub session_id: String,
    pub agent_id: String,
    pub agent_label: String,
    pub project_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub directory: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live_status: Option<String>, // "needs_input" | "working" | "done" | "idle"
    #[serde(default)]
    pub live_summary: String,
    #[serde(default)]
    pub live_detail: Option<String>,
    #[serde(default)]
    pub recent_actions: Vec<String>,
    #[serde(default)]
    pub edited_files: Vec<String>,
    #[serde(default)]
    pub todo_done: Option<u32>,
    #[serde(default)]
    pub todo_total: Option<u32>,
    #[serde(default)]
    pub todo_step: Option<String>,
    pub updated_at_ms: i64,
    #[serde(default)]
    pub unread: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CatchupAction {
    pub label: String,
    pub why: String,
    pub prompt: String,
    /// `"resume"` | `"verify"` | `"followup"` | `"decide"`
    pub kind: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CatchupItem {
    pub session_id: String,
    pub agent_id: String,
    pub agent_label: String,
    pub project_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub directory: Option<String>,
    pub title: String,
    /// `"waiting"` | `"dropped"` | `"ongoing"` | `"finished"`
    pub state: String,
    pub state_label: String,
    pub minutes_ago: u32,
    pub where_you_left_off: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_hint: Option<String>,
    #[serde(default)]
    pub edited_files: Vec<String>,
    pub suggestions: Vec<CatchupAction>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CatchupBrief {
    pub generated_at_ms: i64,
    pub away_minutes: u32,
    pub provider: String,
    pub model: String,
    pub ai_powered: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback_reason: Option<String>,
    pub headline: String,
    pub items: Vec<CatchupItem>,
}

#[derive(Debug, Clone)]
struct ThreadPacket {
    key: String,
    session_id: String,
    agent_id: String,
    agent_label: String,
    project_name: String,
    directory: Option<String>,
    task_title: Option<String>,
    task_summary: Option<String>,
    live_status: Option<String>,
    live_summary: String,
    live_detail: Option<String>,
    recent_actions: Vec<String>,
    edited_files: Vec<String>,
    todo_done: Option<u32>,
    todo_total: Option<u32>,
    todo_step: Option<String>,
    minutes_ago: u32,
    verdict: Option<String>,
    interrupts: i64,
    corrections: i64,
    goal: String,
    deliverable: String,
    digest: Option<JudgeDigest>,
}

#[derive(Debug, Clone, Serialize)]
struct PromptThread {
    s: String,
    agent: String,
    project: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    task: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    task_summary: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    live_status: Option<String>,
    minutes_ago: u32,
    #[serde(skip_serializing_if = "String::is_empty")]
    goal: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    live_summary: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    recent_actions: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    edited_files: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    plan: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    user_lines: Vec<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    agent_last: String,
    interrupts: i64,
    corrections: i64,
}

#[derive(Debug, Clone, Serialize)]
struct PromptMemoryHint {
    title: String,
    when: String,
    do_this: String,
    avoid: String,
}

#[derive(Debug, Deserialize)]
struct RawCatchupOutput {
    #[serde(default)]
    headline: String,
    #[serde(default)]
    items: Vec<RawCatchupItem>,
}

#[derive(Debug, Deserialize)]
struct RawCatchupItem {
    s: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    state: String,
    #[serde(default)]
    where_you_left_off: String,
    #[serde(default)]
    memory_hint: String,
    #[serde(default)]
    suggestions: Vec<RawCatchupAction>,
}

#[derive(Debug, Deserialize)]
struct RawCatchupAction {
    #[serde(default)]
    label: String,
    #[serde(default)]
    why: String,
    #[serde(default)]
    prompt: String,
    #[serde(default)]
    kind: String,
}

fn agent_display_name(agent_id: &str) -> String {
    match agent_id {
        "claude_code" | "claude-code" => "Claude Code".into(),
        "codex" => "Codex".into(),
        "antigravity" => "Antigravity".into(),
        "cursor" => "Cursor".into(),
        "grok" => "Grok".into(),
        "opencode" => "OpenCode".into(),
        other if !other.is_empty() => other.to_string(),
        _ => "Agent".into(),
    }
}

fn sanitize_title(
    raw: &str,
    fallback_project: &str,
    edited_files: &[String],
    agent: &str,
) -> String {
    let cleaned = clean_human_prose(raw);
    let trimmed = cleaned.trim();
    if !trimmed.is_empty() && trimmed.chars().count() >= 2 {
        return clamp_chars(trimmed, 42);
    }
    let proj = fallback_project.trim();
    if !proj.is_empty() && proj != "<LOCAL_PATH>" {
        return clamp_chars(proj, 42);
    }
    if let Some(file) = edited_files.first() {
        return clamp_chars(file, 42);
    }
    format!("{} 会话", agent)
}

/// Strips `<LOCAL_PATH>`, heredocs, raw shell chains, and markdown bullet dumps so UI prose reads like human notes.
fn clean_human_prose(raw: &str) -> String {
    let mut s = redact_text(raw).redacted;
    s = s.replace("<LOCAL_PATH>", "");
    let mut out_tokens: Vec<String> = Vec::new();
    for tok in s.split_whitespace() {
        let t = tok.trim_matches(|c: char| matches!(c, '"' | '\'' | '`'));
        if t.is_empty()
            || t == "-"
            || t == "*"
            || t == "&&"
            || t == "||"
            || t.starts_with("<<")
            || t == "cd"
        {
            continue;
        }
        if (t.starts_with("~/") || t.starts_with('/')) && t.len() > 2 {
            if let Some(base) = t.rsplit('/').find(|seg| !seg.is_empty()) {
                out_tokens.push(base.to_string());
                continue;
            }
        }
        out_tokens.push(t.to_string());
    }
    out_tokens.join(" ")
}

fn clean_action_step(act: &str) -> Option<String> {
    let trimmed = act.trim();
    if trimmed.is_empty() {
        return None;
    }
    if matches!(
        trimmed,
        "已给出答复" | "已结束" | "继续处理" | "正在处理工具结果" | "正在使用工具" | "等待新任务"
    ) {
        return None;
    }
    if trimmed.starts_with("跑 ") {
        let cmd = trimmed.trim_start_matches("跑 ").trim();
        let mut iter = cmd.split_whitespace().peekable();
        let mut chosen_bin: Option<&str> = None;
        while let Some(w) = iter.next() {
            if w == "cd" {
                let _ = iter.next();
                continue;
            }
            if matches!(w, "&&" | "||" | ";")
                || w.contains('=')
                || w.starts_with('<')
                || w.starts_with('-')
            {
                continue;
            }
            chosen_bin = Some(w);
            break;
        }
        let first_bin = chosen_bin.unwrap_or("命令");
        let bin_name = first_bin
            .trim_matches(|c: char| matches!(c, '"' | '\'' | '`'))
            .rsplit('/')
            .next()
            .unwrap_or(first_bin);
        return Some(match bin_name {
            "cargo" => "运行 Rust 构建与测试".into(),
            "npm" | "pnpm" | "yarn" | "bun" => "运行前端命令".into(),
            "node" => "运行 Node 校验".into(),
            "pytest" | "python" | "python3" => "运行 Python 验证脚本".into(),
            "swift" | "swiftc" => "编译验证 Swift 模块".into(),
            "bash" | "sh" | "zsh" => "执行打包构建脚本".into(),
            "codesign" => "校验应用签名".into(),
            "open" | "osascript" => "启动并验证桌面应用".into(),
            "git" | "rg" => "检查工作区代码改动".into(),
            other => format!("执行 {other}"),
        });
    }
    let cleaned = clean_human_prose(trimmed);
    if cleaned.is_empty() {
        None
    } else {
        Some(clamp_chars(&cleaned, 32))
    }
}

fn state_meta(raw: &str) -> (&'static str, &'static str) {
    match raw.trim().to_ascii_lowercase().as_str() {
        "waiting" | "needs_input" => ("waiting", "等你拍板"),
        "dropped" | "paused" | "interrupted" => ("dropped", "停在半路"),
        "ongoing" | "working" => ("ongoing", "还在推进"),
        "finished" | "done" => ("finished", "刚才做完"),
        _ => ("dropped", "停在半路"),
    }
}

fn infer_state(t: &ThreadPacket) -> (&'static str, &'static str) {
    match t.live_status.as_deref() {
        Some("needs_input") => return ("waiting", "等你拍板"),
        Some("working") => return ("ongoing", "还在推进"),
        Some("done") => return ("finished", "刚才做完"),
        _ => {}
    }
    if let (Some(done), Some(total)) = (t.todo_done, t.todo_total) {
        if total > 0 && done < total {
            return ("dropped", "停在半路");
        }
    }
    match t.verdict.as_deref() {
        Some("smooth") | Some("recovered") => ("finished", "刚才做完"),
        Some("failed") | Some("ongoing") => ("dropped", "停在半路"),
        _ => {
            if t.interrupts > 0 {
                ("dropped", "停在半路")
            } else if !t.deliverable.trim().is_empty() {
                ("finished", "刚才做完")
            } else {
                ("dropped", "停在半路")
            }
        }
    }
}

fn normalize_kind(raw: &str, state: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "decide" => "decide",
        "verify" => "verify",
        "followup" => "followup",
        "resume" => "resume",
        _ => match state {
            "waiting" => "decide",
            "finished" => "verify",
            _ => "resume",
        },
    }
}

fn catchup_schema() -> serde_json::Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["headline", "items"],
        "properties": {
            "headline": { "type": "string" },
            "items": {
                "type": "array",
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["s", "title", "state", "where_you_left_off", "memory_hint", "suggestions"],
                    "properties": {
                        "s": { "type": "string" },
                        "title": { "type": "string" },
                        "state": { "type": "string", "enum": ["waiting", "dropped", "ongoing", "finished"] },
                        "where_you_left_off": { "type": "string" },
                        "memory_hint": { "type": "string" },
                        "suggestions": {
                            "type": "array",
                            "items": {
                                "type": "object",
                                "additionalProperties": false,
                                "required": ["label", "why", "prompt", "kind"],
                                "properties": {
                                    "label": { "type": "string" },
                                    "why": { "type": "string" },
                                    "prompt": { "type": "string" },
                                    "kind": { "type": "string", "enum": ["resume", "verify", "followup", "decide"] }
                                }
                            }
                        }
                    }
                }
            }
        }
    })
}

fn catchup_prompt(
    threads: &[ThreadPacket],
    memories: &[PromptMemoryHint],
    away_minutes: u32,
) -> String {
    let prompt_threads: Vec<PromptThread> = threads
        .iter()
        .map(|t| {
            let user_lines = t
                .digest
                .as_ref()
                .map(|d| {
                    d.lines
                        .iter()
                        .take(5)
                        .map(|l| format!("[{}] {}", l.kind, clamp_chars(&l.text, 140)))
                        .collect()
                })
                .unwrap_or_default();
            let agent_last = t
                .digest
                .as_ref()
                .map(|d| clamp_chars(&d.agent_last, 220))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| clamp_chars(&redact_text(&t.deliverable).redacted, 220));
            let plan = match (t.todo_done, t.todo_total) {
                (Some(done), Some(total)) if total > 0 => Some(match &t.todo_step {
                    Some(step) if !step.is_empty() => format!("{done}/{total} · {step}"),
                    _ => format!("{done}/{total}"),
                }),
                _ => None,
            };
            let goal_src = if !t.goal.trim().is_empty() {
                t.goal.as_str()
            } else {
                t.live_detail.as_deref().unwrap_or("")
            };
            PromptThread {
                s: t.key.clone(),
                agent: t.agent_label.clone(),
                project: t.project_name.clone(),
                task: t.task_title.clone(),
                task_summary: t
                    .task_summary
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                    .map(|s| clamp_chars(&redact_text(s).redacted, 120)),
                live_status: t.live_status.clone(),
                minutes_ago: t.minutes_ago,
                goal: clamp_chars(&redact_text(goal_src).redacted, 140),
                live_summary: clamp_chars(&redact_text(&t.live_summary).redacted, 140),
                recent_actions: t
                    .recent_actions
                    .iter()
                    .take(3)
                    .map(|a| clamp_chars(&redact_text(a).redacted, 80))
                    .collect(),
                edited_files: t.edited_files.iter().take(5).cloned().collect(),
                plan,
                user_lines,
                agent_last,
                interrupts: t.interrupts,
                corrections: t.corrections,
            }
        })
        .collect();

    let payload = json!({
        "away_minutes": away_minutes,
        "threads": prompt_threads,
        "saved_memory_hints": memories,
    });
    let data = serde_json::to_string(&payload).unwrap_or_else(|_| "{}".into());

    format!(
        r#"重要执行约束：这是一次纯文本 JSON 摘要任务。严禁调用任何工具、严禁执行任何 shell/终端命令、严禁读取或搜索任何本地文件！只能根据下方输入 JSON 直接一次性返回结果。

你是用户的本地工作接续助手。用户刚刚离开电脑 {away_minutes} 分钟回到桌前，想用 3 秒钟看清刚才每个 Coding Agent 做到哪一步、接下来顺手该干嘛。

硬性要求：
1. 称呼用户用「你」，语言干净、自然、克制，像一位靠谱搭档留的便签。禁止输出“优化代码”“补充文档”“检查逻辑”这种空洞套话，禁止出现 `<LOCAL_PATH>` 或原始终端命令串，也不要使用「轮」「场」「追问」「消息」「返工」这些词。
2. `headline`：一句话点明当前最值得先看的一两件事（26 字以内，不要重复写“离开 N 分钟”）。
3. 对每个会话（`s` 必须原样填输入里的 `S1`/`S2`…）：
   - `title`：干净好读的短标题（20 字以内，概括这件事本身，不要贴长句原话，绝不含 `<LOCAL_PATH>`）。
   - `state`：`waiting`（等用户拍板）| `dropped`（停在半路/未验完）| `ongoing`（正在后台推进）| `finished`（本次已交付）。
   - `where_you_left_off`：用一两句舒服好读的人话说清“刚才推进到了哪一步 / 交付了什么”（55 字以内，只提关键文件名或结论，不要粘命令行代码）。
   - `memory_hint`：只有当 `saved_memory_hints` 里确实有高度匹配的一条经验时，才写一句简短提醒（36 字以内）；否则必须填空字符串 `""`。
   - `suggestions`：给 2 个最值得顺手做的具体动作：
     - `label`：干净的动宾短语（14 字以内）；
     - `why`：半句话点明价值（22 字以内）；
     - `prompt`：用户复制粘贴给该 Agent 就能直接开跑的一句话指令（具体自然，25–80 字）；
     - `kind`：`decide` | `resume` | `verify` | `followup`。

只返回合法 JSON，不要附带任何解释。

输入数据：
{data}"#
    )
}

fn fallback_actions(t: &ThreadPacket, state: &str) -> Vec<CatchupAction> {
    let files_hint = if t.edited_files.is_empty() {
        t.project_name.clone()
    } else {
        t.edited_files
            .iter()
            .take(2)
            .cloned()
            .collect::<Vec<_>>()
            .join("、")
    };
    match state {
        "waiting" => vec![
            CatchupAction {
                label: "先看它的确认点并拍板".into(),
                why: "Agent 停在这里等你回复，拍板后就能继续跑".into(),
                prompt: format!(
                    "先用 3 句话总结当前在 {} 卡住的选项和你的推荐方案，确认后直接继续推进。",
                    files_hint
                ),
                kind: "decide".into(),
            },
            CatchupAction {
                label: "先让它给出影响面再决定".into(),
                why: "避免盲目放行导致改动面失控".into(),
                prompt: format!(
                    "在继续改动 {} 之前，先列出你会动的文件和可能影响到的地方，我确认后再改。",
                    files_hint
                ),
                kind: "verify".into(),
            },
        ],
        "ongoing" => vec![
            CatchupAction {
                label: "让它汇报当前进展和剩余步数".into(),
                why: "快速对齐它刚才在后台做了什么".into(),
                prompt: format!(
                    "简要同步一下 {} 刚才完成了哪几步、当前卡在哪里，以及还剩哪几项验证。",
                    files_hint
                ),
                kind: "resume".into(),
            },
            CatchupAction {
                label: "做完后自动跑一遍验收".into(),
                why: "确保这轮改动真跑通而不是只改完代码".into(),
                prompt: format!(
                    "完成当前步骤后，请针对 {} 跑一次完整验证并把真实结果和遗留风险发给我。",
                    files_hint
                ),
                kind: "verify".into(),
            },
        ],
        "finished" => vec![
            CatchupAction {
                label: "核对改动并跑边界验收".into(),
                why: "刚才交付完毕，趁上下文还在把边界和回归验完".into(),
                prompt: format!(
                    "请对照刚才对 {} 的改动，列出最容易漏掉的 2 个边界场景并帮我补跑验证。",
                    files_hint
                ),
                kind: "verify".into(),
            },
            CatchupAction {
                label: "基于这次结果推进下一环".into(),
                why: "顺手把后续待办接上，不让任务断档".into(),
                prompt: format!(
                    "刚才 {} 这一步已经完成，基于当前代码状态，你建议紧接着优先做哪 2 件最有价值的下一步？",
                    files_hint
                ),
                kind: "followup".into(),
            },
        ],
        _ => vec![
            CatchupAction {
                label: "从断点继续收尾".into(),
                why: "把上次停在半路的上下文接回来直接推进".into(),
                prompt: format!(
                    "我们从刚才 {} 的断点接着做：先用 2 句话确认当前进度和未完成项，然后直接继续完成并验证。",
                    files_hint
                ),
                kind: "resume".into(),
            },
            CatchupAction {
                label: "先做一次现状体检再动".into(),
                why: "离开了一会儿，先确认工作区改动和报错状态".into(),
                prompt: format!(
                    "帮我检查一下 {} 当前未提交的改动和最近的测试/构建状态，告诉我下一步最该先修什么。",
                    files_hint
                ),
                kind: "verify".into(),
            },
        ],
    }
}

fn build_offline_brief(
    threads: &[ThreadPacket],
    away_minutes: u32,
    fallback_reason: Option<String>,
) -> CatchupBrief {
    let mut items = Vec::with_capacity(threads.len());
    for t in threads {
        let (st, st_label) = infer_state(t);
        let raw_title = t
            .task_title
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| (!t.goal.trim().is_empty()).then_some(t.goal.as_str()))
            .or(t.live_detail.as_deref())
            .unwrap_or(&t.project_name);
        let title = sanitize_title(raw_title, &t.project_name, &t.edited_files, &t.agent_label);

        let clean_steps: Vec<String> = t
            .recent_actions
            .iter()
            .filter_map(|a| clean_action_step(a))
            .fold(Vec::new(), |mut acc, item| {
                if acc.last() != Some(&item) {
                    acc.push(item);
                }
                acc
            });

        let plan_summary = match (t.todo_done, t.todo_total) {
            (Some(done), Some(total)) if total > 0 => {
                let step_txt = t
                    .todo_step
                    .as_deref()
                    .map(clean_human_prose)
                    .filter(|s| !s.is_empty())
                    .map(|s| format!("，当前在「{}」", clamp_chars(&s, 28)))
                    .unwrap_or_default();
                format!("任务清单已推进到 {done}/{total}{step_txt}。")
            }
            _ => String::new(),
        };

        let where_left = if !plan_summary.is_empty() {
            plan_summary
        } else if !t.deliverable.trim().is_empty() && st == "finished" {
            clamp_chars(&clean_human_prose(t.deliverable.trim()), 84)
        } else if !clean_steps.is_empty() {
            let files_part = if !t.edited_files.is_empty() {
                let names = t
                    .edited_files
                    .iter()
                    .take(2)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join("、");
                let extra = if t.edited_files.len() > 2 {
                    format!(" 等 {} 个文件", t.edited_files.len())
                } else {
                    String::new()
                };
                format!("已更新 {names}{extra}，")
            } else {
                String::new()
            };
            let steps_joined = clean_steps
                .into_iter()
                .take(2)
                .collect::<Vec<_>>()
                .join("，随后");
            clamp_chars(&format!("{files_part}最近一步在{steps_joined}。"), 84)
        } else if !t.deliverable.trim().is_empty() {
            clamp_chars(&clean_human_prose(t.deliverable.trim()), 84)
        } else if !t.goal.trim().is_empty() {
            clamp_chars(
                &format!("围绕「{}」推进中。", clean_human_prose(t.goal.trim())),
                84,
            )
        } else {
            format!(
                "{} 在 {} 的最近一次工作会话。",
                t.agent_label, t.project_name
            )
        };

        items.push(CatchupItem {
            session_id: t.session_id.clone(),
            agent_id: t.agent_id.clone(),
            agent_label: t.agent_label.clone(),
            project_name: t.project_name.clone(),
            directory: t.directory.clone(),
            title,
            state: st.into(),
            state_label: st_label.into(),
            minutes_ago: t.minutes_ago,
            where_you_left_off: where_left,
            memory_hint: None,
            edited_files: t.edited_files.iter().take(4).cloned().collect(),
            suggestions: fallback_actions(t, st),
        });
    }

    let headline = if items.is_empty() {
        "最近没有未收尾的会话，随时可以开启新任务。".into()
    } else {
        let waiting = items.iter().filter(|x| x.state == "waiting").count();
        let ongoing = items.iter().filter(|x| x.state == "ongoing").count();
        let dropped = items.iter().filter(|x| x.state == "dropped").count();
        let finished = items.iter().filter(|x| x.state == "finished").count();
        let mut bits = Vec::new();
        if waiting > 0 {
            bits.push(format!("{waiting} 件等你拍板"));
        }
        if ongoing > 0 {
            bits.push(format!("{ongoing} 件正在后台推进"));
        }
        if dropped > 0 {
            bits.push(format!("{dropped} 件停在半路可接着收尾"));
        }
        if finished > 0 {
            bits.push(format!("{finished} 件刚交付完毕"));
        }
        format!("当前有 {}，点选即可接上。", bits.join("，"))
    };

    CatchupBrief {
        generated_at_ms: now_ms(),
        away_minutes,
        provider: "offline_heuristic".into(),
        model: "本机规则整理".into(),
        ai_powered: false,
        fallback_reason,
        headline,
        items,
    }
}

fn hydrate_brief(
    threads: &[ThreadPacket],
    raw: &str,
    away_minutes: u32,
    provider: ProviderKind,
) -> Result<CatchupBrief, serde_json::Error> {
    let parsed: RawCatchupOutput = serde_json::from_str(extract_json_object(raw))?;
    let mut seen = HashSet::new();
    let mut items = Vec::new();

    for r in parsed.items {
        let Some(t) = threads.iter().find(|x| x.key == r.s.trim()) else {
            continue;
        };
        if !seen.insert(t.key.as_str()) {
            continue;
        }
        let (st, st_label) = if r.state.trim().is_empty() {
            infer_state(t)
        } else {
            state_meta(&r.state)
        };
        let title = sanitize_title(&r.title, &t.project_name, &t.edited_files, &t.agent_label);
        let where_left = {
            let w = r.where_you_left_off.trim();
            if w.is_empty() {
                build_offline_brief(std::slice::from_ref(t), away_minutes, None)
                    .items
                    .into_iter()
                    .next()
                    .map(|x| x.where_you_left_off)
                    .unwrap_or_default()
            } else {
                clamp_chars(&clean_human_prose(w), 110)
            }
        };
        let memory_hint = {
            let m = r.memory_hint.trim();
            if m.is_empty() {
                None
            } else {
                Some(clamp_chars(m, 80))
            }
        };
        let mut suggestions: Vec<CatchupAction> = r
            .suggestions
            .into_iter()
            .filter(|a| !a.label.trim().is_empty() && !a.prompt.trim().is_empty())
            .take(3)
            .map(|a| CatchupAction {
                label: clamp_chars(a.label.trim(), 28),
                why: clamp_chars(a.why.trim(), 56),
                prompt: clamp_chars(a.prompt.trim(), 180),
                kind: normalize_kind(&a.kind, st).into(),
            })
            .collect();
        if suggestions.is_empty() {
            suggestions = fallback_actions(t, st);
        }

        items.push(CatchupItem {
            session_id: t.session_id.clone(),
            agent_id: t.agent_id.clone(),
            agent_label: t.agent_label.clone(),
            project_name: t.project_name.clone(),
            directory: t.directory.clone(),
            title,
            state: st.into(),
            state_label: st_label.into(),
            minutes_ago: t.minutes_ago,
            where_you_left_off: where_left,
            memory_hint,
            edited_files: t.edited_files.iter().take(4).cloned().collect(),
            suggestions,
        });
    }

    // Include any thread the model skipped so nothing urgent vanishes.
    for t in threads {
        if !seen.contains(t.key.as_str()) {
            if let Some(fallback_item) =
                build_offline_brief(std::slice::from_ref(t), away_minutes, None)
                    .items
                    .into_iter()
                    .next()
            {
                items.push(fallback_item);
            }
        }
    }

    let headline = {
        let h = parsed.headline.trim();
        if h.is_empty() {
            build_offline_brief(threads, away_minutes, None).headline
        } else {
            clamp_chars(h, 64)
        }
    };

    Ok(CatchupBrief {
        generated_at_ms: now_ms(),
        away_minutes,
        provider: serde_json::to_value(provider)
            .ok()
            .and_then(|v| v.as_str().map(String::from))
            .unwrap_or_else(|| "ai".into()),
        model: fast_model_label(provider),
        ai_powered: true,
        fallback_reason: None,
        headline,
        items,
    })
}

fn live_rank(status: Option<&str>, unread: bool) -> u8 {
    match status {
        Some("needs_input") => 0,
        Some("working") => 1,
        Some("done") if unread => 2,
        Some("done") => 3,
        Some("idle") => 4,
        _ => 5,
    }
}

fn resolve_provider(preferred: Option<ProviderKind>) -> Option<ProviderKind> {
    if let Some(kind) = preferred {
        if kind == ProviderKind::OfflineHeuristic {
            return None;
        }
        return Some(kind);
    }
    detect_providers()
        .into_iter()
        .find(|p| p.available && p.kind != ProviderKind::OfflineHeuristic)
        .map(|p| p.kind)
}

/// Generates a grounded Return-to-Work Catch-up Brief from live sessions + local SQLite history + Playbooks.
pub async fn generate_catchup_brief(
    db_path: &Path,
    live_candidates: &[CatchupCandidate],
    away_minutes: u32,
    preferred: Option<ProviderKind>,
) -> Result<CatchupBrief, MineError> {
    let now = now_ms();
    let (threads, memories) = {
        let store = Store::open(db_path)?;
        let board = store.farm_board()?;
        let farm_by_id: HashMap<&str, &FarmSession> = board
            .sessions
            .iter()
            .map(|s| (s.session_id.as_str(), s))
            .collect();
        let task_by_id: HashMap<&str, &FarmTask> = board
            .tasks
            .iter()
            .map(|t| (t.task_id.as_str(), t))
            .collect();

        // 1. Prioritize live candidates first, then merge newest interactive sessions from the last 48h.
        let mut sorted_live = live_candidates.to_vec();
        sorted_live.sort_by(|a, b| {
            live_rank(a.live_status.as_deref(), a.unread)
                .cmp(&live_rank(b.live_status.as_deref(), b.unread))
                .then_with(|| b.updated_at_ms.cmp(&a.updated_at_ms))
        });

        let mut picked: Vec<ThreadPacket> = Vec::new();
        let mut used_ids: HashSet<String> = HashSet::new();

        for lc in sorted_live {
            if picked.len() >= MAX_THREADS || !used_ids.insert(lc.session_id.clone()) {
                continue;
            }
            let fs = farm_by_id.get(lc.session_id.as_str()).copied();
            let task = fs
                .and_then(|s| s.task_id.as_deref())
                .and_then(|tid| task_by_id.get(tid).copied());
            let ts = lc.updated_at_ms.max(fs.map(|s| s.ended_at_ms).unwrap_or(0));
            let mins = ((now - ts).max(0) / 60_000) as u32;
            picked.push(ThreadPacket {
                key: format!("S{}", picked.len() + 1),
                session_id: lc.session_id,
                agent_id: lc.agent_id.clone(),
                agent_label: if lc.agent_label.trim().is_empty() {
                    agent_display_name(&lc.agent_id)
                } else {
                    lc.agent_label
                },
                project_name: if !lc.project_name.trim().is_empty() {
                    lc.project_name
                } else {
                    fs.map(|s| s.folder_name.clone()).unwrap_or_default()
                },
                directory: lc.directory,
                task_title: task.map(|t| t.title.clone()),
                task_summary: task.map(|t| t.summary.clone()),
                live_status: lc.live_status,
                live_summary: lc.live_summary,
                live_detail: lc.live_detail,
                recent_actions: lc.recent_actions,
                edited_files: lc.edited_files,
                todo_done: lc.todo_done,
                todo_total: lc.todo_total,
                todo_step: lc.todo_step,
                minutes_ago: mins,
                verdict: fs.map(|s| s.verdict.clone()),
                interrupts: fs.map(|s| s.interrupts).unwrap_or(0),
                corrections: fs.map(|s| s.corrections).unwrap_or(0),
                goal: fs.map(|s| s.goal.clone()).unwrap_or_default(),
                deliverable: fs.map(|s| s.deliverable.clone()).unwrap_or_default(),
                digest: None,
            });
        }

        // Fill remaining slots with most recent interactive sessions (even if >30 min old).
        for fs in &board.sessions {
            if picked.len() >= MAX_THREADS {
                break;
            }
            if now - fs.ended_at_ms > RECENT_LOOKBACK_MS {
                continue;
            }
            if !used_ids.insert(fs.session_id.clone()) {
                continue;
            }
            let task = fs
                .task_id
                .as_deref()
                .and_then(|tid| task_by_id.get(tid).copied());
            let dir = store
                .get_session(&fs.session_id)
                .ok()
                .flatten()
                .and_then(|rec| rec.directory);
            let mins = ((now - fs.ended_at_ms).max(0) / 60_000) as u32;
            picked.push(ThreadPacket {
                key: format!("S{}", picked.len() + 1),
                session_id: fs.session_id.clone(),
                agent_id: fs.agent_id.clone(),
                agent_label: agent_display_name(&fs.agent_id),
                project_name: fs.folder_name.clone(),
                directory: dir,
                task_title: task.map(|t| t.title.clone()),
                task_summary: task.map(|t| t.summary.clone()),
                live_status: None,
                live_summary: String::new(),
                live_detail: None,
                recent_actions: Vec::new(),
                edited_files: Vec::new(),
                todo_done: None,
                todo_total: None,
                todo_step: None,
                minutes_ago: mins,
                verdict: Some(fs.verdict.clone()),
                interrupts: fs.interrupts,
                corrections: fs.corrections,
                goal: fs.goal.clone(),
                deliverable: fs.deliverable.clone(),
                digest: None,
            });
        }

        let ids: Vec<String> = picked.iter().map(|t| t.session_id.clone()).collect();
        let digests = store.judge_digests(&ids).unwrap_or_default();
        let digest_map: HashMap<String, JudgeDigest> = digests
            .into_iter()
            .map(|d| (d.session_id.clone(), d))
            .collect();
        for t in &mut picked {
            t.digest = digest_map.get(&t.session_id).cloned();
        }

        let playbooks = store
            .list_playbooks(&["local".into()], None, 12)
            .unwrap_or_default();
        let memories: Vec<PromptMemoryHint> = playbooks
            .into_iter()
            .filter(|c| matches!(c.status, PlaybookStatus::Proven | PlaybookStatus::Confirmed))
            .take(6)
            .map(|c| PromptMemoryHint {
                title: clamp_chars(&c.body.title, 48),
                when: clamp_chars(&c.body.when_to_use, 64),
                do_this: clamp_chars(&c.body.do_this, 80),
                avoid: clamp_chars(&c.body.avoid, 64),
            })
            .collect();

        (picked, memories)
    };

    if threads.is_empty() {
        return Ok(build_offline_brief(&threads, away_minutes, None));
    }

    let Some(chosen) = resolve_provider(preferred) else {
        let reason = if preferred == Some(ProviderKind::OfflineHeuristic) {
            Some("当前使用离线规则整理；在 设置 › AI 订阅 选择 AI 可获得更具体的续接建议".into())
        } else {
            Some("尚未检测到可用 AI 模型，已用本机规则先帮你整理进度".into())
        };
        return Ok(build_offline_brief(&threads, away_minutes, reason));
    };

    let prompt = catchup_prompt(&threads, &memories, away_minutes);
    let fast_call = tokio::time::timeout(
        std::time::Duration::from_secs(28),
        invoke_fast_json(Some(chosen), &prompt, catchup_schema()),
    )
    .await;
    match fast_call {
        Ok(Ok((raw, used))) => match hydrate_brief(&threads, &raw, away_minutes, used) {
            Ok(brief) => Ok(brief),
            Err(_) => Ok(build_offline_brief(&threads, away_minutes, None)),
        },
        Ok(Err(_)) | Err(_) => Ok(build_offline_brief(&threads, away_minutes, None)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_thread(key: &str, sid: &str, status: Option<&str>) -> ThreadPacket {
        ThreadPacket {
            key: key.into(),
            session_id: sid.into(),
            agent_id: "codex".into(),
            agent_label: "Codex".into(),
            project_name: "quant_research".into(),
            directory: Some("/Users/demo/quant_research".into()),
            task_title: Some("构建量化交易策略脚本".into()),
            task_summary: None,
            live_status: status.map(String::from),
            live_summary: "正在验证回测收益曲线".into(),
            live_detail: Some("<LOCAL_PATH>".into()),
            recent_actions: vec!["改 gamma_robust.py".into(), "跑 pytest".into()],
            edited_files: vec!["gamma_robust.py".into()],
            todo_done: Some(2),
            todo_total: Some(4),
            todo_step: Some("补全滑点边界测试".into()),
            minutes_ago: 11,
            verdict: Some("ongoing".into()),
            interrupts: 1,
            corrections: 0,
            goal: "把 gamma_robust.py 的回测滑点修对".into(),
            deliverable: "已经改完主逻辑，还没跑边界测试".into(),
            digest: None,
        }
    }

    #[test]
    fn hydrate_maps_known_threads_strips_local_path_and_drops_hallucinations() {
        let t1 = sample_thread("S1", "codex:real-id-1", Some("done"));
        let t2 = sample_thread("S2", "claude:real-id-2", Some("needs_input"));
        let raw = r#"```json
        {
          "headline": "离开 10 分钟：策略脚本刚跑完，另一边等你确认",
          "items": [
            {
              "s": "S1",
              "title": "<LOCAL_PATH>",
              "state": "finished",
              "where_you_left_off": "改完了 gamma_robust.py 主逻辑，建议补跑滑点边界。",
              "memory_hint": "",
              "suggestions": [
                {
                  "label": "补跑滑点边界用例",
                  "why": "避免实盘极端波动下回测失真",
                  "prompt": "请针对 gamma_robust.py 补跑高滑点和缺口行情的边界测试并汇报结果。",
                  "kind": "verify"
                }
              ]
            },
            {
              "s": "S99",
              "title": "编造会话",
              "state": "finished",
              "where_you_left_off": "不存在",
              "memory_hint": "",
              "suggestions": []
            }
          ]
        }
        ```"#;
        let brief = hydrate_brief(&[t1, t2], raw, 10, ProviderKind::CodexCli).unwrap();
        assert!(brief.ai_powered);
        assert_eq!(
            brief.items.len(),
            2,
            "skipped real thread S2 is preserved via fallback"
        );
        assert_eq!(brief.items[0].session_id, "codex:real-id-1");
        assert_eq!(
            brief.items[0].title, "quant_research",
            "<LOCAL_PATH> title falls back to project"
        );
        assert_eq!(brief.items[0].state, "finished");
        assert_eq!(brief.items[0].suggestions[0].label, "补跑滑点边界用例");
        assert_eq!(brief.items[1].session_id, "claude:real-id-2");
        assert_eq!(brief.items[1].state, "waiting");
    }

    #[test]
    fn prompt_hides_raw_session_ids_and_paths() {
        let t = sample_thread("S1", "codex:secret-uuid-999", Some("working"));
        let prompt = catchup_prompt(&[t], &[], 12);
        assert!(prompt.contains("\"S1\""));
        assert!(prompt.contains("gamma_robust.py"));
        assert!(!prompt.contains("secret-uuid-999"));
        assert!(!prompt.contains("/Users/demo"));
    }

    #[test]
    fn clean_prose_strips_shell_noise_and_local_path_markers() {
        let noisy = "做了什么 - ~/Applications/Trace.app 换成了新版 && <LOCAL_PATH>";
        let cleaned = clean_human_prose(noisy);
        assert!(!cleaned.contains("<LOCAL_PATH>"));
        assert!(!cleaned.contains("~/Applications"));
        assert!(cleaned.contains("Trace.app"));
        assert_eq!(
            clean_action_step("跑 cd <LOCAL_PATH> && python3 - <<'PY'"),
            Some("运行 Python 验证脚本".into())
        );
    }
}
