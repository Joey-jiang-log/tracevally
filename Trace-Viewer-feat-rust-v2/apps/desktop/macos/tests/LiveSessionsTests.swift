import Foundation

// Run without opening windows, playing sounds or requesting notification access.
@main
struct LiveSessionsTests {
    static func main() throws {
        let id = "01234567-89ab-cdef-0123-456789abcdef"
        func row(_ session: String, _ status: String, _ sequence: Int, unread: Bool = true) -> [String: Any] {
            [
                "session_id": "codex:\(session)", "agent_id": "codex", "agent_label": "Codex",
                "status": status, "source": "log", "project_name": "test", "summary": "test",
                "turn_count": 1, "step_count": 0, "started_at_ms": 0, "updated_at_ms": 0,
                "status_since_ms": 0, "unread": unread, "notify_seq": sequence
            ]
        }
        func snapshot(_ t: Int, _ rows: [[String: Any]]) throws -> LiveSnapshotDTO {
            let data = try JSONSerialization.data(withJSONObject: [
                "generated_at_ms": t, "scanned_at_ms": t, "unavailable": [],
                "claude_live_hook_installed": false, "working_count": 0,
                "needs_input_count": 1, "done_count": 1, "sessions": rows
            ])
            return try JSONDecoder().decode(LiveSnapshotDTO.self, from: data)
        }

        var inbox = LiveInbox()
        let initial = try snapshot(1, [row(id, "needs_input", 0)])
        precondition(inbox.receive(initial)?.isEmpty == true)
        let both = try snapshot(3, [row(id, "needs_input", 2), row("two", "done", 1)])
        precondition(inbox.receive(both)?.map(\.notify_seq) == [1, 2])
        precondition(inbox.receive(both)?.isEmpty == true)
        precondition(inbox.receive(initial) == nil)
        precondition(inbox.latest?.generated_at_ms == 3)
        let read = try snapshot(4, [row(id, "needs_input", 3, unread: false)])
        precondition(inbox.receive(read)?.isEmpty == true)
        let next = try snapshot(5, [row(id, "done", 4)])
        precondition(inbox.receive(next)?.count == 1)
        precondition(next.sessions[0].threadURL?.absoluteString == "codex://threads/\(id)")
        precondition(both.sessions[1].threadURL == nil)
        let rollout = try snapshot(6, [row("rollout-2026-12-12T10-20-30-\(id)", "working", 5)])
        precondition(rollout.sessions[0].threadURL?.absoluteString == "codex://threads/\(id)")
        var ocRow = row("ses_abc123", "working", 6)
        ocRow["session_id"] = "opencode:ses_abc123"
        ocRow["agent_id"] = "opencode"
        let ocSnap = try snapshot(7, [ocRow])
        precondition(ocSnap.sessions[0].threadURL?.absoluteString == "opencode://session/ses_abc123")

        // Stopwatch and calm spans.
        precondition(liveClock(42_000) == "0:42")
        precondition(liveClock(245_000) == "4:05")
        precondition(liveClock(3_723_000) == "1:02:03")
        precondition(liveClock(-5) == "0:00")
        precondition(liveSpan("用时", 30_000) == "用时不到 1 分钟")
        precondition(liveSpan("已跑", 300_000) == "已跑 5 分钟")
        precondition(liveSpan("已跑", 3_900_000) == "已跑 1 小时 5 分钟")
        precondition(liveSpan("已跑", 7_200_000) == "已跑 2 小时")
        precondition(liveAgo(20_000) == "刚刚" && liveAgo(720_000) == "12 分钟前" && liveAgo(7_300_000) == "2 小时前")

        let now: Int64 = 100_000_000
        func session(_ status: String, _ fields: [String: Any] = [:], agent: String = "codex") -> LiveSessionDTO {
            var base = row("s-\(agent)-\(status)", status, 0, unread: false)
            base["agent_id"] = agent
            base.merge(fields) { $1 }
            // swiftlint:disable:next force_try
            return try! JSONDecoder().decode(LiveSessionDTO.self, from: JSONSerialization.data(withJSONObject: base))
        }
        func time(_ s: LiveSessionDTO) -> String {
            let t = liveTime(s, now: now)
            return t.label.isEmpty ? t.value : "\(t.label) \(t.value)"
        }

        // The stopwatch runs from your request, through a wait for approval, and stops at the last activity.
        let asked = now - 245_000
        precondition(time(session("working", ["turn_started_ms": asked, "status_since_ms": now - 20_000])) == "已跑 4:05")
        precondition(time(session("working", ["status_since_ms": now - 20_000])) == "至少 0:20")
        precondition(time(session("needs_input", ["turn_started_ms": asked, "status_since_ms": now - 70_000])) == "等你 1:10")
        let finished = session("done", ["turn_started_ms": asked, "updated_at_ms": now - 5_000, "status_since_ms": now, "unread": true])
        precondition(time(finished) == "用时 4:00")
        precondition(time(session("idle", ["updated_at_ms": now - 1_260_000])) == "21 分钟前")
        precondition(time(session("done", ["turn_started_ms": 0, "updated_at_ms": now - 5_000])) == "刚刚")

        // The second line says something specific or nothing.
        precondition(liveActivity(session("needs_input", ["summary": "需要你授权", "current_tool": "Bash"])) == "需要你授权 · Bash")
        precondition(liveActivity(session("working", ["todo_done": 3, "todo_total": 5, "todo_step": "写测试"])) == "计划 3/5 · 写测试")
        precondition(liveActivity(session("working", ["recent_actions": ["读 a.swift", "继续处理", "跑 cargo test"]])) == "读 a.swift  ›  跑 cargo test")
        precondition(liveActivity(session("working", ["summary": "正在处理工具结果"])) == nil)
        precondition(liveActivity(session("working", ["summary": "快完成了…"])) == nil)
        precondition(liveActivity(session("working", ["summary": "正在重试"])) == "正在重试")
        precondition(liveActivity(session("idle", ["summary": "出错了"])) == nil)

        let meta = liveMeta(session("working", ["turn_count": 2, "step_count": 32, "edited_files": ["a", "b"], "log_size_mb": 259]), now: now)
        precondition(meta == "Codex · test")
        precondition(liveMeta(finished, now: now) == "Codex · test · 刚刚")
        precondition(liveMeta(session("idle", ["updated_at_ms": now - 600_000]), now: now) == "Codex · test")

        // The capsule: the most urgent state, the distinct agents behind it, one calm time.
        precondition(liveCapsule([], now: now) == LiveCapsule())
        let one = session("working", ["turn_started_ms": now - 330_000])
        precondition(liveCapsule([one], now: now) == LiveCapsule(tone: .working, agents: ["codex"], text: "已跑 5 分钟"))
        precondition(liveCapsule([session("working", ["turn_started_ms": now - 30_000])], now: now).text == "刚开始")
        precondition(liveCapsule([session("working", ["status_since_ms": now - 900_000])], now: now).text == "运行中")
        let claude = session("working", ["session_id": "claude:a"], agent: "claude_code")
        let claude2 = session("working", ["session_id": "claude:b"], agent: "claude_code")
        precondition(liveCapsule([one, claude, claude2], now: now) == LiveCapsule(tone: .working, agents: ["codex", "claude_code"], text: "3 个运行中"))
        let asking = session("needs_input", ["status_since_ms": now - 200_000], agent: "antigravity")
        precondition(liveCapsule([one, claude, asking], now: now) == LiveCapsule(tone: .waiting, agents: ["antigravity", "codex", "claude_code"], text: "等你 3 分钟"))
        precondition(liveCapsule([finished, one], now: now) == LiveCapsule(tone: .done, agents: ["codex"], text: "完成 · 用时 4 分钟"))
        let seen = session("done", ["turn_started_ms": asked, "updated_at_ms": now - 5_000])
        precondition(liveCapsule([seen], now: now) == LiveCapsule())

        // herdr: find the pane that hosts a session by its id or directory fallback; ignore agents it cannot name.
        let herdr = Data("""
        {"id":"cli:agent:list","result":{"agents":[
          {"agent":"codex","pane_id":"w1A:pP","cwd":"/tmp/demo-codex","agent_status":"idle"},
          {"agent":"claude","pane_id":"w1E:p3","cwd":"/tmp/demo-claude","agent_session":{"agent":"claude","kind":"id","value":"cfe5ad04-47a1"}},
          {"pane_id":"w1A:p3","agent_session":{"value":null}}
        ]}}
        """.utf8)
        precondition(herdrPaneID(for: "claude:cfe5ad04-47a1", agentList: herdr) == "w1E:p3")
        precondition(herdrPaneID(for: "claude:missing", agentList: herdr) == nil)
        precondition(herdrPaneID(for: "codex:unknown", agentId: "codex", directory: "/tmp/demo-codex", agentList: herdr) == "w1A:pP")
        precondition(herdrPaneID(for: "claude:cfe5ad04-47a1", agentList: Data("not json".utf8)) == nil)

        // orca: resolve terminal handle or worktree selector by session id or directory.
        let orca = Data("""
        {"agents":[
          {"agent":"claude","providerSessionId":"cfe5ad04-47a1","terminalId":"term_123","cwd":"/tmp/demo-claude"},
          {"agent":"codex","cwd":"/tmp/demo-codex","worktreeId":"wt_99"}
        ]}
        """.utf8)
        precondition(orcaJumpTarget(for: "claude:cfe5ad04-47a1", agentId: "claude_code", directory: nil, agentList: orca) == OrcaJumpTarget(terminalHandle: "term_123", worktreeSelector: "path:/tmp/demo-claude"))
        precondition(orcaJumpTarget(for: "codex:other", agentId: "codex", directory: "/tmp/demo-codex", agentList: orca) == OrcaJumpTarget(terminalHandle: nil, worktreeSelector: "wt_99"))

        // tmux: prefer pane running the matching agent command in the session directory.
        let tmuxOut = "work:1.0\t/tmp/demo-claude\tzsh\nwork:1.1\t/tmp/demo-claude\tclaude\n"
        precondition(tmuxPaneTarget(directory: "/tmp/demo-claude", agentId: "claude_code", paneList: tmuxOut) == TmuxPaneTarget(sessionName: "work", paneAddress: "work:1.1"))

        // IdleReturnTracker: fires once when returning after >= 10 minutes idle, handles sleep/wake & cooldown.
        var tracker = IdleReturnTracker(thresholdSeconds: 600)
        precondition(tracker.sample(now: 1000, idleSeconds: 10) == nil)
        precondition(tracker.sample(now: 1600, idleSeconds: 610) == nil)
        precondition(tracker.wasAway == true)
        precondition(tracker.sample(now: 1620, idleSeconds: 630) == nil)
        precondition(tracker.sample(now: 1622, idleSeconds: 0.4) == 11)
        precondition(tracker.wasAway == false)
        // Cooldown suppresses immediate re-trigger on a sleep gap within 3 min.
        precondition(tracker.sample(now: 1650, idleSeconds: 1.0) == nil)
        // Wall-clock sleep/wake jump past threshold + cooldown fires cleanly.
        precondition(tracker.sample(now: 2900, idleSeconds: 0.2) == 21)
        // Disabled threshold (0) never triggers.
        var disabled = IdleReturnTracker(thresholdSeconds: 0)
        precondition(disabled.sample(now: 1000, idleSeconds: 900) == nil)
        precondition(disabled.sample(now: 2000, idleSeconds: 0.1) == nil)

        // Multi-display mascot restoration: keep saved external-display position across reboot even when built-in screen is main.
        let builtIn = NSRect(x: 0, y: 0, width: 1512, height: 949)
        let externalTop = NSRect(x: -261, y: 982, width: 1920, height: 1080)
        let savedOnExternal = NSPoint(x: 1294, y: 1782)
        let pill64 = NSSize(width: 64, height: 64)
        let restored = resolveMascotOrigin(
            savedOrigin: savedOnExternal,
            size: pill64,
            visibleFrames: [builtIn, externalTop],
            fallback: builtIn
        )
        precondition(restored == savedOnExternal, "Expected mascot on external display \(savedOnExternal), got \(restored)")

        // Temporary disconnect falls back to built-in; hotplug wake restores back to external display.
        let whileUnplugged = resolveMascotOrigin(
            savedOrigin: savedOnExternal,
            size: pill64,
            visibleFrames: [builtIn],
            fallback: builtIn
        )
        precondition(builtIn.contains(whileUnplugged))
        let afterWake = resolveMascotOrigin(
            savedOrigin: savedOnExternal,
            size: pill64,
            visibleFrames: [builtIn, externalTop],
            fallback: builtIn
        )
        precondition(afterWake == savedOnExternal)

        // Right-docked wide pill keeps its right margin when restored as a compact quiet pill.
        let rightAlignedQuiet = resolveMascotOrigin(
            savedOrigin: NSPoint(x: 1294, y: 1782),
            savedWidth: 269,
            size: pill64,
            visibleFrames: [builtIn, externalTop],
            fallback: builtIn
        )
        precondition(rightAlignedQuiet == NSPoint(x: 1294 + 269 - 64, y: 1782))

        // HUD copy keeps the shared vocabulary.
        let macos = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
        for file in ["LiveSessions.swift", "TraceValleyApp.swift"] {
            let source = try String(contentsOf: macos.appendingPathComponent(file), encoding: .utf8)
            for word in ["轮", "追问", "返工", "消息"] {
                precondition(!source.contains(word), "\(file) uses \(word)")
            }
        }
        print("Live session checks passed")
    }
}
