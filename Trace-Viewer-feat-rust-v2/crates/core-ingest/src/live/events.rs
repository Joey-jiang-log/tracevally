use core_model::{is_user_interrupt_text, AgentKind, AutoPromptRules};
use serde_json::Value;

use super::{brief, Observation, Progress, State};
use crate::parsers::{extract_text_from_content, parse_ts_ms};
use crate::{clean_goal_text, is_automated_prompt};

fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

/// Antigravity stores every tool argument JSON-encoded and cuts long ones off mid-string.
fn unquote(raw: &str) -> String {
    let raw = raw.trim();
    serde_json::from_str::<String>(raw).unwrap_or_else(|_| match raw.strip_prefix('"') {
        // Cut off: keep the first line, which is all a label shows.
        Some(rest) => rest
            .split("\\n")
            .next()
            .unwrap_or_default()
            .replace("\\\"", "\""),
        None => raw.to_string(),
    })
}

#[derive(Clone)]
pub(super) struct Run {
    pub row: Observation,
    pub excluded: bool,
    /// The row before a slash-command line, kept until the next message. A local command such as
    /// `/effort max` is answered by its own output line, not by the model, so it is undone then.
    before_command: Option<Box<Observation>>,
}

impl Run {
    pub fn new(agent: &AgentKind, id: &str) -> Self {
        Self {
            row: Observation::new(agent, id),
            excluded: false,
            before_command: None,
        }
    }

    pub fn apply(&mut self, v: &Value, modified: i64) {
        if self.excluded || v["isSidechain"] == true {
            return;
        }
        let t = parse_ts_ms(
            v.get("timestamp")
                .or(v.get("created_at"))
                .or(v.get("createdAt")),
        );
        let t = if t > 0 { t } else { modified };
        let kind = text(&v["type"]);
        let s = &mut self.row;
        s.directory(text(&v["cwd"]));
        if let Some(id) = v["sessionId"].as_str().filter(|_| s.agent == "claude_code") {
            s.id = format!("claude:{id}");
        }
        if kind == "session_meta" && s.agent == "codex" {
            let p = &v["payload"];
            self.excluded = p["source"]["subagent"] != Value::Null
                || matches!(text(&p["thread_source"]), "guardian_review" | "subagent");
            if let Some(id) = p["id"].as_str().or_else(|| p["session_id"].as_str()) {
                s.id = format!("codex:{id}");
            }
            s.directory(text(&p["cwd"]));
            return;
        }
        match kind {
            "turn_context" => s.directory(text(&v["payload"]["cwd"])),
            "event_msg" | "response_item" => s.event(&v["payload"], t),
            "ai-title" | "custom-title" => {
                s.title = brief(v["customTitle"].as_str().unwrap_or(text(&v["aiTitle"])));
            }
            "system" if v["subtype"] == "turn_duration" => s.mark(State::Done, t, "已结束"),
            "system" if v["subtype"] == "api_error" => s.mark(State::Working, t, "正在重试"),
            "USER_INPUT" => s.user(text(&v["content"]), t),
            "PLANNER_RESPONSE" => {
                if v["status"] == "ERROR" {
                    s.mark(State::Stopped, t, "出错了");
                } else if !s.tools(v, t) {
                    if v["status"] == "DONE" && !text(&v["content"]).is_empty() {
                        s.mark(State::Done, t, "已给出答复");
                    } else {
                        s.mark(State::Working, t, "正在生成答复");
                    }
                }
            }
            "GENERIC" if v["status"] == "RUNNING" => s.mark(State::Working, t, "正在执行工具"),
            "user" | "assistant" | "model" | "message" | "" => {
                let before_command = self.before_command.take();
                let m = v.get("message").unwrap_or(v);
                let role = m["role"].as_str().or(v["role"].as_str()).unwrap_or(kind);
                let parts = m["content"]
                    .as_array()
                    .map(Vec::as_slice)
                    .unwrap_or_default();
                match role {
                    "user" if parts.iter().any(|c| c["type"] == "tool_result") => s.result(t),
                    "user" if v["isMeta"] != true && v.get("synthetic_reason").is_none() => {
                        let raw = extract_text_from_content(&m["content"]);
                        if raw.contains("<local-command-stdout>")
                            || raw.contains("<local-command-stderr>")
                        {
                            if let Some(row) = before_command {
                                *s = *row;
                            }
                        } else {
                            if raw.contains("<command-name>") {
                                self.before_command = Some(Box::new(s.clone()));
                            }
                            s.user(&raw, t);
                        }
                    }
                    "assistant" if v["isApiErrorMessage"] == true => {
                        s.mark(State::Stopped, t, "出错了")
                    }
                    "assistant" | "model" if !s.tools(m, t) => match text(&m["stop_reason"]) {
                        "end_turn" | "stop_sequence" => s.mark(State::Done, t, "已给出答复"),
                        "max_tokens" | "refusal" => s.mark(State::Stopped, t, "被中断了"),
                        _ if matches!(s.agent, "grok" | "antigravity")
                            && (!text(&m["content"]).is_empty()
                                || !text(&m["text"]).is_empty()) =>
                        {
                            s.mark(State::Done, t, "已给出答复");
                        }
                        _ => s.mark(State::Working, t, "正在生成答复"),
                    },
                    _ => {}
                }
            }
            _ => s.event(v, t),
        }
    }
}

impl Observation {
    /// Use the same tool vocabulary and progress rules for explicit Claude
    /// lifecycle events as for observations from its JSONL transcript.
    pub fn claude_hook(event: &str, p: &Value, t: i64) -> Option<Self> {
        let id = p["session_id"]
            .as_str()?
            .trim()
            .trim_start_matches("claude:");
        if id.is_empty() {
            return None;
        }
        let mut s = Self::new(&AgentKind::ClaudeCode, id);
        s.directory(text(&p["cwd"]));
        match event {
            "UserPromptSubmit" => {
                s.turns = 1;
                s.turn_started_ms = t;
                s.mark(State::Working, t, "已收到任务");
            }
            "PreToolUse" => s.tool(p, t),
            "PostToolUse" => s.result(t),
            "PostToolUseFailure" => s.mark(State::Working, t, "工具执行出错"),
            "PermissionRequest" => {
                s.mark(State::Waiting, t, "需要你授权");
                s.tool = p["tool_name"].as_str().map(brief);
            }
            "Notification" => match text(&p["notification_type"]) {
                "permission_prompt" => s.mark(State::Waiting, t, "需要你授权"),
                "elicitation_dialog" => s.mark(State::Waiting, t, "需要你回答问题"),
                _ => return None,
            },
            "Stop" => s.mark(State::Done, t, "已结束"),
            "SessionEnd" => s.mark(State::Quiet, t, "会话已结束"),
            _ => return None,
        }
        Some(s)
    }

    fn user(&mut self, raw: &str, t: i64) {
        if is_user_interrupt_text(raw) {
            self.mark(State::Stopped, t, "已中断");
            return;
        }
        if is_automated_prompt(raw) || AutoPromptRules::default().is_injected_user_text(raw) {
            // Not your request, but a notice that wakes a finished session starts a new run.
            if !matches!(self.state, State::Working | State::Waiting) {
                self.turn_started_ms = t;
            }
            return;
        }
        let goal = clean_goal_text(raw, 140);
        if goal.is_empty() {
            return;
        }
        self.turns = self.turns.saturating_add(1);
        self.turn_started_ms = t;
        self.title = brief(&goal);
        self.progress = None;
        self.mark(State::Working, t, "已收到任务");
    }

    fn event(&mut self, p: &Value, t: i64) {
        match text(&p["type"]) {
            "task_started" | "turn_started" => {
                self.progress = None;
                self.steps = 0;
                self.turn_started_ms = t;
                self.mark(State::Working, t, "开始处理");
            }
            "user_message" => self.user(text(&p["message"]), t),
            "message" if p["role"] == "user" => {
                if let Some(items) = p["content"].as_array() {
                    if let Some(raw) = items.iter().rev().find_map(|c| c["text"].as_str()) {
                        self.user(raw, t);
                    }
                } else {
                    self.user(text(&p["content"]), t);
                }
            }
            "agent_message" | "message"
                if p["type"] == "agent_message" || p["role"] == "assistant" =>
            {
                if p["phase"] == "final_answer" {
                    self.mark(State::Done, t, "已给出答复");
                } else {
                    self.mark(State::Working, t, "正在整理答复");
                }
            }
            "function_call" | "custom_tool_call" | "tool_use" | "tool_call" => self.tool(p, t),
            "function_call_output"
            | "function_response"
            | "custom_tool_call_output"
            | "tool_result"
            | "permission_response" => self.result(t),
            "reasoning" | "agent_reasoning" => self.mark(State::Working, t, "正在思考"),
            "exec_approval_request"
            | "apply_patch_approval_request"
            | "request_permissions"
            | "permission_request"
            | "approval_request" => self.mark(State::Waiting, t, "需要你授权"),
            "request_user_input"
            | "request_user_input_async"
            | "user_input_requested"
            | "elicitation_request" => self.mark(State::Waiting, t, "需要你回答问题"),
            "turn_aborted" | "turn_cancelled" | "task_failed" | "turn_failed" => {
                self.mark(State::Stopped, t, "已中断")
            }
            "task_complete" | "turn_complete" | "turn_ended" => match text(&p["status"]) {
                "error" | "failed" | "cancelled" | "aborted" | "interrupted" => {
                    self.mark(State::Stopped, t, "没有完成")
                }
                "completed" | "success" | "succeeded" | "" => self.mark(State::Done, t, "已结束"),
                _ => self.mark(State::Quiet, t, "没有明确结果"),
            },
            _ => {}
        }
    }

    fn result(&mut self, t: i64) {
        self.state = State::Working;
        self.updated_ms = t;
        if self.activity.is_empty() {
            self.activity = "继续处理".into();
        }
    }

    fn tools(&mut self, m: &Value, t: i64) -> bool {
        let Some(calls) = m["tool_calls"]
            .as_array()
            .or_else(|| m["content"].as_array())
        else {
            return false;
        };
        let mut found = false;
        for c in calls {
            if c["type"] == "tool_use" || c["name"].is_string() || c["function"].is_object() {
                self.tool(c.get("function").unwrap_or(c), t);
                found = true;
                if self.state == State::Waiting {
                    break;
                }
            }
        }
        found
    }

    fn tool(&mut self, call: &Value, t: i64) {
        let name = call["name"]
            .as_str()
            .unwrap_or_else(|| text(&call["tool_name"]));
        self.steps = self.steps.saturating_add(1);

        let raw_args = call
            .get("arguments")
            .or(call.get("tool_input"))
            .or(call.get("args"))
            .unwrap_or(&call["input"]);
        let parsed_args;
        let data = if let Some(raw) = raw_args.as_str() {
            parsed_args = serde_json::from_str::<Value>(raw).ok();
            parsed_args.as_ref().unwrap_or(&Value::Null)
        } else {
            raw_args
        };

        let encoded = self.agent == "antigravity";
        let pick_str = |keys: &[&str]| -> Option<String> {
            for k in keys {
                if let Some(s) = data.get(*k).and_then(|v| v.as_str()) {
                    let t = if encoded { unquote(s) } else { s.to_string() };
                    if !t.trim().is_empty() {
                        return Some(t.trim().to_string());
                    }
                }
            }
            None
        };
        let short_file = |raw: &str| -> String {
            let trimmed = raw
                .trim()
                .trim_matches('"')
                .trim_matches('\'')
                .trim_end_matches('/');
            std::path::Path::new(trimmed)
                .file_name()
                .and_then(|s| s.to_str())
                .filter(|s| !s.is_empty())
                .unwrap_or(trimmed)
                .to_string()
        };

        let (phase, activity): (&'static str, String) = match name {
            "AskUserQuestion"
            | "ask_user_question"
            | "request_user_input"
            | "request_user_input_async"
            | "ask_question"
            | "question" => {
                self.phase = "waiting";
                self.mark(State::Waiting, t, "需要你回答问题");
                return;
            }
            "ExitPlanMode" | "request_permissions" | "request_approval" => {
                self.phase = "waiting";
                self.mark(State::Waiting, t, "需要你确认方案");
                return;
            }
            "update_plan" | "TodoWrite" | "update_steps" => {
                if let Some(plan) = data["plan"]
                    .as_array()
                    .or_else(|| data["todos"].as_array())
                    .or_else(|| data["steps"].as_array())
                {
                    self.progress = (!plan.is_empty()).then(|| Progress {
                        completed: plan
                            .iter()
                            .filter(|step| {
                                matches!(step["status"].as_str(), Some("completed" | "done"))
                            })
                            .count() as u32,
                        total: plan.len() as u32,
                        step: plan
                            .iter()
                            .find(|s| s["status"] == "in_progress")
                            .and_then(|s| {
                                s["step"]
                                    .as_str()
                                    .or(s["activeForm"].as_str())
                                    .or(s["content"].as_str())
                            })
                            .map(brief)
                            .unwrap_or_default(),
                    });
                }
                let step_hint = self
                    .progress
                    .as_ref()
                    .map(|p| p.step.clone())
                    .filter(|s| !s.is_empty());
                (
                    self.phase,
                    step_hint.unwrap_or_else(|| "更新任务计划".into()),
                )
            }
            "exec_command" | "exec" | "Bash" | "shell" | "run_command" => {
                let cmd = pick_str(&["command", "CommandLine", "cmd", "toolSummary"])
                    .map(|c| brief(&c))
                    .map(|c| {
                        let first_line = c.lines().next().unwrap_or(&c);
                        crate::triage::truncate_chars(first_line, 34)
                    });
                (
                    "testing",
                    cmd.map(|c| format!("跑 {c}"))
                        .unwrap_or_else(|| "执行终端命令".into()),
                )
            }
            "Edit"
            | "Write"
            | "MultiEdit"
            | "apply_patch"
            | "write_to_file"
            | "edit_file"
            | "write_file"
            | "replace_file_content" => {
                let file_opt = pick_str(&["file_path", "Path", "TargetFile", "path"]);
                if let Some(ref f) = file_opt {
                    self.record_edited_file(f);
                }
                (
                    "editing",
                    file_opt
                        .map(|f| format!("改 {}", short_file(&f)))
                        .unwrap_or_else(|| "修改代码文件".into()),
                )
            }
            "Read" | "view_file" | "read_file" => {
                let file_opt = pick_str(&["file_path", "Path", "AbsolutePath", "path"]);
                (
                    "reading",
                    file_opt
                        .map(|f| format!("读 {}", short_file(&f)))
                        .unwrap_or_else(|| "阅读代码".into()),
                )
            }
            "Grep" | "Glob" | "search" | "grep_search" | "find_by_name" | "search_web" => {
                let q = pick_str(&["pattern", "Query", "query", "Pattern"])
                    .map(|s| crate::triage::truncate_chars(&brief(&s), 26));
                (
                    "reading",
                    q.map(|s| format!("搜 {s}"))
                        .unwrap_or_else(|| "检索代码".into()),
                )
            }
            other if other.contains("browser_") || other.contains("playwright") => {
                let label = if other.contains("screenshot") {
                    "浏览器截图验收"
                } else if other.contains("navigate") {
                    "浏览器打开页面"
                } else {
                    "浏览器自动化检查"
                };
                ("testing", label.into())
            }
            other if !other.is_empty() => (self.phase, format!("调用 {}", brief(other))),
            _ => (self.phase, "执行工具".into()),
        };

        self.phase = phase;
        self.push_action(activity.clone());
        self.mark(State::Working, t, activity);
        if !name.is_empty() {
            self.tool = Some(brief(name));
        }
    }
}
