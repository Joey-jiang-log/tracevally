//! The session drawer's trace: a row per line the person said, and under it what the Agent did until the
//! next one, on the strip's time axis. It is built from every event, so a long session's end is its real end.

use core_model::{redact_text, EventKind, SessionRecord};
use serde::{Deserialize, Serialize};

use crate::analytics::{
    compressed_positions, compute_active_duration_secs, shorten_home_dir, LineReader, Said,
    STRIP_IDLE_CAP_MIN,
};
use crate::db::{Store, StoreError};
use crate::tasks::text::is_write_tool;
use crate::tasks::{clamp_chars, clean_display_text};

/// Past this many steps and Agent lines a row only counts the rest (`more`), so a 34k-event session stays
/// readable.
const ITEMS_PER_TURN: usize = 160;

/// Slices of the time axis in the drawer's overview strip (the farm strip's count).
const OVERVIEW_BINS: usize = 120;

/// The step kinds, in the order the drawer's legend lists them when counts tie.
const KINDS: [&str; 8] = [
    "read", "research", "edit", "run", "verify", "browser", "plan", "other",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionTrace {
    /// Where it ran, the home folder shown as `~`; empty when the log has no folder.
    pub dir: String,
    /// The Agent's last meaningful line: the farm's deliverable (`session_last_assistant_line`), found here so
    /// the drawer can go to it. `None` when it never said one, or it lies past the 50k cap.
    pub ending: Option<TraceLine>,
    /// Events read: the drill-down's offset space in `/api/session`.
    pub rows: usize,
    /// The time axis' length: the session's working time, idle gaps capped.
    pub active_ms: i64,
    pub idle_cap_min: i64,
    /// The whole session's tool calls per kind, most first.
    pub kinds: Vec<KindCount>,
    pub turns: Vec<TraceTurn>,
    /// The row of the event asked for with `focus`, when it was found.
    pub focus_row: Option<usize>,
    /// The whole session in `OVERVIEW_BINS` equal slices of the time axis; empty when it has no events.
    pub overview: Vec<OverviewBin>,
}

/// One slice of the overview strip.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct OverviewBin {
    /// What most of its tool calls were; "" when it had none.
    pub kind: String,
    /// Tool calls in it.
    pub n: i64,
    pub errors: i64,
    /// Lines you said in it, and how many of them were 纠偏.
    pub said: i64,
    pub corrections: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KindCount {
    pub kind: String,
    pub n: i64,
}

/// One line the person said and everything until their next one.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TraceTurn {
    /// The line that opened it; `None` for work before their first line.
    pub ask: Option<TraceLine>,
    /// Span on the time axis.
    pub from: i64,
    pub to: i64,
    /// Wall clock; 0 when the log has no time.
    pub start_ms: i64,
    pub end_ms: i64,
    /// Its working time, counted like the session's 时长 over its own events, so rows never add up to more.
    pub active_secs: i64,
    pub first_row: usize,
    pub rows: usize,
    pub items: Vec<TraceItem>,
    /// Steps and Agent lines past `ITEMS_PER_TURN`.
    pub more: usize,
    pub calls: i64,
    /// Its tool calls per kind, most first: every call, past `ITEMS_PER_TURN` too.
    pub kinds: Vec<KindCount>,
    #[serde(skip)]
    kind_n: [i64; KINDS.len()],
    pub errors: i64,
    /// They pressed Esc in it.
    pub interrupted: bool,
    /// The Agent's last words before the person's next line.
    pub reply: Option<TraceLine>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TraceLine {
    pub event_id: String,
    pub row: usize,
    pub ts_ms: i64,
    pub text: String,
    /// A person's line: "first" | "turn" | "correction" | "queued". The Agent's: "say".
    pub kind: String,
}

/// A step (consecutive tool calls of one kind) or one thing the Agent said.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TraceItem {
    /// A step: one of `KINDS`. The Agent's words: "say".
    pub kind: String,
    pub n: i64,
    pub errors: i64,
    pub from: i64,
    pub to: i64,
    pub first_row: usize,
    pub rows: usize,
    /// Distinct tool names, at most 3.
    pub tools: Vec<String>,
    /// A step: what its first call ran or opened. A say: the words.
    pub text: String,
    pub event_id: String,
}

impl Store {
    /// The drawer's trace of one session. `focus` is an event id to find a row for (a jump into it).
    pub fn build_session_trace(
        &self,
        sess: &SessionRecord,
        focus: Option<&str>,
    ) -> Result<SessionTrace, StoreError> {
        // ponytail: the strip's 50k cap; a longer session's tail is left out.
        let events = self.get_session_events(&sess.session_id, None, 50_000, 0)?;
        let pos = compressed_positions(&events);
        let home = std::env::var("HOME").unwrap_or_default();
        let mut lines = LineReader::new(self);
        let mut kind_n = [0i64; KINDS.len()];
        let mut turns: Vec<TraceTurn> = Vec::new();
        let span = pos.last().copied().unwrap_or(0).max(0) + 1;
        let bin_of =
            |at: i64| (at.max(0) as usize * OVERVIEW_BINS / span as usize).min(OVERVIEW_BINS - 1);
        let mut bins =
            vec![OverviewBin::default(); if events.is_empty() { 0 } else { OVERVIEW_BINS }];
        let mut bin_kind_n = vec![[0i64; KINDS.len()]; bins.len()];

        for (row, ev) in events.iter().enumerate() {
            let at = pos[row];
            let said = lines.read(ev);
            if let Said::Line {
                n,
                queued,
                correction,
                ..
            } = said
            {
                let kind = if n == 1 {
                    "first"
                } else if correction {
                    "correction"
                } else if queued {
                    "queued"
                } else {
                    "turn"
                };
                let ask = TraceLine {
                    event_id: ev.event_id.clone(),
                    row,
                    ts_ms: ev.ts_ms,
                    text: clean_display_text(&ev.short_summary, 240),
                    kind: kind.into(),
                };
                let bin = &mut bins[bin_of(at)];
                bin.said += 1;
                bin.corrections += i64::from(correction && n > 1);
                turns.push(TraceTurn::opened(Some(ask), row, at, ev.ts_ms));
                continue;
            }
            if turns.is_empty() {
                turns.push(TraceTurn::opened(None, row, at, ev.ts_ms));
            }
            let t = turns.last_mut().expect("a turn was just opened");
            t.rows = row + 1 - t.first_row;
            t.to = at;
            if ev.ts_ms > 0 {
                t.end_ms = ev.ts_ms;
                if t.start_ms == 0 {
                    t.start_ms = ev.ts_ms;
                }
            }
            let failed = ev.is_error || ev.kind == EventKind::Error;
            match (said, ev.kind) {
                (Said::Interrupt, _) => t.interrupted = true,
                (_, EventKind::ToolCall) => {
                    let tool = ev.tool_name.as_deref().unwrap_or("");
                    let kind = tool_kind(tool, &ev.short_summary);
                    let k = KINDS
                        .iter()
                        .position(|x| *x == kind)
                        .unwrap_or(KINDS.len() - 1);
                    kind_n[k] += 1;
                    t.kind_n[k] += 1;
                    bin_kind_n[bin_of(at)][k] += 1;
                    t.calls += 1;
                    match t.items.last_mut() {
                        Some(it) if it.kind == kind && t.more == 0 => {
                            it.n += 1;
                            it.to = at;
                            it.rows = row + 1 - it.first_row;
                            if it.tools.len() < 3 && !it.tools.iter().any(|x| x == tool) {
                                it.tools.push(tool.to_string());
                            }
                        }
                        _ => t.push(TraceItem {
                            kind: kind.into(),
                            n: 1,
                            errors: 0,
                            from: at,
                            to: at,
                            first_row: row,
                            rows: 1,
                            tools: vec![tool.to_string()],
                            text: step_hint(tool, &ev.short_summary, &home),
                            event_id: ev.event_id.clone(),
                        }),
                    }
                }
                // A result belongs to the step before it; a failed one is counted there and on the row.
                (_, EventKind::ToolResult | EventKind::Error) => {
                    if failed {
                        t.errors += 1;
                        bins[bin_of(at)].errors += 1;
                    }
                    if let Some(it) = t.items.last_mut().filter(|it| it.kind != "say") {
                        if t.more == 0 {
                            it.to = at;
                            it.rows = row + 1 - it.first_row;
                            it.errors += i64::from(failed);
                        }
                    }
                }
                (_, EventKind::Assistant) => {
                    let text = clean_display_text(&ev.short_summary, 240);
                    if !text.is_empty() {
                        t.push(TraceItem {
                            kind: "say".into(),
                            n: 1,
                            errors: 0,
                            from: at,
                            to: at,
                            first_row: row,
                            rows: 1,
                            tools: Vec::new(),
                            text: clamp_chars(&text, 160),
                            event_id: ev.event_id.clone(),
                        });
                        t.reply = Some(TraceLine {
                            event_id: ev.event_id.clone(),
                            row,
                            ts_ms: ev.ts_ms,
                            text,
                            kind: "say".into(),
                        });
                    }
                }
                _ => {}
            }
        }
        // Before the first line there may be only text a tool put in: nothing to show.
        turns.retain(|t| t.ask.is_some() || !t.items.is_empty());
        for t in &mut turns {
            t.kinds = kind_counts(&t.kind_n);
            t.active_secs =
                compute_active_duration_secs(&events[t.first_row..t.first_row + t.rows]);
        }
        let kinds = kind_counts(&kind_n);
        for (bin, n) in bins.iter_mut().zip(&bin_kind_n) {
            bin.n = n.iter().sum();
            if let Some(top) = kind_counts(n).first() {
                bin.kind = top.kind.clone();
            }
        }
        Ok(SessionTrace {
            dir: sess
                .directory
                .as_deref()
                .map(shorten_home_dir)
                .unwrap_or_default(),
            ending: self
                .session_last_assistant_line(&sess.session_id)?
                .and_then(|line| {
                    let (row, ev) = events.iter().enumerate().rev().find(|(_, ev)| {
                        ev.kind == EventKind::Assistant
                            && clean_display_text(&ev.short_summary, 140) == line
                    })?;
                    Some(TraceLine {
                        event_id: ev.event_id.clone(),
                        row,
                        ts_ms: ev.ts_ms,
                        text: clean_display_text(&ev.short_summary, 240),
                        kind: "say".into(),
                    })
                }),
            rows: events.len(),
            active_ms: pos.last().copied().unwrap_or(0),
            idle_cap_min: STRIP_IDLE_CAP_MIN,
            kinds,
            turns,
            focus_row: focus.and_then(|id| events.iter().position(|e| e.event_id == id)),
            overview: bins,
        })
    }
}

impl TraceTurn {
    fn opened(ask: Option<TraceLine>, row: usize, at: i64, ts_ms: i64) -> Self {
        Self {
            ask,
            from: at,
            to: at,
            start_ms: ts_ms.max(0),
            end_ms: ts_ms.max(0),
            active_secs: 0,
            first_row: row,
            rows: 1,
            items: Vec::new(),
            more: 0,
            calls: 0,
            kinds: Vec::new(),
            kind_n: [0; KINDS.len()],
            errors: 0,
            interrupted: false,
            reply: None,
        }
    }

    fn push(&mut self, item: TraceItem) {
        if self.items.len() < ITEMS_PER_TURN && self.more == 0 {
            self.items.push(item);
        } else {
            self.more += 1;
        }
    }
}

/// Calls per kind, most first; ties keep the `KINDS` order.
fn kind_counts(n: &[i64; KINDS.len()]) -> Vec<KindCount> {
    let mut out: Vec<KindCount> = KINDS
        .iter()
        .zip(n)
        .filter(|(_, n)| **n > 0)
        .map(|(k, n)| KindCount {
            kind: (*k).into(),
            n: *n,
        })
        .collect();
    out.sort_by_key(|k| std::cmp::Reverse(k.n));
    out
}

/// What a tool call did, in the drawer's few kinds. File writes are told apart by `is_write_tool`, the same
/// test that lists a session's written files; shell tools are read by their command first.
pub(crate) fn tool_kind(tool: &str, summary: &str) -> &'static str {
    let t = tool.to_ascii_lowercase();
    // The summary repeats the tool's name; what follows is the command, path or query.
    let rest = summary
        .strip_prefix(tool)
        .unwrap_or(summary)
        .to_ascii_lowercase();
    // Arranging the work rather than doing it: plans and to-dos, other agents, schedules.
    const PLAN: [&str; 22] = [
        "todowrite",
        "update_plan",
        "update_steps",
        "manage_task",
        "task_boundary",
        "plan_mode",
        "planmode",
        "spawn_agent",
        "subagent",
        "send_message",
        "sendmessage",
        "listagents",
        "swarm",
        "post_message",
        "update_focus",
        "taskcreate",
        "taskupdate",
        "taskstop",
        "schedule",
        "cron",
        "ask_question",
        "askuserquestion",
    ];
    const SHELL: [&str; 7] = [
        "exec",
        "write_stdin",
        "run_command",
        "run_terminal",
        "bash",
        "shell",
        "terminal",
    ];
    if matches!(t.as_str(), "agent" | "task" | "skill") || PLAN.iter().any(|p| t.contains(p)) {
        return "plan";
    }
    if t == "exec" && rest.contains("apply_patch") {
        return "edit";
    }
    if SHELL.iter().any(|p| t.starts_with(p)) {
        let words: Vec<&str> = rest
            .split(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')))
            .filter(|w| !w.is_empty())
            .collect();
        let has = |set: &[&str]| words.iter().any(|w| set.contains(w));
        let pair = |a: &[&str], b: &[&str]| {
            words
                .windows(2)
                .any(|w| a.contains(&w[0]) && b.contains(&w[1]))
        };
        if has(&["pytest", "unittest", "curl"])
            || pair(&["cargo"], &["test", "clippy"])
            || pair(&["node"], &["--check", "--test"])
            || pair(&["npm", "pnpm", "yarn", "run"], &["test", "lint", "build"])
        {
            return "verify";
        }
        if has(&[
            "rg", "ls", "find", "cat", "head", "tail", "pwd", "grep", "wc",
        ]) || pair(&["sed"], &["-n"])
            || pair(&["git"], &["status", "log", "diff", "show"])
        {
            return "read";
        }
        return "run";
    }
    if is_write_tool(tool) {
        return "edit";
    }
    if ["cua", "playwright", "browser"]
        .iter()
        .any(|p| t.contains(p))
    {
        return "browser";
    }
    if ["search", "web", "grep", "find_by_name", "exa", "fetch"]
        .iter()
        .any(|p| t.contains(p))
    {
        return "research";
    }
    if matches!(t.as_str(), "read" | "glob" | "ls" | "view")
        || ["read_", "view_", "list_"].iter().any(|p| t.starts_with(p))
    {
        return "read";
    }
    "other"
}

/// What a call ran or opened: its summary without the repeated tool name, the home folder shown as `~`.
/// Antigravity's summaries are the bare tool name, so theirs comes out empty.
fn step_hint(tool: &str, summary: &str, home: &str) -> String {
    let rest = summary
        .strip_prefix(tool)
        .unwrap_or(summary)
        .trim_start_matches([':', '：', ' ']);
    let rest = if home.len() > 1 {
        rest.replace(home, "~")
    } else {
        rest.to_string()
    };
    clamp_chars(&redact_text(&rest).redacted, 90)
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_model::{EventCore, PayloadPointer};

    fn ev(seq: i64, kind: EventKind, tool: Option<&str>, text: &str) -> EventCore {
        EventCore {
            event_id: format!("s1@{seq}"),
            session_id: "s1".into(),
            agent_id: "claude-code".into(),
            dotted_order: format!("t1.e{seq:04}"),
            seq,
            ts_ms: 1_000_000 + seq * 60_000,
            kind,
            tool_name: tool.map(String::from),
            is_error: false,
            short_summary: text.into(),
            pointer: PayloadPointer {
                source_path: "/tmp/s1.jsonl".into(),
                byte_offset: seq as u64 * 100,
                byte_len: 50,
                external_ref: None,
            },
            user_origin: (kind == EventKind::User).then(|| "typed".to_string()),
        }
    }

    #[test]
    fn a_turn_per_line_said_with_steps_replies_and_the_real_end() {
        use EventKind::*;
        let mut injected = ev(
            1,
            User,
            None,
            "<system-reminder>先读 AGENTS.md</system-reminder>",
        );
        injected.user_origin = Some("injected".into());
        let mut failed = ev(8, ToolResult, None, "boom");
        failed.is_error = true;
        let events = vec![
            injected,
            ev(2, User, None, "帮我修一下登录页"),
            ev(3, Assistant, None, "我先看看代码"),
            ev(4, ToolCall, Some("Read"), "Read /tmp/a.rs"),
            ev(5, ToolCall, Some("Grep"), "Grep foo"),
            ev(6, ToolCall, Some("Read"), "Read /tmp/b.rs"),
            ev(7, ToolCall, Some("Read"), "Read /tmp/c.rs"),
            failed,
            ev(9, ToolCall, Some("Edit"), "Edit /tmp/a.rs"),
            ev(10, Assistant, None, "改好了，登录页现在能用了"),
            ev(11, System, None, "[Request interrupted by user]"),
            ev(12, User, None, "不对，按钮颜色错了"),
            ev(13, ToolCall, Some("Bash"), "Bash cargo test -p web"),
            ev(14, Assistant, None, "已修正按钮颜色"),
        ];
        let sess = SessionRecord {
            session_id: "s1".into(),
            agent_id: "claude-code".into(),
            source_path: "/tmp/s1.jsonl".into(),
            event_count: events.len() as i64,
            ..Default::default()
        };
        let mut store = Store::open_in_memory().unwrap();
        store
            .upsert_ingest_batch(&[], std::slice::from_ref(&sess), &events, &[])
            .unwrap();

        let tr = store.build_session_trace(&sess, Some("s1@6")).unwrap();
        // The injected text opens nothing; the two lines open the two turns.
        assert_eq!(tr.turns.len(), 2);
        let (a, b) = (&tr.turns[0], &tr.turns[1]);
        let ask = a.ask.as_ref().unwrap();
        assert_eq!(
            (ask.text.as_str(), ask.kind.as_str()),
            ("帮我修一下登录页", "first")
        );
        let kinds: Vec<(&str, i64)> = a.items.iter().map(|i| (i.kind.as_str(), i.n)).collect();
        assert_eq!(
            kinds,
            [
                ("say", 1),
                ("read", 1),
                ("research", 1),
                ("read", 2),
                ("edit", 1),
                ("say", 1)
            ]
        );
        assert_eq!(
            a.items[3].errors, 1,
            "the failed result belongs to the step before it"
        );
        assert_eq!((a.calls, a.errors, a.interrupted), (5, 1, true));
        assert_eq!(a.reply.as_ref().unwrap().text, "改好了，登录页现在能用了");
        let row_kinds: Vec<(&str, i64)> = a.kinds.iter().map(|k| (k.kind.as_str(), k.n)).collect();
        assert_eq!(row_kinds, [("read", 3), ("research", 1), ("edit", 1)]);
        assert_eq!(
            (a.active_secs, b.active_secs),
            (540, 120),
            "a minute per gap, like 时长; the gaps between rows are nobody's"
        );
        assert_eq!(b.ask.as_ref().unwrap().kind, "correction");
        assert_eq!(b.items[0].kind, "verify");
        assert_eq!(b.reply.as_ref().unwrap().text, "已修正按钮颜色");
        // Rows index /api/session's order, so a step's events load by offset.
        assert_eq!((a.items[3].first_row, a.items[3].rows), (5, 3));
        assert_eq!(tr.focus_row, Some(5));
        // How it ended is the farm's deliverable: the last line of 8 characters or more, so not 「已修正按钮颜色」.
        let end = tr.ending.as_ref().unwrap();
        assert_eq!(
            (end.row, end.text.as_str()),
            (9, "改好了，登录页现在能用了")
        );
        assert_eq!(tr.rows, 14);
        let ov = &tr.overview;
        assert_eq!(ov.len(), OVERVIEW_BINS);
        assert_eq!(ov.iter().map(|b| b.n).sum::<i64>(), 6, "every tool call");
        assert_eq!(
            (
                ov.iter().map(|b| b.said).sum::<i64>(),
                ov.iter().map(|b| b.corrections).sum::<i64>(),
                ov.iter().map(|b| b.errors).sum::<i64>()
            ),
            (2, 1, 1)
        );
        assert_eq!(
            ov.last().unwrap().kind,
            "",
            "the last slice holds only the Agent's words"
        );
        let counts: Vec<(&str, i64)> = tr.kinds.iter().map(|k| (k.kind.as_str(), k.n)).collect();
        assert_eq!(
            counts,
            [("read", 3), ("research", 1), ("edit", 1), ("verify", 1)]
        );
    }

    #[test]
    fn a_row_past_its_listed_steps_still_counts_every_call() {
        let mut events = vec![ev(1, EventKind::User, None, "整理一下")];
        for seq in 2..202 {
            let tool = if seq % 2 == 0 { "Read" } else { "Edit" };
            events.push(ev(
                seq,
                EventKind::ToolCall,
                Some(tool),
                &format!("{tool} /tmp/{seq}.rs"),
            ));
        }
        let sess = SessionRecord {
            session_id: "s1".into(),
            agent_id: "claude-code".into(),
            source_path: "/tmp/s1.jsonl".into(),
            event_count: events.len() as i64,
            ..Default::default()
        };
        let mut store = Store::open_in_memory().unwrap();
        store
            .upsert_ingest_batch(&[], std::slice::from_ref(&sess), &events, &[])
            .unwrap();
        let t = &store.build_session_trace(&sess, None).unwrap().turns[0];
        assert_eq!(
            (t.items.len(), t.more),
            (ITEMS_PER_TURN, 200 - ITEMS_PER_TURN)
        );
        let counts: Vec<(&str, i64)> = t.kinds.iter().map(|k| (k.kind.as_str(), k.n)).collect();
        assert_eq!(counts, [("read", 100), ("edit", 100)]);
    }

    #[test]
    fn tool_kinds_read_the_command_and_keep_plans_apart_from_writes() {
        for (tool, summary, kind) in [
            ("Bash", "Bash cargo test -p web", "verify"),
            ("Bash", "Bash git status --short", "read"),
            ("Bash", "Bash python3 build.py", "run"),
            ("exec", "exec apply_patch <<'PATCH'", "edit"),
            ("write_stdin", "write_stdin y", "run"),
            ("run_command", "run_command", "run"),
            ("TodoWrite", "TodoWrite", "plan"),
            ("enter_plan_mode", "enter_plan_mode", "plan"),
            ("SendMessage", "SendMessage", "plan"),
            ("CronDelete", "CronDelete", "plan"),
            ("update_focus", "update_focus", "plan"),
            ("edit_file", "edit_file", "edit"),
            ("read_file", "read_file", "read"),
            ("WebFetch", "WebFetch https://example.com", "research"),
            ("Grep", "Grep foo", "research"),
            ("call_mcp_tool", "call_mcp_tool", "other"),
        ] {
            assert_eq!(tool_kind(tool, summary), kind, "{tool} {summary}");
        }
        assert_eq!(
            step_hint("Read", "Read /Users/x/a.rs", "/Users/x"),
            "~/a.rs"
        );
        assert_eq!(step_hint("edit_file", "edit_file", "/Users/x"), "");
    }
}
