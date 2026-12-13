use super::*;
use serde_json::json;
use std::io::Write;

struct Logs(PathBuf);

impl Logs {
    fn new() -> Self {
        Self(std::env::temp_dir().join(format!("valley-live-{}", core_model::new_id())))
    }

    fn append(&self, file: &str, event: Value) {
        let path = self.0.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .unwrap();
        writeln!(f, "{event}").unwrap();
    }
}

impl Drop for Logs {
    fn drop(&mut self) {
        if self.0.exists() {
            std::fs::remove_dir_all(&self.0).unwrap();
        }
    }
}

const CODEX: &str = ".codex/sessions/2026/12/12/rollout-example.jsonl";

#[test]
fn codex_inflight_commentary_is_not_a_completion() {
    let logs = Logs::new();
    let monitor = LiveMonitor::new(logs.0.clone());
    monitor.poll_once();
    logs.append(CODEX, json!({"type":"session_meta","payload":{"id":"example","cwd":"/work/orchard","source":"vscode"}}));
    logs.append(
        CODEX,
        json!({"type":"event_msg","payload":{"type":"task_started"}}),
    );
    logs.append(CODEX, json!({"type":"response_item","payload":{"type":"function_call","name":"update_plan","arguments":r#"{"plan":[{"status":"completed"},{"status":"in_progress","step":"运行测试"}]}"#}}));
    logs.append(CODEX, json!({"timestamp":now_ms()-9000,"type":"response_item","payload":{"type":"message","role":"assistant","phase":"commentary","content":[{"text":"还在检查"}]}}));
    monitor.poll_once();
    let snapshot = monitor.snapshot();
    assert_eq!(snapshot.working_count, 1);
    let row = &snapshot.sessions[0];
    assert_eq!(row.session_id, "codex:example");
    assert_eq!(row.project_name, "orchard");
    assert_eq!((row.todo_done, row.todo_total), (Some(1), Some(2)));
    assert_eq!(row.notify_seq, 0);
    logs.append(
        CODEX,
        json!({"type":"event_msg","payload":{"type":"exec_approval_request"}}),
    );
    monitor.poll_once();
    let waiting = monitor.snapshot();
    assert_eq!(waiting.needs_input_count, 1);
    let seq = waiting.sessions[0].notify_seq;
    assert!(seq > 0);
    monitor.acknowledge(Some("codex:example"), false);
    logs.append(
        CODEX,
        json!({"type":"event_msg","payload":{"type":"token_count"}}),
    );
    monitor.poll_once();
    let seen = monitor.snapshot();
    assert!(!seen.sessions[0].unread);
    assert_eq!(seen.sessions[0].notify_seq, seq);
    logs.append(
        CODEX,
        json!({"type":"response_item","payload":{"type":"function_call_output","output":"ok"}}),
    );
    monitor.poll_once();
    assert_eq!(monitor.snapshot().working_count, 1);
    logs.append(
        CODEX,
        json!({"timestamp":now_ms()-7000,"type":"event_msg","payload":{"type":"task_complete"}}),
    );
    monitor.poll_once();
    let done = monitor.snapshot();
    assert_eq!(done.done_count, 1);
    assert!(done.sessions[0].notify_seq > seq);
    logs.append(
        CODEX,
        json!({"type":"event_msg","payload":{"type":"task_started"}}),
    );
    monitor.poll_once();
    let again = monitor.snapshot();
    assert_eq!(again.working_count, 1);
    assert_eq!(again.sessions[0].todo_total, None);
    logs.append(
        CODEX,
        json!({"type":"event_msg","payload":{"type":"turn_aborted"}}),
    );
    monitor.poll_once();
    assert_eq!(monitor.snapshot().working_count, 0);
    assert_eq!(monitor.snapshot().done_count, 0);
}

#[test]
fn sessions_are_not_truncated_or_collapsed_by_project() {
    let logs = Logs::new();
    for i in 0..31 {
        logs.append(
            &format!(".claude/projects/repo/{i}.jsonl"),
            json!({"type":"user","cwd":"/work/repo","message":{"role":"user","content":"test"}}),
        );
    }
    let monitor = LiveMonitor::new(logs.0.clone());
    monitor.poll_once();
    assert_eq!(monitor.snapshot().working_count, 31);
}

#[test]
fn real_agent_records_and_bootstrap_are_quiet() {
    let logs = Logs::new();
    logs.append(
        ".gemini/antigravity/brain/a/.system_generated/logs/transcript.jsonl",
        json!({"type":"PLANNER_RESPONSE","status":"DONE","tool_calls":[{"name":"run_command"}]}),
    );
    logs.append(".grok/sessions/repo/b/chat_history.jsonl",json!({"type":"assistant","content":"working","tool_calls":[{"function":{"name":"run_command"}}]}));
    logs.append(
        ".cursor/projects/repo/agent-transcripts/c.jsonl",
        json!({"type":"turn_ended","status":"error"}),
    );
    logs.append(".claude/projects/repo/d.jsonl",json!({"type":"assistant","message":{"content":[{"type":"text","text":"still working"}],"stop_reason":null}}));
    logs.append(".claude/projects/repo/e.jsonl",json!({"type":"assistant","message":{"content":[{"type":"text","text":"done"}],"stop_reason":"end_turn"}}));
    logs.append(
        CODEX,
        json!({"type":"session_meta","payload":{"id":"hidden","source":{"subagent":"review"}}}),
    );
    logs.append(
        CODEX,
        json!({"type":"event_msg","payload":{"type":"user_message","message":"internal"}}),
    );
    let monitor = LiveMonitor::new(logs.0.clone());
    monitor.poll_once();
    let snap = monitor.snapshot();
    let mut agents = snap
        .sessions
        .iter()
        .filter(|s| s.status == LiveStatus::Working)
        .map(|s| s.agent_id.as_str())
        .collect::<Vec<_>>();
    agents.sort();
    assert_eq!(agents, ["antigravity", "claude_code", "grok"]);
    assert!(snap.sessions.iter().all(|s| s.notify_seq == 0 && !s.unread));
    assert_eq!(snap.sessions.len(), 5);
}

#[test]
fn late_metadata_cannot_rearm_an_acknowledged_completion() {
    let logs = Logs::new();
    let monitor = LiveMonitor::new(logs.0.clone());
    monitor.poll_once();
    let path = ".claude/projects/repo/later.jsonl";
    logs.append(path,json!({"timestamp":now_ms()-9000,"type":"assistant","message":{"stop_reason":"end_turn","content":[]}}));
    monitor.poll_once();
    assert_eq!(monitor.snapshot().done_count, 1);
    monitor.acknowledge(None, true);
    logs.append(path, json!({"type":"ai-title","aiTitle":"Rename later"}));
    monitor.poll_once();
    let snap = monitor.snapshot();
    assert_eq!(snap.done_count, 0);
    assert_eq!(snap.sessions[0].notify_seq, 1);
    assert_eq!(snap.sessions[0].detail.as_deref(), Some("Rename later"));
}

#[test]
fn hook_notification_is_not_a_second_request_or_an_idle_reminder() {
    let logs = Logs::new();
    let monitor = LiveMonitor::new(logs.0.clone());
    let notify = |kind: &str| {
        monitor.ingest_hook_event(LiveHookEventInput {
            event: "Notification".into(),
            payload: json!({"session_id":"p","notification_type":kind}),
        })
    };
    assert!(notify("idle_prompt").sessions.is_empty());
    assert_eq!(notify("permission_prompt").needs_input_count, 1);
    monitor.acknowledge(None, true);
    let repeat = notify("permission_prompt");
    assert_eq!(repeat.needs_input_count, 1);
    assert!(!repeat.sessions[0].unread);
    assert_eq!(repeat.sessions[0].notify_seq, 1);
}

#[test]
fn quiet_window_cancels_on_resume_and_silence_never_becomes_done() {
    let logs = Logs::new();
    let monitor = LiveMonitor::new(logs.0.clone());
    monitor.poll_once();
    logs.append(
        CODEX,
        json!({"type":"event_msg","payload":{"type":"task_complete"}}),
    );
    monitor.poll_once();
    assert_eq!(monitor.snapshot().done_count, 0);
    logs.append(
        CODEX,
        json!({"type":"event_msg","payload":{"type":"task_started"}}),
    );
    monitor.poll_once();
    {
        let mut guard = monitor.inner.lock().unwrap();
        settle_timers_and_prune(&mut guard, now_ms() + WORKING_STALE_MS + 2);
    }
    let snap = monitor.snapshot();
    assert_eq!(snap.done_count, 0);
    assert_eq!(snap.sessions[0].status, LiveStatus::Idle);
    assert_eq!(snap.sessions[0].notify_seq, 0);
}

#[test]
fn a_turn_keeps_when_you_asked_after_it_finishes() {
    let logs = Logs::new();
    let monitor = LiveMonitor::new(logs.0.clone());
    monitor.poll_once();
    let asked = now_ms() - 95_000;
    logs.append(
        CODEX,
        json!({"type":"session_meta","payload":{"id":"example","cwd":"/work/orchard"}}),
    );
    logs.append(
        CODEX,
        json!({"timestamp":asked-800,"type":"event_msg","payload":{"type":"task_started"}}),
    );
    logs.append(CODEX, json!({"timestamp":asked,"type":"event_msg","payload":{"type":"user_message","message":"把首页的手机版改好"}}));
    monitor.poll_once();
    assert_eq!(monitor.snapshot().sessions[0].turn_started_ms, asked);
    let finished = now_ms() - 7_000;
    logs.append(
        CODEX,
        json!({"timestamp":finished,"type":"event_msg","payload":{"type":"task_complete"}}),
    );
    monitor.poll_once();
    let done = monitor.snapshot();
    assert_eq!(done.done_count, 1);
    let row = &done.sessions[0];
    assert_eq!((row.turn_started_ms, row.updated_at_ms), (asked, finished));
    let hooked = monitor.ingest_hook_event(LiveHookEventInput {
        event: "UserPromptSubmit".into(),
        payload: json!({"session_id":"p","prompt":"再看一下"}),
    });
    let p = hooked
        .sessions
        .iter()
        .find(|s| s.session_id == "claude:p")
        .unwrap();
    assert!(p.turn_started_ms > 0);
    assert_eq!(p.turn_started_ms, p.updated_at_ms);
}
