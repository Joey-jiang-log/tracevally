use super::*;
use core_model::{new_id, now_ms};
use rusqlite::Connection;
use std::fs;
use std::io::Write;

struct Home(PathBuf);

impl Home {
    fn new() -> Self {
        Self(std::env::temp_dir().join(format!("valley-inputs-{}", new_id())))
    }

    fn file(&self, relative: &str) -> PathBuf {
        let path = self.0.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        path
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn codex_keeps_identity_and_title_across_large_lines_partial_writes_and_rotation() {
    let home = Home::new();
    let mut source = LiveSources::default();
    let file = home.file(".codex/sessions/year/month/day/rollout-1.jsonl");
    let index = home.file(".codex/session_index.jsonl");
    fs::write(
        &index,
        concat!(
            r#"{"id":"a","thread_name":"Old"}"#,
            "\n",
            r#"{"id":"a","thread_name":"Review for a@example.org"}"#,
            "\n"
        ),
    )
    .unwrap();
    let mut out = fs::File::create(&file).unwrap();
    out.write_all(
        br#"{"type":"session_meta","payload":{"id":"a","cwd":"/work/repo"}}
"#,
    )
    .unwrap();
    writeln!(
        out,
        "{{\"type\":\"world_state\",\"blob\":\"{}\"}}",
        "x".repeat(512 * 1024)
    )
    .unwrap();
    out.write_all(
        br#"{"type":"event_msg","payload":{"type":"task_started"}}
{"type":"event_msg","payload":{"type":"task_com"#,
    )
    .unwrap();
    let (rows, errors) = source.read(&home.0, now_ms());
    assert!(errors.is_empty());
    let row = &rows["codex:a"];
    assert_eq!(row.state, State::Working);
    assert_eq!(row.title, "Review for <EMAIL>");
    out.write_all(b"plete\"}}\n").unwrap();
    let (rows, _) = source.read(&home.0, now_ms());
    assert_eq!(rows["codex:a"].state, State::Done);
    fs::write(
        &file,
        r#"{"type":"event_msg","payload":{"type":"user_message","message":"fresh"}}"#,
    )
    .unwrap();
    let (rows, _) = source.read(&home.0, now_ms());
    assert_eq!(rows.len(), 1);
    assert_eq!(rows["codex:rollout-1"].title, "fresh");
}

#[test]
fn claude_wait_without_a_transcript_is_visible_and_idle_does_not_confirm_completion() {
    let home = Home::new();
    let mut sources = LiveSources::default();
    let file = home.file(".claude/sessions/12.json");
    let t = now_ms();
    fs::write(&file,serde_json::json!({"status":"waiting","sessionId":"one","statusUpdatedAt":t,"cwd":"/work/repo"}).to_string()).unwrap();
    let (rows, _) = sources.read(&home.0, t);
    assert_eq!(rows["claude:one"].state, State::Waiting);
    fs::write(
        file,
        serde_json::json!({"status":"idle","sessionId":"one","statusUpdatedAt":t+1000}).to_string(),
    )
    .unwrap();
    let (rows, _) = sources.read(&home.0, t + 1000);
    assert_eq!(rows["claude:one"].state, State::Quiet);
}

#[test]
fn opencode_native_state_is_read_only_and_archived_sessions_are_excluded() {
    let home = Home::new();
    let mut sources = LiveSources::default();
    let path = home.file(".local/share/opencode/opencode.db");
    let db = Connection::open(&path).unwrap();
    let t = now_ms();
    db.execute_batch("CREATE TABLE session_v2 (id TEXT,title TEXT,directory TEXT,time_busy INTEGER,time_idle INTEGER,idle_outcome TEXT,time_updated INTEGER,parent_id TEXT,time_archived INTEGER)").unwrap();
    db.execute("INSERT INTO session_v2 VALUES ('s','A task','/work/repo',?1,NULL,NULL,?1,NULL,NULL),('x','Archive','/work/repo',?1,NULL,NULL,?1,NULL,?1)",[t]).unwrap();
    let (rows, errors) = sources.read(&home.0, t);
    assert!(errors.is_empty());
    assert_eq!(rows.len(), 1);
    assert_eq!(rows["opencode:s"].state, State::Working);
    db.execute(
        "UPDATE session_v2 SET time_idle=?1, idle_outcome='succeeded'",
        [t + 1000],
    )
    .unwrap();
    let (rows, _) = sources.read(&home.0, t + 1000);
    assert_eq!(rows["opencode:s"].state, State::Done);
    db.execute("DROP TABLE session_v2", []).unwrap();
    assert!(sources.read(&home.0, t + 1000).1.contains("opencode"));
}

#[test]
fn a_turn_started_in_the_unread_middle_of_a_large_log_is_not_reported() {
    let home = Home::new();
    let mut source = LiveSources::default();
    let file = home.file(".codex/sessions/year/month/day/rollout-2.jsonl");
    let mut out = fs::File::create(&file).unwrap();
    let first = now_ms() - 600_000;
    writeln!(
        out,
        r#"{{"type":"session_meta","payload":{{"id":"b","cwd":"/work/repo"}}}}"#
    )
    .unwrap();
    writeln!(
        out,
        r#"{{"timestamp":{first},"type":"event_msg","payload":{{"type":"user_message","message":"first ask"}}}}"#
    )
    .unwrap();
    writeln!(
        out,
        "{{\"type\":\"world_state\",\"blob\":\"{}\"}}",
        "x".repeat(512 * 1024)
    )
    .unwrap();
    writeln!(
        out,
        r#"{{"type":"event_msg","payload":{{"type":"token_count"}}}}"#
    )
    .unwrap();
    let (rows, _) = source.read(&home.0, now_ms());
    assert_eq!(rows["codex:b"].turn_started_ms, 0);
    let second = now_ms() - 30_000;
    writeln!(
        out,
        r#"{{"timestamp":{second},"type":"event_msg","payload":{{"type":"user_message","message":"second ask"}}}}"#
    )
    .unwrap();
    let (rows, _) = source.read(&home.0, now_ms());
    assert_eq!(rows["codex:b"].turn_started_ms, second);
}

#[test]
fn claude_status_file_keeps_the_turn_start_its_transcript_saw() {
    let home = Home::new();
    let mut sources = LiveSources::default();
    let asked = now_ms() - 120_000;
    let ask = serde_json::json!({"type":"user","sessionId":"one","timestamp":asked,"cwd":"/work/repo","message":{"role":"user","content":"把首页改好"}});
    fs::write(
        home.file(".claude/projects/repo/one.jsonl"),
        format!("{ask}\n"),
    )
    .unwrap();
    let idle = serde_json::json!({"status":"idle","sessionId":"one","statusUpdatedAt":now_ms()});
    fs::write(home.file(".claude/sessions/12.json"), idle.to_string()).unwrap();
    let (rows, _) = sources.read(&home.0, now_ms());
    assert_eq!(rows["claude:one"].state, State::Quiet);
    assert_eq!(rows["claude:one"].turn_started_ms, asked);
}

#[test]
fn a_local_slash_command_is_not_a_new_request_but_a_prompt_command_is() {
    let home = Home::new();
    let mut sources = LiveSources::default();
    let path = home.file(".claude/projects/repo/one.jsonl");
    let line = |t: i64, extra: serde_json::Value| {
        let mut v = serde_json::json!({"sessionId":"one","timestamp":t,"cwd":"/work/repo"});
        v.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        format!("{v}\n")
    };
    let user = |t: i64, text: &str| {
        line(
            t,
            serde_json::json!({"type":"user","message":{"role":"user","content":text}}),
        )
    };
    let (asked, answered, typed_cmd) = (now_ms() - 300_000, now_ms() - 200_000, now_ms() - 60_000);
    let mut log = user(asked, "把首页改好");
    log += &line(
        answered,
        serde_json::json!({"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"改好了"}],"stop_reason":"end_turn"}}),
    );
    log += &line(
        typed_cmd,
        serde_json::json!({"type":"user","isMeta":true,"message":{"role":"user","content":"<local-command-caveat>Caveat: run locally.</local-command-caveat>"}}),
    );
    log += &user(typed_cmd, "<command-name>/effort</command-name>\n<command-message>effort</command-message>\n<command-args>max</command-args>");
    // Claude often writes bookkeeping records between a command and its output.
    log += &line(
        typed_cmd,
        serde_json::json!({"type":"file-history-snapshot"}),
    );
    log += &line(typed_cmd, serde_json::json!({"type":"last-prompt"}));
    log += &user(
        typed_cmd,
        "<local-command-stdout>Set effort level to max</local-command-stdout>",
    );
    fs::write(&path, &log).unwrap();
    let (rows, _) = sources.read(&home.0, now_ms());
    let row = &rows["claude:one"];
    assert_eq!(
        (row.state, row.turn_started_ms, row.updated_ms),
        (State::Done, asked, answered)
    );
    assert_eq!(row.title, "把首页改好");

    let review = now_ms() - 30_000;
    log += &user(review, "<command-message>review</command-message>\n<command-name>/review</command-name>\n<command-args>12</command-args>");
    log += &line(
        review,
        serde_json::json!({"type":"user","isMeta":true,"message":{"role":"user","content":[{"type":"text","text":"Review pull request 12."}]}}),
    );
    log += &line(
        review + 5_000,
        serde_json::json!({"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"Reading the diff."}]}}),
    );
    fs::write(&path, &log).unwrap();
    let (rows, _) = sources.read(&home.0, now_ms());
    let row = &rows["claude:one"];
    assert_eq!((row.state, row.turn_started_ms), (State::Working, review));
}

#[test]
fn antigravity_arguments_are_read_without_their_extra_quotes() {
    let home = Home::new();
    let mut sources = LiveSources::default();
    let t = now_ms() - 10_000;
    let call = serde_json::json!({"type":"PLANNER_RESPONSE","status":"DONE","created_at":t,"tool_calls":[
        {"name":"write_to_file","args":{"TargetFile":"\"/work/repo/LiveSessions.swift\""}},
        {"name":"run_command","args":{"CommandLine":"\"open \\\"a b\\\"\""}},
        {"name":"run_command","args":{"CommandLine":"\"python3 - <<'PY'\\nprint(1)"}}
    ]});
    fs::write(
        home.file(".gemini/antigravity/brain/a/.system_generated/logs/transcript.jsonl"),
        format!("{call}\n"),
    )
    .unwrap();
    let (rows, _) = sources.read(&home.0, now_ms());
    let row = &rows["antigravity:a"];
    assert_eq!(row.edited_files, ["LiveSessions.swift"]);
    assert_eq!(
        row.recent_actions,
        [
            "改 LiveSessions.swift",
            "跑 open \"a b\"",
            "跑 python3 - <<'PY'"
        ]
    );
}

#[test]
fn a_notice_that_wakes_a_finished_session_starts_a_new_run() {
    let home = Home::new();
    let mut sources = LiveSources::default();
    let path = home.file(".claude/projects/repo/one.jsonl");
    let line = |t: i64, v: serde_json::Value| {
        let mut v = v;
        v.as_object_mut().unwrap().extend(
            serde_json::json!({"sessionId":"one","timestamp":t,"cwd":"/work/repo"})
                .as_object()
                .unwrap()
                .clone(),
        );
        format!("{v}\n")
    };
    let user = |t: i64, text: &str| {
        line(
            t,
            serde_json::json!({"type":"user","message":{"role":"user","content":text}}),
        )
    };
    let working = |t: i64| {
        line(
            t,
            serde_json::json!({"type":"assistant","message":{"role":"assistant","content":[{"type":"tool_use","name":"Bash","input":{"command":"ls"}}]}}),
        )
    };
    let woke = now_ms() - 60_000;
    let mut log = user(now_ms() - 600_000, "把首页改好");
    log += &line(
        now_ms() - 500_000,
        serde_json::json!({"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"改好了"}],"stop_reason":"end_turn"}}),
    );
    log += &user(
        woke,
        "<task-notification><summary>Background command finished</summary></task-notification>",
    );
    log += &working(woke + 2_000);
    log += &user(woke + 3_000, "Tool loaded.");
    log += &working(woke + 4_000);
    fs::write(&path, log).unwrap();
    let (rows, _) = sources.read(&home.0, now_ms());
    let row = &rows["claude:one"];
    assert_eq!((row.state, row.turn_started_ms), (State::Working, woke));
    assert_eq!(row.title, "把首页改好");
}
