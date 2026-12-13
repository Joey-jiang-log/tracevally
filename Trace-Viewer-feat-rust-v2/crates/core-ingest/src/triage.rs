use regex::Regex;
use std::sync::LazyLock;

use core_model::{
    is_correction_text, is_user_interrupt_text as model_is_user_interrupt_text, AutoPromptRules,
    EventCore, EventKind, SessionOutcome, TriageBucket,
};
use core_store::compute_active_duration_secs;

static ENV_CTX_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?is)<environment_context>.*?(?:</environment_context>|\z)").unwrap()
});
static USER_REQ_TAG_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<user_request>\s*(.*?)\s*</user_request>").unwrap());
static USER_QUERY_TAG_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<user_query>\s*(.*?)\s*</user_query>").unwrap());
static TIMESTAMP_TAG_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<timestamp>.*?(?:</timestamp>|\z)").unwrap());
static ADD_META_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?is)<ADDITIONAL_METADATA>.*?(?:</ADDITIONAL_METADATA>|\z)").unwrap()
});
static SYS_MSG_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<SYSTEM_MESSAGE>.*?(?:</SYSTEM_MESSAGE>|\z)").unwrap());
static CTX_SUM_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<CONTEXT_SUMMARY>.*?(?:</CONTEXT_SUMMARY>|\z)").unwrap());
static SYS_REMINDER_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<system-reminder>.*?(?:</system-reminder>|\z)").unwrap());
static LOCAL_CMD_CAVEAT_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?is)<local-command-caveat>.*?(?:</local-command-caveat>|\z)").unwrap()
});
static LOCAL_CMD_STDOUT_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?is)<local-command-(?:stdout|stderr)>.*?(?:</local-command-(?:stdout|stderr)>|\z)",
    )
    .unwrap()
});
static CMD_NAME_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<command-name>.*?(?:</command-name>|\z)").unwrap());
static CMD_MSG_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<command-message>.*?(?:</command-message>|\z)").unwrap());
static CMD_ARGS_TAG_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)</?command-args>").unwrap());
static EXT_CODEX_TAG_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?is)<external_codex_[a-z0-9_]+[^>]*>.*?(?:</external_codex_[a-z0-9_]+>|\z)")
        .unwrap()
});
static USER_ACTION_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<user_action>.*?(?:</user_action>|\z)").unwrap());
static USER_INFO_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<user_info>.*?(?:</user_info>|\n\n|\z)").unwrap());
static BASH_XML_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?is)<bash-(?:input|stdout|stderr)>.*?(?:</bash-(?:input|stdout|stderr)>|\z)")
        .unwrap()
});
static PASTED_CONTENT_TAG_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)</?pasted_content[^>]*>").unwrap());
static IMAGE_TAG_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\[Image(?:\s*#\d+|:\s*[^\]]+)\]").unwrap());
static LEADING_URL_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^(?:https?://\S+[\s,，:：;；-]*)+").unwrap());
static TASK_NOTIF_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?s)<task-notification>.*?(?:</task-notification>|\z)").unwrap());
static SUBAGENT_NOTIF_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?s)<subagent_notification>.*?(?:</subagent_notification>|\z)").unwrap()
});
static AGENT_MSG_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?s)<agent-message[^>]*>.*?(?:</agent-message>|\z)").unwrap());
static INSTRUCTIONS_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?s)<INSTRUCTIONS>.*?(?:</INSTRUCTIONS>|\z)").unwrap());
static PERMISSIONS_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?s)<permissions instructions>.*?(?:</permissions instructions>|\z)").unwrap()
});
static COLLAB_MODE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?s)<collaboration_mode>.*?(?:</collaboration_mode>|\z)").unwrap()
});
static SKILLS_INSTR_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?s)<skills_instructions>.*?(?:</skills_instructions>|\z)").unwrap()
});
static TOOL_RESULT_TAG_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?s)<tool_result[^>]*>.*?(?:</tool_result>|\z)").unwrap());
static TURN_ABORTED_TAG_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?s)<turn_aborted>.*?(?:</turn_aborted>|\z)").unwrap());
static MD_LINK_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\[([^\]\n]+)\]\([^)]+\)").unwrap());
static PURE_SLASH_CMD_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^/[a-zA-Z0-9_.:-]+$").unwrap());

// Single canonical correction signal list lives in `core_model::signals::CORRECTION_SIGNALS`.

static HARD_ABANDON_SIGNALS: &[&str] = &[
    "算了",
    "放弃",
    "先不管",
    "不做了",
    "别改了",
    "先不跑了",
    "全清掉",
    "回退吧",
    "彻底坏了",
    "越改越糟",
    "搞砸了",
    "never mind",
    "nevermind",
    "forget it",
    "give up",
    "abort",
    "revert everything",
    "made it worse",
];

static APPROVAL_SIGNALS: &[&str] = &[
    "可以了",
    "可以的",
    "没问题",
    "搞定",
    "太好了",
    "完美",
    "不错",
    "很好",
    "挺好",
    "好用",
    "解决了",
    "生效了",
    "对了",
    "谢谢",
    "感谢",
    "真棒",
    "厉害",
    "就这样",
    "收工",
    "通过了",
    "ok了",
    "满意",
    "行了",
    "稳了",
    "赞",
    "looks good",
    "lgtm",
    "works now",
    "that worked",
    "worked!",
    "perfect",
    "awesome",
    "great job",
    "thanks",
    "thank you",
    "solved",
    "all good",
    "ship it",
    "nice!",
];

static CLOSURE_ASSISTANT_SIGNALS: &[&str] = &[
    "已修复",
    "已完成",
    "已解决",
    "已验证",
    "已通过",
    "验证通过",
    "已改为",
    "已更新",
    "全部通过",
    "测试通过",
    "构建通过",
    "fixed",
    "verified",
    "all tests pass",
    "tests passed",
    "resolved",
    "completed",
];

static STRICT_ERROR_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)(?:exited with code [1-9]\d*|exit code[: ]+[1-9]\d*|traceback \(most recent call last\)|permission denied|operation not permitted|command failed|error\[e\d{4}\]|syntaxerror:|typeerror:|referenceerror:|http[/ ]?50[0234]|timed out after|panicked at|fatal:|enoent:|econnrefused)",
    )
    .unwrap()
});

static ENV_TOOL_ERROR_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)(?:http[/ ]?(?:401|403|429|500|502|503|504)|timed out|etimedout|econnrefused|econnreset|enotfound|dns|rate limit|quota|permission denied|operation not permitted|authorization denied|read-only file system|command not found|no space left|eaddrinuse|address already in use|database is locked|resource busy|sandbox|network error|fetch failed|ssl|tls|certificate)",
    )
    .unwrap()
});

static AGENT_MISTAKE_ERROR_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)(?:old_string not found|not unique in the file|failed to apply patch|patch failed|invalid arguments|invalid parameter|missing required parameter|unknown tool|no such tool|tool call failed|schema validation|failed to parse tool|malformed json)",
    )
    .unwrap()
});

pub fn is_user_interrupt_text(raw: &str) -> bool {
    model_is_user_interrupt_text(raw)
}

pub fn is_automated_prompt(raw: &str) -> bool {
    let trimmed = raw.trim();
    let lower = trimmed.to_lowercase();
    trimmed.contains("[SYSTEM NOTIFICATION - NOT USER INPUT]")
        || trimmed.contains("<task-notification>")
        || trimmed.contains("<subagent_notification>")
        || trimmed.starts_with("Another Claude session sent a message:")
        || trimmed.contains("[Subagent hand-back]")
        || lower.starts_with("your claude.ai usage limit has reset")
        || lower.starts_with("the user sent a new message while you were working:")
        || lower.starts_with("you did not call any tools.")
        || lower.starts_with("task from the coordinator")
        || lower.starts_with("the following is a <system_message>")
        || lower == "tool loaded."
        || lower.starts_with("[scheduled]")
        || lower.starts_with("[cron]")
        || lower.starts_with("[heartbeat]")
        || lower.starts_with("[automated]")
        || lower.contains("automated background-task")
        || lower.contains("this is an automated scheduled")
        || lower.contains("you are running as an automated")
        || lower.contains("<scheduled-task>")
        || lower.contains("heartbeat check")
        || trimmed.contains("每日定时")
        || trimmed.contains("定时巡检")
        || trimmed.contains("定时汇总")
        || trimmed.contains("无人值守")
}

/// Detect spawned subagent, adversarial auditor, automated worker, or system-prompt eval sessions
/// using editable `AutoPromptRules` data (SPEC §3.3, D6).
pub fn classify_prompt_session(
    rules: &AutoPromptRules,
    agent_id: &str,
    raw: &str,
    turns: i64,
) -> Option<(&'static str, &'static str)> {
    rules.classify_prompt_session(agent_id, raw, turns)
}

pub fn clean_user_text(raw: &str, max_chars: usize) -> String {
    let pre_trimmed = raw.trim();
    let pre_lower = pre_trimmed.to_lowercase();
    if pre_trimmed.is_empty()
        || is_user_interrupt_text(pre_trimmed)
        || pre_trimmed.starts_with("[SYSTEM NOTIFICATION - NOT USER INPUT]")
        || pre_trimmed.starts_with("Another Claude session sent a message:")
        || pre_trimmed.starts_with("[Subagent hand-back]")
        || pre_lower.starts_with("this session is being continued from a previous conversation")
        || pre_lower.starts_with("your claude.ai usage limit has reset")
        || pre_lower.starts_with("the user sent a new message while you were working:")
        || pre_lower.starts_with("you did not call any tools.")
        || pre_lower.starts_with("task from the coordinator")
        || pre_lower.starts_with("the following is a <system_message>")
        || pre_lower.contains("<artifact-content-authored-by-others")
        || pre_lower == "tool loaded."
    {
        return String::new();
    }

    let mut s = raw.to_string();
    if let Some(cap) = USER_REQ_TAG_RE.captures(&s) {
        if let Some(m) = cap.get(1) {
            s = m.as_str().to_string();
        }
    } else if let Some(cap) = USER_QUERY_TAG_RE.captures(&s) {
        if let Some(m) = cap.get(1) {
            s = m.as_str().to_string();
        }
    }

    s = TIMESTAMP_TAG_RE.replace_all(&s, " ").into_owned();
    s = ENV_CTX_RE.replace_all(&s, " ").into_owned();
    s = ADD_META_RE.replace_all(&s, " ").into_owned();
    s = SYS_MSG_RE.replace_all(&s, " ").into_owned();
    s = CTX_SUM_RE.replace_all(&s, " ").into_owned();
    s = SYS_REMINDER_RE.replace_all(&s, " ").into_owned();
    s = LOCAL_CMD_CAVEAT_RE.replace_all(&s, " ").into_owned();
    s = LOCAL_CMD_STDOUT_RE.replace_all(&s, " ").into_owned();
    s = CMD_NAME_RE.replace_all(&s, " ").into_owned();
    s = CMD_MSG_RE.replace_all(&s, " ").into_owned();
    s = CMD_ARGS_TAG_RE.replace_all(&s, " ").into_owned();
    s = EXT_CODEX_TAG_RE.replace_all(&s, " ").into_owned();
    s = USER_ACTION_RE.replace_all(&s, " ").into_owned();
    s = USER_INFO_RE.replace_all(&s, " ").into_owned();
    s = BASH_XML_RE.replace_all(&s, " ").into_owned();
    s = TASK_NOTIF_RE.replace_all(&s, " ").into_owned();
    s = SUBAGENT_NOTIF_RE.replace_all(&s, " ").into_owned();
    s = AGENT_MSG_RE.replace_all(&s, " ").into_owned();
    s = INSTRUCTIONS_RE.replace_all(&s, " ").into_owned();
    s = PERMISSIONS_RE.replace_all(&s, " ").into_owned();
    s = COLLAB_MODE_RE.replace_all(&s, " ").into_owned();
    s = SKILLS_INSTR_RE.replace_all(&s, " ").into_owned();
    s = TOOL_RESULT_TAG_RE.replace_all(&s, " ").into_owned();
    s = TURN_ABORTED_TAG_RE.replace_all(&s, " ").into_owned();
    s = PASTED_CONTENT_TAG_RE.replace_all(&s, " ").into_owned();
    s = IMAGE_TAG_RE.replace_all(&s, " ").into_owned();
    s = MD_LINK_RE.replace_all(&s, "$1").into_owned();

    // Strip boilerplate instruction prefixes & continuation summaries
    let trimmed = s.trim();
    if trimmed.is_empty()
        || trimmed.starts_with("# AGENTS.md instructions")
        || trimmed.starts_with("Referenced ChatGPT conversation")
        || trimmed.starts_with("The following is the Codex agent history")
        || trimmed.starts_with("<turn_aborted>")
        || trimmed.starts_with("This session is being continued")
        || trimmed.starts_with("1. Primary Request and Intent:")
        || trimmed.starts_with("Comments on artifact URI:")
        || trimmed.starts_with("[SYSTEM NOTIFICATION")
        || trimmed.starts_with("Another Claude session sent a message:")
        || trimmed.starts_with("[Subagent hand-back]")
        || is_user_interrupt_text(trimmed)
        || PURE_SLASH_CMD_RE.is_match(trimmed)
    {
        return String::new();
    }

    let collapsed: String = trimmed.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() || PURE_SLASH_CMD_RE.is_match(&collapsed) {
        return String::new();
    }
    truncate_chars(&collapsed, max_chars)
}

/// Clean a session goal title: strips XML/JSON shells and removes leading `http://` / `https://`
/// URLs whenever substantive human intent follows them (keeping URL-only prompts intact).
pub fn clean_goal_text(raw: &str, max_chars: usize) -> String {
    let base = clean_user_text(raw, max_chars.saturating_mul(2).max(260));
    if base.is_empty() {
        return String::new();
    }
    let stripped = LEADING_URL_RE.replace(&base, "").trim().to_string();
    let candidate = if stripped.chars().count() >= 4
        && !stripped.to_lowercase().starts_with("http://")
        && !stripped.to_lowercase().starts_with("https://")
    {
        stripped
    } else {
        base
    };
    truncate_chars(&candidate, max_chars)
}

pub fn truncate_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max_chars).collect();
    out.push('…');
    out
}

pub fn is_correction_message(text: &str) -> bool {
    is_correction_text(text)
}

pub fn is_hard_abandon_message(text: &str) -> bool {
    let lower = text.to_lowercase();
    if lower.chars().count() < 2 {
        return false;
    }
    HARD_ABANDON_SIGNALS.iter().any(|kw| lower.contains(kw))
}

pub fn is_approval_message(text: &str) -> bool {
    let lower = text.to_lowercase();
    if lower.chars().count() < 2 {
        return false;
    }
    if is_correction_message(text) || is_hard_abandon_message(text) {
        return false;
    }
    // Guard against negated approval like "还不可以" / "不太好" / "not good"
    if lower.contains("不行")
        || lower.contains("不对")
        || lower.contains("不好")
        || lower.contains("还没")
        || lower.contains("没解决")
        || lower.contains("not good")
        || lower.contains("not fixed")
        || lower.contains("not working")
    {
        return false;
    }
    APPROVAL_SIGNALS.iter().any(|kw| lower.contains(kw))
}

fn is_closure_assistant_reply(text: &str) -> bool {
    let lower = text.to_lowercase();
    if lower.chars().count() < 8 {
        return false;
    }
    CLOSURE_ASSISTANT_SIGNALS
        .iter()
        .any(|kw| lower.contains(kw))
}

pub fn looks_like_error(text: &str) -> bool {
    let lower = text.to_lowercase();
    if lower.contains("exited with code 0")
        || lower.contains("exit code: 0")
        || lower.contains("exit code 0")
    {
        return false;
    }
    STRICT_ERROR_RE.is_match(text)
}

/// Distinguish Agent's own mistakes from external tool / environment / network errors.
/// Pure tool/environment errors must NOT be blamed directly on the Agent.
pub fn classify_error_is_agent(ev: &EventCore) -> bool {
    if ENV_TOOL_ERROR_RE.is_match(&ev.short_summary) {
        return false;
    }
    match ev.kind {
        EventKind::Error => true,
        EventKind::ToolResult => AGENT_MISTAKE_ERROR_RE.is_match(&ev.short_summary),
        _ => false,
    }
}

pub fn is_substantive_goal(text: &str) -> bool {
    let t = text.trim();
    if t.chars().count() < 6 {
        return false;
    }
    !matches!(
        t.to_lowercase().as_str(),
        "继续"
            | "继续。"
            | "继续吧"
            | "好的"
            | "可以"
            | "可以的"
            | "可以的。"
            | "ok"
            | "yes"
            | "proceed"
    )
}

pub fn classify_workstream(goal: &str, tool_names: &[String], directory: Option<&str>) -> String {
    let mut bag = goal.to_lowercase();
    for t in tool_names.iter().take(20) {
        bag.push(' ');
        bag.push_str(&t.to_lowercase());
    }
    if let Some(d) = directory {
        bag.push(' ');
        bag.push_str(&d.to_lowercase());
    }

    let ui_hits = count_hits(
        &bag,
        &[
            "ui",
            "ux",
            "html",
            "css",
            "tailwind",
            "demo",
            "前端",
            "界面",
            "页面",
            "原型",
            "设计",
            "排版",
            "弹窗",
            "截图",
            "swiftui",
            "react",
            "next",
            "figma",
            "browser",
            "playwright",
            "视觉",
            "样式",
            "组件",
            "onboarding",
            "像素",
            "赛博",
            "牧场",
        ],
    );
    let debug_hits = count_hits(
        &bag,
        &[
            "bug",
            "fix",
            "error",
            "timeout",
            "503",
            "排错",
            "报错",
            "修复",
            "超时",
            "调试",
            "阻塞",
            "崩溃",
            "deploy",
            "gcloud",
            "docker",
            "sandbox",
            "permission",
            "sqlite",
            "rust",
            "cargo",
            "build",
            "compile",
            "server",
            "cli",
            "brew",
            "dmg",
        ],
    );
    let research_hits = count_hits(
        &bag,
        &[
            "paper",
            "arxiv",
            "调研",
            "论文",
            "文档",
            "报告",
            "总结",
            "研究",
            "投研",
            "财报",
            "股票",
            "分析",
            "写作",
            "文章",
            "文案",
            "flyer",
            "pdf",
            "小红书",
            "竞品",
            "资料",
            "整理",
            "采访",
            "访谈",
        ],
    );
    let workflow_hits = count_hits(
        &bag,
        &[
            "agent",
            "skill",
            "mcp",
            "hook",
            "trace",
            "hivemind",
            "langsmith",
            "langfuse",
            "memory",
            "prompt",
            "workflow",
            "工作流",
            "自动化",
            "定时",
            "记忆",
            "复用",
            "聚类",
        ],
    );
    let data_hits = count_hits(
        &bag,
        &[
            "sql",
            "postgres",
            "supabase",
            "database",
            "api",
            "schema",
            "pipeline",
            "etl",
            "python",
            "pandas",
            "数据",
            "数据库",
            "后端",
            "接口",
            "爬虫",
            "脚本",
        ],
    );

    let candidates = [
        ("ui-design", ui_hits),
        ("debug-ops", debug_hits),
        ("research-writing", research_hits),
        ("agent-workflow", workflow_hits),
        ("data-backend", data_hits),
    ];

    candidates
        .into_iter()
        .max_by_key(|(_, score)| *score)
        .filter(|(_, score)| *score > 0)
        .map(|(k, _)| k.to_string())
        .unwrap_or_else(|| "general".to_string())
}

fn count_hits(haystack: &str, needles: &[&str]) -> usize {
    needles.iter().filter(|n| haystack.contains(**n)).count()
}

#[derive(Debug, Clone)]
pub struct TriageResult {
    pub score: f64,
    pub bucket: TriageBucket,
    pub outcome: SessionOutcome,
    pub reasons: Vec<String>,
    pub user_correction_count: i64,
    pub error_count: i64,
    pub turn_count: i64,
    pub cluster_id: String,
    // ---- P0 Fact Layer ----
    pub session_kind: String,
    pub active_duration_secs: i64,
    pub user_interrupt_count: i64,
    pub agent_error_count: i64,
    pub tool_error_count: i64,
    pub verdict_label: String,
    pub verdict_source: String,
    pub verdict_confidence: f64,
    pub real_input_tokens: i64,
    pub real_output_tokens: i64,
    pub real_cache_tokens: i64,
    pub token_source: String,
    pub queued_count: i64,
    pub auto_kind: String,
}

#[derive(Debug, Clone, Default)]
pub struct ExtraSignals {
    pub grok_errors: i64,
    pub grok_tool_failures: i64,
    pub grok_cancellations: i64,
    pub grok_regenerations: i64,
    pub grok_reverted: bool,
    pub grok_turns: i64,
    // ---- P0 Fact Layer signals from parsers ----
    pub user_interrupt_count: i64,
    pub last_event_was_interrupt: bool,
    pub is_automated: bool,
    /// Hard automated flag (e.g. Codex `source == "exec"`) that applies even when `turns > 0`.
    pub force_automated: bool,
    pub queued_count: i64,
    /// Optional parser-provided automated subtype (`"cross_review"` | `"guardian"` | `"subagent"` | `"scheduled"` | `"other"`).
    pub auto_kind: String,
    pub real_input_tokens: i64,
    pub real_output_tokens: i64,
    pub real_cache_tokens: i64,
    pub has_real_usage: bool,
    pub est_input_bytes: i64,
    pub est_output_bytes: i64,
}

pub fn classify_auto_kind(raw: &str, hint: &str) -> &'static str {
    let h = hint.trim().to_ascii_lowercase();
    // Respect explicit structured signals first (SPEC §3.3)
    match h.as_str() {
        "exec" => return "exec",
        "guardian" => return "guardian",
        "cross_review" => return "cross_review",
        "scheduled" => return "scheduled",
        "subagent" => return "subagent",
        _ => {}
    }
    let lower = raw.trim().to_lowercase();
    if lower.contains("adversarial")
        || lower.contains("cross-review")
        || lower.contains("cross review")
        || lower.contains("code review")
        || lower.contains("review round")
        || lower.contains("review the current code changes")
        || lower.contains("confirmation read of ")
        || lower.contains("narrow re-read")
        || lower.contains("独立代码审查")
        || lower.contains("交叉审查")
        || lower.contains("代码审查")
    {
        return "cross_review";
    }
    if lower.contains("guardian") {
        return "guardian";
    }
    if lower.contains("<scheduled-task>")
        || lower.contains("[scheduled]")
        || lower.contains("[cron]")
        || lower.contains("heartbeat")
        || lower.contains("每日定时")
        || lower.contains("定时巡检")
        || lower.contains("定时汇总")
        || lower.contains("无人值守")
    {
        return "scheduled";
    }
    "other"
}

fn resolve_tokens(events: &[EventCore], extra: &ExtraSignals) -> (i64, i64, i64, String) {
    if extra.has_real_usage
        && (extra.real_input_tokens > 0
            || extra.real_output_tokens > 0
            || extra.real_cache_tokens > 0)
    {
        return (
            extra.real_input_tokens.max(0),
            extra.real_output_tokens.max(0),
            extra.real_cache_tokens.max(0),
            "usage".to_string(),
        );
    }

    let mut in_bytes = extra.est_input_bytes;
    let mut out_bytes = extra.est_output_bytes;
    if in_bytes == 0 && out_bytes == 0 {
        for ev in events {
            let b = ev.short_summary.len() as i64;
            match ev.kind {
                EventKind::User | EventKind::ToolResult => in_bytes += b,
                EventKind::Assistant | EventKind::ToolCall => out_bytes += b,
                _ => {}
            }
        }
    }
    let est_in = ((in_bytes as f64) / 4.2).round() as i64;
    let est_out = ((out_bytes as f64) / 4.2).round() as i64;
    if est_in > 0 || est_out > 0 {
        (est_in, est_out, 0, "estimated".to_string())
    } else {
        (0, 0, 0, "none".to_string())
    }
}

/// 0ms local rule-based triage & 4-class verdict engine.
/// Only uses strong evidence signals; ambiguous sessions stay `"unknown"` (never guessed).
pub fn evaluate_session_triage(
    agent_id: &str,
    events: &[EventCore],
    clean_goal: &str,
    directory: Option<&str>,
    is_subagent: bool,
    extra: &ExtraSignals,
    rules: &AutoPromptRules,
) -> TriageResult {
    let mut turns = 0i64;
    let mut queued = 0i64;
    let mut agent_errors = extra.grok_errors;
    let mut tool_errors = extra.grok_tool_failures;
    let mut corrections = extra.grok_regenerations;
    let interrupts = extra.user_interrupt_count + extra.grok_cancellations;
    let mut tool_names = Vec::new();
    let mut tool_call_count = 0i64;

    let mut last_was_error = false;
    let mut last_was_agent_error = false;
    let mut saw_recovery = false;

    let mut last_user_idx: Option<usize> = None;
    let mut last_correction_idx: Option<usize> = None;
    let mut last_approval_idx: Option<usize> = None;
    let mut last_abandon_idx: Option<usize> = None;
    let mut last_interrupt_idx: Option<usize> = None;

    for (idx, ev) in events.iter().enumerate() {
        match ev.kind {
            EventKind::User => {
                // D3 (SPEC §3.2): Injected non-human messages stay in events_core for drawer inspection
                // but are excluded from turns, queued counts, corrections, and verdicts.
                if ev.user_origin.as_deref() == Some("injected") {
                    continue;
                }
                if ev.user_origin.as_deref() == Some("queued")
                    || ev.tool_name.as_deref() == Some("queued")
                {
                    queued += 1;
                } else {
                    turns += 1;
                }
                let seen_human = turns + queued;
                last_user_idx = Some(idx);
                if seen_human > 1 {
                    if is_hard_abandon_message(&ev.short_summary) {
                        last_abandon_idx = Some(idx);
                        corrections += 1;
                        last_correction_idx = Some(idx);
                    } else if is_correction_message(&ev.short_summary) {
                        corrections += 1;
                        last_correction_idx = Some(idx);
                    } else if is_approval_message(&ev.short_summary) {
                        last_approval_idx = Some(idx);
                    }
                }
            }
            EventKind::Error => {
                if classify_error_is_agent(ev) {
                    agent_errors += 1;
                    last_was_agent_error = true;
                } else {
                    tool_errors += 1;
                }
                last_was_error = true;
            }
            EventKind::ToolResult => {
                if ev.is_error {
                    if classify_error_is_agent(ev) {
                        agent_errors += 1;
                        last_was_agent_error = true;
                    } else {
                        tool_errors += 1;
                    }
                    last_was_error = true;
                } else if last_was_error {
                    saw_recovery = true;
                    last_was_error = false;
                    last_was_agent_error = false;
                }
            }
            EventKind::ToolCall => {
                tool_call_count += 1;
                if let Some(t) = &ev.tool_name {
                    tool_names.push(t.clone());
                }
            }
            EventKind::Assistant => {
                if last_was_error && !ev.is_error && ev.short_summary.chars().count() > 25 {
                    saw_recovery = true;
                    last_was_error = false;
                    last_was_agent_error = false;
                }
            }
            EventKind::System => {
                if is_user_interrupt_text(&ev.short_summary) {
                    last_interrupt_idx = Some(idx);
                }
            }
        }
    }

    turns = turns.max(extra.grok_turns);
    let queued_count = queued.max(extra.queued_count);
    let total_human_msgs = turns + queued_count;
    let errors = agent_errors + tool_errors;
    let event_count = events.len() as i64;
    let cluster_id = classify_workstream(clean_goal, &tool_names, directory);
    let active_duration_secs = compute_active_duration_secs(events);
    let (real_input_tokens, real_output_tokens, real_cache_tokens, token_source) =
        resolve_tokens(events, extra);

    let first_user_summary = events
        .iter()
        .find(|e| {
            e.kind == EventKind::User
                && e.user_origin.as_deref() != Some("injected")
                && !e.short_summary.is_empty()
        })
        .map(|e| e.short_summary.as_str())
        .unwrap_or(clean_goal);

    let prompt_match = classify_prompt_session(rules, agent_id, clean_goal, total_human_msgs)
        .or_else(|| classify_prompt_session(rules, agent_id, first_user_summary, total_human_msgs));

    let (session_kind, prompt_auto_kind) = if total_human_msgs == 0 && !extra.is_automated {
        // Empty 0-turn stubs (e.g., Codex pre-init guardian/exec/subagent shells with no user turn)
        // are noise, not automated runs.
        ("noise", None)
    } else if is_subagent {
        ("subagent", None)
    } else if extra.force_automated || (extra.is_automated && total_human_msgs == 0) {
        ("automated", None)
    } else if let Some((pk, ak)) = prompt_match {
        (pk, Some(ak))
    } else if (clean_goal.trim().is_empty() && event_count < 4 && extra.grok_turns <= 1)
        || (total_human_msgs == 1
            && !is_substantive_goal(clean_goal)
            && tool_call_count == 0
            && errors == 0
            && corrections == 0
            && interrupts == 0)
    {
        ("noise", None)
    } else {
        ("interactive", None)
    };

    if session_kind != "interactive" {
        let auto_kind = if session_kind == "subagent" || session_kind == "automated" {
            let hint = if !extra.auto_kind.is_empty() {
                extra.auto_kind.as_str()
            } else if let Some(ak) = prompt_auto_kind {
                ak
            } else {
                session_kind
            };
            classify_auto_kind(first_user_summary, hint).to_string()
        } else {
            String::new()
        };
        let reason = match session_kind {
            "subagent" => "子 Agent 内部轨迹",
            "automated" => "定时/自动触发任务",
            _ => "空壳或无有效用户输入会话",
        };
        return TriageResult {
            score: 0.0,
            bucket: TriageBucket::Noise,
            outcome: SessionOutcome::Unknown,
            reasons: vec![reason.into()],
            user_correction_count: corrections,
            error_count: errors,
            turn_count: turns,
            cluster_id,
            session_kind: session_kind.to_string(),
            active_duration_secs,
            user_interrupt_count: interrupts,
            agent_error_count: agent_errors,
            tool_error_count: tool_errors,
            verdict_label: "unknown".to_string(),
            verdict_source: "rule".to_string(),
            verdict_confidence: 0.0,
            real_input_tokens,
            real_output_tokens,
            real_cache_tokens,
            token_source,
            queued_count,
            auto_kind,
        };
    }

    // ---- Triage priority score (for mining/review ordering, NOT a session quality grade) ----
    let mut score = 0.0f64;
    let mut reasons = Vec::new();
    if corrections > 0 {
        let pts = (corrections as f64 * 26.0).min(65.0);
        score += pts;
        reasons.push(format!("中途纠正/重来 {} 次", corrections));
    }
    if interrupts > 0 {
        score += (interrupts as f64 * 14.0).min(35.0);
        reasons.push(format!("用户主动打断 {} 次", interrupts));
    }
    if extra.grok_reverted {
        score += 24.0;
        reasons.push("触发过回退操作".into());
    }
    if errors > 0 {
        let pts = if saw_recovery {
            (errors as f64 * 8.0 + 20.0).min(48.0)
        } else {
            (errors as f64 * 6.0).min(28.0)
        };
        score += pts;
        if saw_recovery {
            reasons.push(format!("经历 {} 次报错并成功救回", errors));
        } else {
            reasons.push(format!(
                "出现 {} 次报错（Agent {} / 工具环境 {}）",
                errors, agent_errors, tool_errors
            ));
        }
    }
    if turns >= 5 {
        score += 18.0;
        reasons.push(format!("多轮深度协作（{} 轮）", turns));
    } else if turns >= 3 {
        score += 10.0;
    }
    if event_count >= 25 {
        score += 12.0;
        reasons.push(format!("高投入执行（{} 事件）", event_count));
    } else if event_count >= 10 {
        score += 5.0;
    }
    if turns <= 1 && errors == 0 && corrections == 0 && interrupts == 0 {
        score = score.min(8.0);
        reasons.clear();
        reasons.push("单轮直接任务".into());
    }
    if !is_substantive_goal(clean_goal) {
        score *= 0.55;
    }

    let bucket = if score >= 50.0
        && (corrections > 0 || interrupts > 0 || (errors > 0 && turns >= 2) || turns >= 5)
    {
        TriageBucket::HighValue
    } else if score >= 22.0 && turns >= 2 {
        TriageBucket::Candidate
    } else {
        TriageBucket::Noise
    };

    // ---- 4-Class Rule Verdict (strong signals only, 0-token, no false tool-error blame) ----
    let has_verified_closure_after = |pivot_idx: usize| -> bool {
        let tail = &events[pivot_idx + 1..];
        if tail.is_empty() {
            return false;
        }
        let mut saw_ok_tool = false;
        let mut saw_closure_reply = false;
        let mut trailing_agent_err = false;
        let mut trailing_interrupt = false;
        for ev in tail {
            match ev.kind {
                EventKind::ToolResult => {
                    if ev.is_error {
                        if classify_error_is_agent(ev) {
                            trailing_agent_err = true;
                        }
                    } else {
                        saw_ok_tool = true;
                        trailing_agent_err = false;
                    }
                }
                EventKind::Error => {
                    if classify_error_is_agent(ev) {
                        trailing_agent_err = true;
                    }
                }
                EventKind::Assistant => {
                    if is_closure_assistant_reply(&ev.short_summary) {
                        saw_closure_reply = true;
                        trailing_agent_err = false;
                    }
                }
                EventKind::System if is_user_interrupt_text(&ev.short_summary) => {
                    trailing_interrupt = true;
                }
                _ => {}
            }
        }
        !trailing_agent_err
            && !trailing_interrupt
            && !extra.last_event_was_interrupt
            && saw_closure_reply
            && (saw_ok_tool || tool_call_count == 0)
    };

    let had_correction_or_interrupt = corrections > 0 || interrupts > 0 || extra.grok_reverted;
    let last_pivot_idx = match (last_correction_idx, last_interrupt_idx) {
        (Some(c), Some(i)) => Some(c.max(i)),
        (Some(c), None) => Some(c),
        (None, Some(i)) => Some(i),
        (None, None) => None,
    };

    let (verdict_label, verdict_confidence, outcome) = if let Some(ab_idx) = last_abandon_idx {
        if last_approval_idx.is_none_or(|ap| ap < ab_idx) {
            ("failed", 0.88, SessionOutcome::Unresolved)
        } else {
            ("recovered", 0.86, SessionOutcome::Recovered)
        }
    } else if extra.grok_reverted && last_approval_idx.is_none() {
        ("failed", 0.84, SessionOutcome::Unresolved)
    } else if had_correction_or_interrupt {
        let approval_after_pivot = match (last_approval_idx, last_pivot_idx) {
            (Some(ap), Some(pv)) => ap > pv,
            (Some(_), None) => true,
            _ => false,
        };
        if approval_after_pivot {
            ("recovered", 0.90, SessionOutcome::Recovered)
        } else if let Some(pv) = last_pivot_idx {
            if has_verified_closure_after(pv) {
                ("recovered", 0.72, SessionOutcome::Recovered)
            } else if extra.last_event_was_interrupt
                || last_was_agent_error
                || last_user_idx == Some(pv)
                || corrections >= 2
            {
                ("failed", 0.78, SessionOutcome::Unresolved)
            } else {
                ("unknown", 0.0, SessionOutcome::Unknown)
            }
        } else if extra.last_event_was_interrupt {
            ("failed", 0.80, SessionOutcome::Unresolved)
        } else {
            ("unknown", 0.0, SessionOutcome::Unknown)
        }
    } else if last_approval_idx.is_some()
        && last_approval_idx == last_user_idx
        && !last_was_agent_error
        && !extra.last_event_was_interrupt
    {
        ("smooth", 0.90, SessionOutcome::Smooth)
    } else if agent_errors >= 2 && last_was_agent_error {
        ("failed", 0.75, SessionOutcome::Unresolved)
    } else {
        ("unknown", 0.0, SessionOutcome::Unknown)
    };

    TriageResult {
        score: (score * 10.0).round() / 10.0,
        bucket,
        outcome,
        reasons,
        user_correction_count: corrections,
        error_count: errors,
        turn_count: turns,
        cluster_id,
        session_kind: session_kind.to_string(),
        active_duration_secs,
        user_interrupt_count: interrupts,
        agent_error_count: agent_errors,
        tool_error_count: tool_errors,
        verdict_label: verdict_label.to_string(),
        verdict_source: "rule".to_string(),
        verdict_confidence,
        real_input_tokens,
        real_output_tokens,
        real_cache_tokens,
        token_source,
        queued_count,
        auto_kind: String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_model::PayloadPointer;

    fn mk_ev_ts(seq: i64, ts_ms: i64, kind: EventKind, summary: &str, is_error: bool) -> EventCore {
        EventCore {
            event_id: format!("e-{seq}"),
            session_id: "s-1".into(),
            agent_id: "codex".into(),
            dotted_order: format!("t00001.e{:06}", seq),
            seq,
            ts_ms,
            kind,
            tool_name: if kind == EventKind::ToolCall {
                Some("run_command".into())
            } else {
                None
            },
            is_error,
            short_summary: summary.into(),
            pointer: PayloadPointer {
                source_path: "/tmp/x.jsonl".into(),
                byte_offset: 0,
                byte_len: 10,
                external_ref: None,
            },
            user_origin: if kind == EventKind::User {
                Some("typed".into())
            } else {
                None
            },
        }
    }

    fn mk_ev(seq: i64, kind: EventKind, summary: &str, is_error: bool) -> EventCore {
        mk_ev_ts(seq, 1_000_000 + seq * 1000, kind, summary, is_error)
    }

    #[test]
    fn high_value_correction_and_error_recovery_beats_one_turn_noise() {
        let noisy = vec![
            mk_ev(1, EventKind::User, "hello", false),
            mk_ev(2, EventKind::Assistant, "hi there", false),
        ];
        let rules = AutoPromptRules::default();
        let r_noise = evaluate_session_triage(
            "codex",
            &noisy,
            "hello",
            None,
            false,
            &ExtraSignals::default(),
            &rules,
        );
        assert_eq!(r_noise.bucket, TriageBucket::Noise);
        assert_eq!(r_noise.session_kind, "noise");
        assert_eq!(r_noise.verdict_label, "unknown");

        let rich = vec![
            mk_ev(1, EventKind::User, "修复本地 Trace Viewer 503 超时", false),
            mk_ev(2, EventKind::ToolCall, "run_command", false),
            mk_ev(3, EventKind::ToolResult, "HTTP 503 timeout", true),
            mk_ev(
                4,
                EventKind::User,
                "不对，还是不行，先查实际打开的文件",
                false,
            ),
            mk_ev(5, EventKind::ToolCall, "run_command", false),
            mk_ev(6, EventKind::ToolResult, "ok 200 50ms", false),
            mk_ev(
                7,
                EventKind::Assistant,
                "已改为直读 traces.db 并验证 200 OK，耗时 50ms。",
                false,
            ),
        ];
        let r_rich = evaluate_session_triage(
            "codex",
            &rich,
            "修复本地 Trace Viewer 503 超时",
            None,
            false,
            &ExtraSignals::default(),
            &rules,
        );
        assert_eq!(r_rich.bucket, TriageBucket::HighValue);
        assert_eq!(r_rich.session_kind, "interactive");
        assert_eq!(r_rich.verdict_label, "recovered");
        assert_eq!(r_rich.outcome, SessionOutcome::Recovered);
        assert_eq!(r_rich.tool_error_count, 1);
        assert_eq!(r_rich.agent_error_count, 0);
        assert_eq!(r_rich.cluster_id, "debug-ops");
    }

    #[test]
    fn active_duration_caps_at_120s_and_drops_idle_cross_day_gaps() {
        // Gaps: 10s (+10s), 150s (capped to +120s), 3600s (idle break +0s), 25s (+25s), 600s (idle break +0s) => 155s
        let base = 1_700_000_000_000i64;
        let evs = vec![
            mk_ev_ts(1, base, EventKind::User, "开始排查问题", false),
            mk_ev_ts(2, base + 10_000, EventKind::Assistant, "先看日志", false),
            mk_ev_ts(3, base + 160_000, EventKind::ToolResult, "build ok", false),
            mk_ev_ts(
                4,
                base + 3_760_000,
                EventKind::User,
                "隔了一小时继续",
                false,
            ),
            mk_ev_ts(
                5,
                base + 3_785_000,
                EventKind::ToolCall,
                "run_command",
                false,
            ),
            mk_ev_ts(
                6,
                base + 4_385_000,
                EventKind::Assistant,
                "隔了十分钟回复",
                false,
            ),
        ];
        assert_eq!(compute_active_duration_secs(&evs), 155);
    }

    #[test]
    fn cleans_slash_xml_shells_leading_urls_and_detects_subagent_prompts() {
        assert_eq!(
            clean_user_text(
                "<command-name>/clear</command-name>\n<command-message>clear</command-message>\n<command-args></command-args>",
                220
            ),
            ""
        );
        assert_eq!(
            clean_user_text(
                "<external_codex_apps_open_page>{\"page_id\":null}</external_codex_apps_open_page>",
                220
            ),
            ""
        );
        assert_eq!(
            clean_user_text("<user_request>  帮我整理一下接口文档  </user_request>", 220),
            "帮我整理一下接口文档"
        );
        assert_eq!(
            clean_user_text(
                "<pasted_content id=\"095d\"> 帮我看一下首页排版 </pasted_content id=\"095d\">",
                220
            ),
            "帮我看一下首页排版"
        );
        assert_eq!(
            clean_goal_text(
                "http://127.0.0.1:18765/mingrui-b/index.html 你来看一下这个我们现在做的官网，但我觉得太丑了",
                220
            ),
            "你来看一下这个我们现在做的官网，但我觉得太丑了"
        );
        assert_eq!(
            clean_goal_text(
                "https://github.com/ginlix-ai/LangAlpha 研究一下，对我们的 ios 版本有什么启发？",
                220
            ),
            "研究一下，对我们的 ios 版本有什么启发？"
        );
        assert_eq!(
            clean_goal_text("https://wenhaochai.com/blogs/swe-pretrain.html", 220),
            "https://wenhaochai.com/blogs/swe-pretrain.html"
        );
        assert_eq!(
            clean_user_text(
                "<task-notification><task-id>abc</task-id><summary>done</summary></task-notification>",
                220
            ),
            ""
        );
        assert_eq!(
            clean_user_text(
                "<timestamp>Saturday, Sep 26</timestamp>\n<user_query>\n你知道这个项目在做什么吗\n</user_query>",
                220
            ),
            "你知道这个项目在做什么吗"
        );
        assert!(is_user_interrupt_text("[Request interrupted by user]"));
        assert_eq!(clean_user_text("[Request interrupted by user]", 220), "");

        // Adversarial / worker / system prompt detection
        let adv = vec![
            mk_ev(
                1,
                EventKind::User,
                "You are an adversarial quantitative research auditor and senior systems security reviewer.",
                false,
            ),
            mk_ev(2, EventKind::Assistant, "Audit findings...", false),
        ];
        let rules = AutoPromptRules::default();
        let r_adv = evaluate_session_triage(
            "codex",
            &adv,
            "You are an adversarial quantitative research auditor and senior systems security reviewer.",
            None,
            false,
            &ExtraSignals::default(),
            &rules,
        );
        assert_eq!(r_adv.session_kind, "subagent");
        assert_eq!(r_adv.verdict_label, "unknown");

        let sys_p = vec![
            mk_ev(
                1,
                EventKind::User,
                "System prompt: run nightly check",
                false,
            ),
            mk_ev(2, EventKind::Assistant, "ok", false),
        ];
        let r_sys = evaluate_session_triage(
            "codex",
            &sys_p,
            "System prompt: run nightly check",
            None,
            false,
            &ExtraSignals::default(),
            &rules,
        );
        assert_eq!(r_sys.session_kind, "automated");
        assert_eq!(r_sys.verdict_label, "unknown");
    }

    #[test]
    fn four_class_rule_verdict_distinguishes_smooth_recovered_failed_and_unknown() {
        // 1. Smooth: approval at end with zero corrections
        let smooth = vec![
            mk_ev(1, EventKind::User, "把按钮颜色改成暖绿色", false),
            mk_ev(2, EventKind::Assistant, "已修改按钮样式", false),
            mk_ev(3, EventKind::User, "完美，搞定了谢谢", false),
        ];
        let rules = AutoPromptRules::default();
        let r1 = evaluate_session_triage(
            "codex",
            &smooth,
            "把按钮颜色改成暖绿色",
            None,
            false,
            &ExtraSignals::default(),
            &rules,
        );
        assert_eq!(r1.verdict_label, "smooth");

        // 2. Recovered: correction followed by approval
        let rec = vec![
            mk_ev(1, EventKind::User, "生成任务汇总表", false),
            mk_ev(2, EventKind::Assistant, "已生成", false),
            mk_ev(3, EventKind::User, "不对，顺序搞反了，重新排", false),
            mk_ev(4, EventKind::Assistant, "已按时间倒序重排", false),
            mk_ev(5, EventKind::User, "可以了，没问题", false),
        ];
        let r2 = evaluate_session_triage(
            "codex",
            &rec,
            "生成任务汇总表",
            None,
            false,
            &ExtraSignals::default(),
            &rules,
        );
        assert_eq!(r2.verdict_label, "recovered");

        // 3. Failed: hard abandon at end
        let fail = vec![
            mk_ev(1, EventKind::User, "重构路由层", false),
            mk_ev(2, EventKind::Assistant, "改好了", false),
            mk_ev(3, EventKind::User, "越改越糟，算了回退吧", false),
        ];
        let r3 = evaluate_session_triage(
            "codex",
            &fail,
            "重构路由层",
            None,
            false,
            &ExtraSignals::default(),
            &rules,
        );
        assert_eq!(r3.verdict_label, "failed");

        // 4. Pure tool/environment error must NOT be falsely blamed as failed -> stays unknown
        let env_err = vec![
            mk_ev(1, EventKind::User, "查询远端接口状态", false),
            mk_ev(2, EventKind::ToolCall, "curl", false),
            mk_ev(
                3,
                EventKind::ToolResult,
                "HTTP 503 Service Unavailable timed out",
                true,
            ),
            mk_ev(4, EventKind::Assistant, "远端返回 503，建议稍后重试", false),
        ];
        let r4 = evaluate_session_triage(
            "codex",
            &env_err,
            "查询远端接口状态",
            None,
            false,
            &ExtraSignals::default(),
            &rules,
        );
        assert_eq!(r4.tool_error_count, 1);
        assert_eq!(r4.agent_error_count, 0);
        assert_eq!(r4.verdict_label, "unknown");
    }
}
