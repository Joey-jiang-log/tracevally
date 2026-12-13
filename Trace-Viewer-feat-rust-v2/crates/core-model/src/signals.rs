use serde::{Deserialize, Serialize};

/// Single canonical keyword list for rough (pre-LLM) user correction detection.
/// Shared across `core-ingest`, `core-store`, and `core-miner` — never duplicate!
/// Intentionally omits high-false-positive words like `"重新"` (which hits "重新设计"/"重新打开").
pub const CORRECTION_SIGNALS: &[&str] = &[
    "不对",
    "错了",
    "改错了",
    "搞反了",
    "太丑",
    "别这样",
    "不是这个",
    "不是让你",
    "我说的不是",
    "没按要求",
    "超范围了",
    "不要动",
    "不要新开",
    "记住了",
    "还是不行",
    "依然不行",
    "依然报错",
    "还是报错",
    "依然失败",
    "没生效",
    "回退",
    "漏了",
    "漏掉了",
    "不要一上来",
    "有问题啊",
    "显示是错误",
    "全清掉",
    "重做",
    "打断",
    "wrong",
    "incorrect",
    "still failing",
    "still broken",
    "revert",
    "roll back",
    "don't do",
    "not what i asked",
    "try again",
    "doesn't work",
    "didn't work",
    "didn't fix",
];

pub fn is_correction_text(text: &str) -> bool {
    let lower = text.to_lowercase();
    if lower.chars().count() < 2 {
        return false;
    }
    CORRECTION_SIGNALS.iter().any(|kw| lower.contains(kw))
}

pub fn is_user_interrupt_text(raw: &str) -> bool {
    let lower = raw.trim().to_lowercase();
    lower.contains("[request interrupted by user")
        || lower.contains("<turn_aborted>")
        || lower.contains("the user interrupted the previous turn")
        || lower.contains("user aborted request")
        || lower.contains("operation cancelled by user")
        || lower.contains("request aborted by user")
        || (lower.contains("<user_action>") && lower.contains("was interrupted"))
}

/// Configurable data-driven prompt classification rules persisted in `meta.auto_prompt_rules_json`.
/// Keeps personal/scheduled/injected prompt prefixes editable as data rather than hardcoded logic.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AutoPromptRules {
    /// Non-human user-role messages still stored for trace inspection (`user_origin = "injected"`),
    /// but excluded from all human turn/presence/correction stats (SPEC §3.2, D3).
    #[serde(default = "default_injected_prefixes")]
    pub injected_prefixes: Vec<String>,
    /// Codex `<= 2` turn scheduled prompt prefixes -> `session_kind = "automated"`, `auto_kind = "scheduled"` (SPEC §3.3, D6).
    #[serde(default = "default_codex_scheduled_prefixes")]
    pub codex_scheduled_prefixes: Vec<String>,
    /// Automated session prefixes for any agent -> `session_kind = "automated"`.
    #[serde(default = "default_automated_prefixes")]
    pub automated_prefixes: Vec<String>,
    /// Subagent/auditor prompt prefixes (any turn count) -> `session_kind = "subagent"`.
    #[serde(default = "default_subagent_always_prefixes")]
    pub subagent_always_prefixes: Vec<String>,
    /// Short-lived (`<= 3` turn) spawned subagent/reviewer prefixes -> `session_kind = "subagent"`.
    #[serde(default = "default_subagent_short_prefixes")]
    pub subagent_short_prefixes: Vec<String>,
}

fn default_injected_prefixes() -> Vec<String> {
    vec![
        "<artifact-content-authored-by-others".into(),
        "【来自".into(),
        "This session is being continued".into(),
    ]
}

fn default_codex_scheduled_prefixes() -> Vec<String> {
    vec![
        "Please follow the instructions in /".into(),
        "请严格按照 /".into(),
    ]
}

fn default_automated_prefixes() -> Vec<String> {
    vec![
        "system prompt".into(),
        "[system prompt]".into(),
        "<system_prompt>".into(),
        "reply with only the word ok".into(),
        "[scheduled]".into(),
        "[cron]".into(),
        "[heartbeat]".into(),
        "[automated]".into(),
        "<scheduled-task>".into(),
        "每日定时".into(),
        "定时巡检".into(),
        "定时汇总".into(),
        "无人值守".into(),
    ]
}

fn default_subagent_always_prefixes() -> Vec<String> {
    vec!["you are an adversarial".into()]
}

fn default_subagent_short_prefixes() -> Vec<String> {
    vec![
        "you are a ".into(),
        "you are an ".into(),
        "you are the ".into(),
        "you are running a ".into(),
        "you are auditing ".into(),
        "you are doing a ".into(),
        "you are reviewing ".into(),
        "you are evaluating ".into(),
        "perform an independent read-only".into(),
        "confirmation read of ".into(),
        "final narrow re-read".into(),
        "narrow re-read of ".into(),
        "review the current code changes".into(),
        "review round ".into(),
        "请你作为独立代码审查者".into(),
    ]
}

impl Default for AutoPromptRules {
    fn default() -> Self {
        Self {
            injected_prefixes: default_injected_prefixes(),
            codex_scheduled_prefixes: default_codex_scheduled_prefixes(),
            automated_prefixes: default_automated_prefixes(),
            subagent_always_prefixes: default_subagent_always_prefixes(),
            subagent_short_prefixes: default_subagent_short_prefixes(),
        }
    }
}

impl AutoPromptRules {
    pub fn from_json_or_default(raw: Option<&str>) -> Self {
        raw.and_then(|s| serde_json::from_str::<Self>(s).ok())
            .unwrap_or_default()
    }

    pub fn is_injected_user_text(&self, raw: &str) -> bool {
        let trimmed = raw.trim_start();
        if trimmed.is_empty() {
            return false;
        }
        let lower = trimmed.to_lowercase();
        self.injected_prefixes.iter().any(|p| {
            let pl = p.trim().to_lowercase();
            !pl.is_empty() && lower.starts_with(&pl)
        })
    }

    pub fn is_codex_scheduled_prompt(&self, raw: &str) -> bool {
        let trimmed = raw.trim_start();
        if trimmed.is_empty() {
            return false;
        }
        let lower = trimmed.to_lowercase();
        self.codex_scheduled_prefixes.iter().any(|p| {
            let pl = p.trim().to_lowercase();
            !pl.is_empty() && lower.starts_with(&pl)
        })
    }

    /// Classify whether a session's opening prompt belongs to an automated or subagent worker.
    /// Returns `Some((session_kind, auto_kind))`.
    pub fn classify_prompt_session(
        &self,
        agent_id: &str,
        raw: &str,
        turns: i64,
    ) -> Option<(&'static str, &'static str)> {
        let trimmed = raw
            .trim()
            .trim_start_matches(['#', '>', '"', '\'', ' '])
            .trim();
        let lower = trimmed.to_lowercase();
        if lower.is_empty() {
            return None;
        }

        if agent_id == "codex" && turns <= 2 && self.is_codex_scheduled_prompt(trimmed) {
            return Some(("automated", "scheduled"));
        }

        for p in &self.automated_prefixes {
            let pl = p.trim().to_lowercase();
            if pl.is_empty() {
                continue;
            }
            if lower.starts_with(&pl)
                || (pl.contains("daily-") && lower.contains(&pl))
                || (pl.contains("定时") && trimmed.contains(p.trim()))
                || (pl.contains("无人值守") && trimmed.contains(p.trim()))
            {
                let ak = if pl.contains("scheduled")
                    || pl.contains("cron")
                    || pl.contains("heartbeat")
                    || pl.contains("daily-")
                    || pl.contains("定时")
                    || pl.contains("无人值守")
                {
                    "scheduled"
                } else {
                    "other"
                };
                return Some(("automated", ak));
            }
        }

        for p in &self.subagent_always_prefixes {
            let pl = p.trim().to_lowercase();
            if !pl.is_empty() && lower.starts_with(&pl) {
                return Some(("subagent", "subagent"));
            }
        }

        if turns <= 3 {
            for p in &self.subagent_short_prefixes {
                let pl = p.trim().to_lowercase();
                if !pl.is_empty() && lower.starts_with(&pl) {
                    return Some(("subagent", "subagent"));
                }
            }
        }

        None
    }
}

pub fn is_tmp_workspace_dir(dir: &str) -> bool {
    let d = dir.trim();
    d.starts_with("/private/tmp/") || d.starts_with("/tmp/")
}
