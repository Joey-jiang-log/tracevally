import AppKit
import Foundation
import WebKit

func tvColor(_ hex: UInt32, _ alpha: CGFloat = 1.0) -> NSColor {
    let r = CGFloat((hex >> 16) & 0xFF) / 255.0
    let g = CGFloat((hex >> 8) & 0xFF) / 255.0
    let b = CGFloat(hex & 0xFF) / 255.0
    return NSColor(srgbRed: r, green: g, blue: b, alpha: alpha)
}

final class LiveMonitorPanel: NSPanel {
    override var canBecomeKey: Bool { true }
    override var canBecomeMain: Bool { false }
}

// ============================================================================
// Live Coding Agent Monitor DTOs (mirrors trace-server /api/live/sessions)
// ============================================================================

struct LiveSessionDTO: Codable, Equatable {
    let session_id: String
    let agent_id: String
    let agent_label: String
    let project_name: String
    let directory: String?
    let status: String // "needs_input" | "working" | "done" | "idle"
    let source: String
    let summary: String
    let recent_actions: [String]?
    let edited_files: [String]?
    let log_size_mb: Int?
    let current_tool: String?
    let detail: String?
    let step_count: Int
    let turn_count: Int
    let todo_done: Int?
    let todo_total: Int?
    let todo_step: String?
    let started_at_ms: Int64
    let updated_at_ms: Int64
    let status_since_ms: Int64
    let turn_started_ms: Int64?
    let unread: Bool
    let notify_seq: UInt64

    var threadURL: URL? {
        if agent_id == "codex", session_id.hasPrefix("codex:") {
            let raw = String(session_id.dropFirst(6))
            if let id = UUID(uuidString: raw) {
                return URL(string: "codex://threads/\(id.uuidString.lowercased())")
            }
            if raw.count >= 36, let id = UUID(uuidString: String(raw.suffix(36))) {
                return URL(string: "codex://threads/\(id.uuidString.lowercased())")
            }
            return nil
        }
        if agent_id == "opencode", session_id.hasPrefix("opencode:") {
            let raw = String(session_id.dropFirst(9)).trimmingCharacters(in: .whitespacesAndNewlines)
            guard !raw.isEmpty,
                  let encoded = raw.addingPercentEncoding(withAllowedCharacters: .urlPathAllowed) else { return nil }
            return URL(string: "opencode://session/\(encoded)")
        }
        return nil
    }

    /// When you sent the request this turn answers; nil when the server never saw it.
    var turnStart: Int64? {
        guard let t = turn_started_ms, t > 0 else { return nil }
        return t
    }

    /// How long the agent worked on your last request: from sending it to its last activity.
    var turnDuration: Int64? {
        guard let start = turnStart, updated_at_ms > start else { return nil }
        return updated_at_ms - start
    }

    var headline: String {
        let d = detail?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        return d.isEmpty ? project_name : d
    }
}

struct LiveSnapshotDTO: Codable {
    let generated_at_ms: Int64
    let scanned_at_ms: Int64?
    let unavailable: [String]?
    let claude_live_hook_installed: Bool
    let needs_input_count: Int
    let working_count: Int
    let done_count: Int
    let sessions: [LiveSessionDTO]
}

// A single ordered stream across sessions. The first disk scan never assigns
// sequence numbers, so even a quick hook received before the first poll counts.
struct LiveInbox {
    private(set) var latest: LiveSnapshotDTO?
    private var lastSequence: UInt64 = 0

    mutating func receive(_ snapshot: LiveSnapshotDTO) -> [LiveSessionDTO]? {
        if let latest, snapshot.generated_at_ms < latest.generated_at_ms { return nil }
        latest = snapshot
        let fresh = snapshot.sessions.filter {
            $0.unread && $0.notify_seq > lastSequence && ($0.status == "needs_input" || $0.status == "done")
        }
        lastSequence = max(lastSequence, snapshot.sessions.map(\.notify_seq).max() ?? 0)
        return fresh.sorted { $0.notify_seq < $1.notify_seq }
    }
}

// ============================================================================
// What a row and the capsule say (pure; checked in tests/LiveSessionsTests.swift)
// ============================================================================

/// A stopwatch reading: "0:42", "4:05", "1:02:03".
func liveClock(_ ms: Int64) -> String {
    let s = max(0, ms) / 1000
    let (h, m, sec) = (s / 3600, s % 3600 / 60, s % 60)
    return h > 0 ? String(format: "%lld:%02lld:%02lld", h, m, sec) : String(format: "%lld:%02lld", m, sec)
}

/// A calm span for the capsule and notifications: "用时 8 分钟", "用时不到 1 分钟", "用时 1 小时 5 分钟".
func liveSpan(_ prefix: String, _ ms: Int64) -> String {
    let m = max(0, ms) / 60_000
    if m < 1 { return prefix + "不到 1 分钟" }
    if m < 60 { return "\(prefix) \(m) 分钟" }
    return "\(prefix) \(m / 60) 小时" + (m % 60 == 0 ? "" : " \(m % 60) 分钟")
}

/// "刚刚", "12 分钟前", "2 小时前".
func liveAgo(_ ms: Int64) -> String {
    let m = max(0, ms) / 60_000
    if m < 1 { return "刚刚" }
    return m < 60 ? "\(m) 分钟前" : "\(m / 60) 小时前"
}

/// The time at a row's top right: a running stopwatch while the agent works or waits for you,
/// then the time it used once it stops.
func liveTime(_ s: LiveSessionDTO, now: Int64) -> (label: String, value: String) {
    switch s.status {
    case "working":
        if let start = s.turnStart { return ("已跑", liveClock(now - start)) }
        return ("至少", liveClock(now - s.status_since_ms))
    case "needs_input": return ("等你", liveClock(now - s.status_since_ms))
    default:
        if let used = s.turnDuration { return ("用时", liveClock(used)) }
        return ("", liveAgo(now - s.updated_at_ms))
    }
}

/// Server status lines that repeat what the row already shows.
private let liveFiller: Set<String> = [
    "", "正在处理工具结果", "继续处理", "已收到任务", "收到指令，开始处理", "开始处理", "正在使用工具",
    "已结束", "快完成了…", "已完成，等你查看", "最近没有新进展", "已静默", "会话已结束",
]

/// A row's second line: what the agent asks of you, its plan, or its last few actions.
func liveActivity(_ s: LiveSessionDTO) -> String? {
    if s.status == "needs_input" {
        let ask = s.summary.isEmpty ? "需要你处理" : s.summary
        guard let tool = s.current_tool, !tool.isEmpty else { return ask }
        return "\(ask) · \(tool)"
    }
    if let total = s.todo_total, total > 0 {
        let plan = "计划 \(min(s.todo_done ?? 0, total))/\(total)"
        guard let step = s.todo_step, !step.isEmpty else { return plan }
        return "\(plan) · \(step)"
    }
    let trail = (s.recent_actions ?? []).filter { !liveFiller.contains($0) }
    if !trail.isEmpty { return trail.joined(separator: "  ›  ") }
    if s.status != "idle", !liveFiller.contains(s.summary) { return s.summary }
    return nil
}

/// A row's last line: which agent and where.
func liveMeta(_ s: LiveSessionDTO, now: Int64) -> String {
    var parts = [s.agent_label, s.project_name]
    if s.status == "done" || s.status == "idle", s.turnDuration != nil { parts.append(liveAgo(now - s.updated_at_ms)) }
    return parts.joined(separator: " · ")
}

/// What the floating capsule says: the most urgent state, the agents behind it, one calm time.
struct LiveCapsule: Equatable {
    enum Tone: Equatable { case quiet, working, waiting, done }
    var tone: Tone = .quiet
    var agents: [String] = [] // distinct agent ids, most urgent first, at most 3
    var text: String?
    var leadAgentLabel: String?
    var leadTitle: String?
    var leadSubtitle: String?

    static func == (lhs: LiveCapsule, rhs: LiveCapsule) -> Bool {
        lhs.tone == rhs.tone && lhs.agents == rhs.agents && lhs.text == rhs.text
    }
}

func liveCapsule(_ sessions: [LiveSessionDTO], now: Int64) -> LiveCapsule {
    let waiting = sessions.filter { $0.status == "needs_input" }
    let done = sessions.filter { $0.status == "done" && $0.unread }
    let working = sessions.filter { $0.status == "working" }
    var agents: [String] = []
    for s in waiting + done + working where agents.count < 3 && !agents.contains(s.agent_id) {
        agents.append(s.agent_id)
    }
    if let s = waiting.first {
        let waited = now - s.status_since_ms
        let text = waiting.count > 1 ? "\(waiting.count) 个等你" : (waited < 60_000 ? "在等你" : liveSpan("等你", waited))
        let sub = liveActivity(s) ?? s.project_name
        return LiveCapsule(
            tone: .waiting,
            agents: agents,
            text: text,
            leadAgentLabel: waiting.count > 1 ? "\(waiting.count) 个等你" : "\(s.agent_label) 等你",
            leadTitle: s.headline,
            leadSubtitle: sub
        )
    }
    if let s = done.first {
        let text = done.count > 1 ? "\(done.count) 个完成" : s.turnDuration.map { "完成 · " + liveSpan("用时", $0) } ?? "已完成"
        return LiveCapsule(tone: .done, agents: agents, text: text)
    }
    if let s = working.first {
        let text: String
        if working.count > 1 {
            text = "\(working.count) 个运行中"
        } else if let start = s.turnStart {
            text = now - start < 60_000 ? "刚开始" : liveSpan("已跑", now - start)
        } else {
            text = "运行中"
        }
        return LiveCapsule(tone: .working, agents: agents, text: text)
    }
    return LiveCapsule()
}

/// The herdr pane that hosts a session, read from `herdr agent list` output.
func herdrPaneID(for sessionID: String, agentList: Data) -> String? {
    herdrPaneID(for: sessionID, agentId: nil, directory: nil, agentList: agentList)
}

func herdrPaneID(for sessionID: String, agentId: String?, directory: String?, agentList: Data) -> String? {
    struct List: Decodable {
        struct Session: Decodable { let value: String? }
        struct Agent: Decodable {
            let agent: String?
            let pane_id: String
            let cwd: String?
            let agent_session: Session?
        }
        struct Result: Decodable { let agents: [Agent] }
        let result: Result
    }
    guard let list = try? JSONDecoder().decode(List.self, from: agentList) else { return nil }
    let rawId = sessionID.split(separator: ":", maxSplits: 1).last.map(String.init) ?? ""
    if !rawId.isEmpty,
       let exact = list.result.agents.first(where: { $0.agent_session?.value == rawId }) {
        return exact.pane_id
    }
    // Fallback: match by normalized directory + agent kind when herdr hasn't bound a session id yet.
    if let dir = directory?.trimmingCharacters(in: .whitespacesAndNewlines), !dir.isEmpty {
        let normDir = (dir as NSString).standardizingPath
        let wantedAgent = agentId == "claude_code" ? "claude" : agentId
        if let byDir = list.result.agents.first(where: { row in
            guard let rowCwd = row.cwd, (rowCwd as NSString).standardizingPath == normDir else { return false }
            guard let wantedAgent, let rowAgent = row.agent else { return true }
            return rowAgent.caseInsensitiveCompare(wantedAgent) == .orderedSame
        }) {
            return byDir.pane_id
        }
    }
    return nil
}

/// Target resolved from `orca agent list --json`: either a direct terminal handle or worktree selector.
struct OrcaJumpTarget: Equatable {
    let terminalHandle: String?
    let worktreeSelector: String?
}

func orcaJumpTarget(for sessionID: String, agentId: String?, directory: String?, agentList: Data) -> OrcaJumpTarget? {
    guard let root = try? JSONSerialization.jsonObject(with: agentList) as? [String: Any] else { return nil }
    var rows: [[String: Any]] = []
    if let arr = root["agents"] as? [[String: Any]] {
        rows = arr
    } else if let arr = root["items"] as? [[String: Any]] {
        rows = arr
    } else if let res = root["result"] as? [String: Any], let arr = res["agents"] as? [[String: Any]] {
        rows = arr
    } else if let dataObj = root["data"] as? [String: Any], let arr = dataObj["agents"] as? [[String: Any]] {
        rows = arr
    }
    guard !rows.isEmpty else { return nil }

    let rawId = sessionID.split(separator: ":", maxSplits: 1).last.map(String.init) ?? ""
    let normDir = directory.map { ($0 as NSString).standardizingPath }

    func strVal(_ dict: [String: Any], _ keys: [String]) -> String? {
        for k in keys {
            if let s = dict[k] as? String, !s.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                return s.trimmingCharacters(in: .whitespacesAndNewlines)
            }
        }
        return nil
    }

    func extractTarget(_ row: [String: Any]) -> OrcaJumpTarget? {
        let term = strVal(row, ["terminal", "terminalId", "terminal_id", "terminalHandle", "terminal_handle"])
        let wt = strVal(row, ["worktreeSelector", "worktree_selector", "worktreeId", "worktree_id", "worktree"])
            ?? strVal(row, ["worktreePath", "worktree_path", "cwd", "path"]).map { "path:\($0)" }
        if term != nil || wt != nil {
            return OrcaJumpTarget(terminalHandle: term, worktreeSelector: wt)
        }
        return nil
    }

    if !rawId.isEmpty {
        for row in rows {
            let sidKeys = ["providerSessionId", "provider_session_id", "sessionId", "session_id", "externalSessionId", "agentSessionId", "id"]
            if sidKeys.compactMap({ row[$0] as? String }).contains(where: { $0 == rawId || $0 == sessionID || $0.hasSuffix(rawId) }) {
                if let hit = extractTarget(row) { return hit }
            }
        }
    }

    if let normDir, !normDir.isEmpty {
        let wantedAgent = agentId == "claude_code" ? "claude" : agentId
        for row in rows {
            guard let rowPath = strVal(row, ["cwd", "worktreePath", "worktree_path", "path"]),
                  (rowPath as NSString).standardizingPath == normDir else { continue }
            if let wantedAgent, let rowAgent = strVal(row, ["agent", "provider", "kind"]),
               !rowAgent.lowercased().contains(wantedAgent.lowercased()) {
                continue
            }
            if let hit = extractTarget(row) { return hit }
        }
    }
    return nil
}

/// Parses `tmux list-panes -a -F "#{session_name}:#{window_index}.#{pane_index}\t#{pane_current_path}\t#{pane_current_command}"`.
struct TmuxPaneTarget: Equatable {
    let sessionName: String
    let paneAddress: String
}

func tmuxPaneTarget(directory: String?, agentId: String, paneList: String) -> TmuxPaneTarget? {
    guard let dir = directory?.trimmingCharacters(in: .whitespacesAndNewlines), !dir.isEmpty else { return nil }
    let normDir = (dir as NSString).standardizingPath
    let preferredCmds: [String]
    switch agentId {
    case "claude_code": preferredCmds = ["claude", "node"]
    case "codex": preferredCmds = ["codex", "node"]
    case "opencode": preferredCmds = ["opencode"]
    default: preferredCmds = []
    }
    var dirFallback: TmuxPaneTarget?
    for rawLine in paneList.split(whereSeparator: \.isNewline) {
        let cols = rawLine.split(separator: "\t", omittingEmptySubsequences: false).map(String.init)
        guard cols.count >= 3 else { continue }
        let addr = cols[0]
        let path = (cols[1] as NSString).standardizingPath
        let cmd = cols[2].lowercased()
        guard path == normDir else { continue }
        let sess = addr.split(separator: ":").first.map(String.init) ?? ""
        guard !sess.isEmpty else { continue }
        let hit = TmuxPaneTarget(sessionName: sess, paneAddress: addr)
        if preferredCmds.contains(where: { cmd.contains($0) }) {
            return hit
        }
        if dirFallback == nil { dirFallback = hit }
    }
    return dirFallback
}

/// Tracks continuous macOS mouse/keyboard inactivity (plus sleep/wake gaps) and fires once when the user returns.
func clampMascotOrigin(_ origin: NSPoint, size: NSSize, in vis: NSRect, pad: CGFloat = 4) -> NSPoint {
    let maxX = max(vis.minX + pad, vis.maxX - size.width - pad)
    let maxY = max(vis.minY + pad, vis.maxY - size.height - pad)
    return NSPoint(
        x: min(max(origin.x, vis.minX + pad), maxX),
        y: min(max(origin.y, vis.minY + pad), maxY)
    )
}

func bestVisibleFrame(for rect: NSRect, in visibleFrames: [NSRect], fallback: NSRect) -> NSRect {
    guard !visibleFrames.isEmpty else { return fallback }
    var bestOverlap: NSRect?
    var bestArea: CGFloat = 0
    for vis in visibleFrames {
        let inter = rect.intersection(vis)
        if !inter.isNull, inter.width > 0, inter.height > 0 {
            let area = inter.width * inter.height
            if area > bestArea {
                bestArea = area
                bestOverlap = vis
            }
        }
    }
    if let bestOverlap { return bestOverlap }

    let cx = rect.midX
    let cy = rect.midY
    var nearest = visibleFrames[0]
    var bestDist2 = CGFloat.greatestFiniteMagnitude
    for vis in visibleFrames {
        let px = min(max(cx, vis.minX), vis.maxX)
        let py = min(max(cy, vis.minY), vis.maxY)
        let dx = cx - px
        let dy = cy - py
        let d2 = dx * dx + dy * dy
        if d2 < bestDist2 {
            bestDist2 = d2
            nearest = vis
        }
    }
    return nearest
}

func resolveMascotOrigin(
    savedOrigin: NSPoint?,
    savedWidth: CGFloat? = nil,
    size: NSSize,
    visibleFrames: [NSRect],
    fallback: NSRect,
    pad: CGFloat = 4
) -> NSPoint {
    guard let saved = savedOrigin else {
        let defaultPt = NSPoint(x: fallback.maxX - size.width - 18, y: fallback.minY + 24)
        return clampMascotOrigin(defaultPt, size: size, in: fallback, pad: pad)
    }
    let probeWidth = savedWidth.flatMap { $0 > 0 ? $0 : nil } ?? size.width
    let targetVis = bestVisibleFrame(
        for: NSRect(origin: saved, size: NSSize(width: probeWidth, height: size.height)),
        in: visibleFrames,
        fallback: fallback
    )
    var adjustedX = saved.x
    if let w = savedWidth, w > 0, (saved.x + w * 0.5) > targetVis.midX {
        adjustedX = (saved.x + w) - size.width
    }
    return clampMascotOrigin(NSPoint(x: adjustedX, y: saved.y), size: size, in: targetVis, pad: pad)
}

struct IdleReturnTracker {
    var thresholdSeconds: TimeInterval
    var cooldownSeconds: TimeInterval = 180
    private(set) var wasAway: Bool = false
    private(set) var peakIdleSeconds: TimeInterval = 0
    private var lastTickTime: TimeInterval?
    private var lastFiredTime: TimeInterval?

    init(thresholdSeconds: TimeInterval = 600) {
        self.thresholdSeconds = thresholdSeconds
    }

    /// Feed current monotonic/wall timestamp and `CGEventSource.secondsSinceLastEventType`.
    /// Returns away duration in minutes when the user returns from an idle/sleep period >= threshold.
    mutating func sample(now: TimeInterval, idleSeconds: TimeInterval) -> Int? {
        defer { lastTickTime = now }
        guard thresholdSeconds > 0 else {
            wasAway = false
            peakIdleSeconds = 0
            return nil
        }

        // Handle Mac sleep/wake where wall clock jumped across the threshold even though input just resumed.
        if let prev = lastTickTime {
            let gap = now - prev
            if gap >= thresholdSeconds {
                wasAway = true
                peakIdleSeconds = max(peakIdleSeconds, gap)
            }
        }

        if idleSeconds >= thresholdSeconds {
            wasAway = true
            peakIdleSeconds = max(peakIdleSeconds, idleSeconds)
            return nil
        }

        // User just moved mouse or pressed a key after being away >= threshold.
        if wasAway && idleSeconds < 5.0 {
            let mins = max(1, Int(round(peakIdleSeconds / 60.0)))
            wasAway = false
            peakIdleSeconds = 0
            if let lastFired = lastFiredTime, now - lastFired < cooldownSeconds {
                return nil
            }
            lastFiredTime = now
            return mins
        }

        return nil
    }
}

// ============================================================================
// Agent logos (used by collapsed floating desktop mascot pill)
// ============================================================================

enum AgentLogo {
    private static var cache: [String: NSImage] = [:]
    private static let schemes = [
        "codex": "codex", "antigravity": "antigravity", "cursor": "cursor",
        "opencode": "opencode", "grok": "grokbot", "claude_code": "claude",
    ]

    static func image(for agent: String) -> NSImage {
        if let hit = cache[agent] { return hit }
        let image = appIcon(agent) ?? (agent == "claude_code" ? claudeMark() : nil) ?? letterTile(agent)
        cache[agent] = image
        return image
    }

    private static func appIcon(_ agent: String) -> NSImage? {
        guard let scheme = schemes[agent], let url = URL(string: "\(scheme)://"),
              let app = NSWorkspace.shared.urlForApplication(toOpen: url) else { return nil }
        return NSWorkspace.shared.icon(forFile: app.path)
    }

    private static func claudeMark() -> NSImage? {
        let fm = FileManager.default
        for editor in [".cursor", ".vscode", ".antigravity", ".windsurf"] {
            let dir = fm.homeDirectoryForCurrentUser.appendingPathComponent("\(editor)/extensions")
            let names = (try? fm.contentsOfDirectory(atPath: dir.path)) ?? []
            for name in names.sorted(by: >) where name.hasPrefix("anthropic.claude-code-") {
                guard let mark = NSImage(contentsOf: dir.appendingPathComponent("\(name)/resources/claude-logo.png")) else { continue }
                return tile(fill: tvColor(0xFFFCF6), edge: tvColor(0x7A4F26, 0.18)) { body in
                    mark.draw(in: body.insetBy(dx: body.width * 0.2, dy: body.height * 0.2))
                }
            }
        }
        return nil
    }

    private static func letterTile(_ agent: String) -> NSImage {
        let palette: [UInt32] = [0x6E5236, 0xB45309, 0x7A4F26, 0x3B6EA5, 0x8E4B8B]
        let fill = tvColor(palette[agent.unicodeScalars.reduce(0) { $0 + Int($1.value) } % palette.count])
        let letter = String(agent.prefix(1)).uppercased() as NSString
        return tile(fill: fill, edge: nil) { body in
            let attrs: [NSAttributedString.Key: Any] = [
                .font: NSFont.systemFont(ofSize: body.height * 0.5, weight: .semibold),
                .foregroundColor: NSColor.white,
            ]
            let size = letter.size(withAttributes: attrs)
            letter.draw(at: NSPoint(x: body.midX - size.width / 2, y: body.midY - size.height / 2), withAttributes: attrs)
        }
    }

    private static func tile(fill: NSColor, edge: NSColor?, content: @escaping (NSRect) -> Void) -> NSImage {
        NSImage(size: NSSize(width: 64, height: 64), flipped: false) { rect in
            let body = rect.insetBy(dx: rect.width * 0.1, dy: rect.height * 0.1)
            let path = NSBezierPath(roundedRect: body, xRadius: body.width * 0.225, yRadius: body.height * 0.225)
            fill.setFill()
            path.fill()
            if let edge {
                edge.setStroke()
                path.lineWidth = 1
                path.stroke()
            }
            content(body)
            return true
        }
    }
}

// ============================================================================
// Expanded Floating Session Monitor Panel (WebKit HUD — Perched Mascot Shell)
// ============================================================================

private final class FirstMouseHudWebView: WKWebView {
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
}

private final class WeakHudHandler: NSObject, WKScriptMessageHandler {
    weak var owner: LiveMonitorContentView?
    init(owner: LiveMonitorContentView) { self.owner = owner }
    func userContentController(_ controller: WKUserContentController, didReceive item: WKScriptMessage) {
        owner?.handleBridge(item)
    }
}

final class LiveMonitorContentView: NSView, WKNavigationDelegate {
    var onCollapse: (() -> Void)?
    var onOpenMain: (() -> Void)?
    var onOpenCatchup: (() -> Void)?
    var onDismissReturnBanner: (() -> Void)?
    var onDragPanel: (() -> Void)?
    var onToggleMute: (() -> Void)?
    var onAckAll: (() -> Void)?
    var onAckSession: ((String) -> Void)?
    var onJumpSession: ((LiveSessionDTO) -> Void)?
    var onConfigureClaudeHook: (() -> Void)?
    var onMascotChanged: ((String) -> Void)?
    var onThemeChanged: ((String) -> Void)?
    var onPreferredHeightChanged: ((CGFloat) -> Void)?

    static let panelWidth: CGFloat = 416
    static let minPanelHeight: CGFloat = 246
    static let maxPanelHeight: CGFloat = 580

    private var hudWebView: FirstMouseHudWebView!
    private var isReady = false
    private var lastSnapshot: LiveSnapshotDTO?
    private var lastMuted = false
    private var lastIssue: String?
    private var lastMascot = "farmer"
    private var lastTheme = "wheat"
    private var lastReturnAwayMinutes: Int = 0

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
        layer?.backgroundColor = NSColor.clear.cgColor

        let cfg = WKWebViewConfiguration()
        cfg.userContentController.add(WeakHudHandler(owner: self), name: "liveHud")
        hudWebView = FirstMouseHudWebView(frame: bounds, configuration: cfg)
        hudWebView.navigationDelegate = self
        hudWebView.setValue(false, forKey: "drawsBackground")
        hudWebView.autoresizingMask = [.width, .height]
        addSubview(hudWebView)
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

    func load(baseURL: URL) {
        guard let url = URL(string: "/live-hud.html", relativeTo: baseURL) else { return }
        isReady = false
        hudWebView.load(URLRequest(url: url))
    }

    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
        isReady = true
        pushPayload()
    }

    func update(
        snapshot: LiveSnapshotDTO?,
        muted: Bool,
        issue: String? = nil,
        mascot: String? = nil,
        theme: String? = nil,
        returnAwayMinutes: Int? = nil
    ) {
        lastSnapshot = snapshot
        lastMuted = muted
        lastIssue = issue
        if let mascot { lastMascot = mascot }
        if let theme { lastTheme = theme }
        if let returnAwayMinutes { lastReturnAwayMinutes = returnAwayMinutes }
        if isReady { pushPayload() }
    }

    private func pushPayload() {
        var dict: [String: Any] = [
            "muted": lastMuted,
            "mascot": lastMascot,
            "theme": lastTheme,
            "return_away_minutes": lastReturnAwayMinutes,
        ]
        dict["issue"] = lastIssue ?? NSNull()
        if let snap = lastSnapshot,
           let snapData = try? JSONEncoder().encode(snap),
           let snapObj = try? JSONSerialization.jsonObject(with: snapData) {
            dict["snapshot"] = snapObj
        } else {
            dict["snapshot"] = NSNull()
        }
        guard let data = try? JSONSerialization.data(withJSONObject: dict),
              let json = String(data: data, encoding: .utf8) else { return }
        hudWebView.evaluateJavaScript("window.__tvApplyLivePayload && window.__tvApplyLivePayload(\(json));", completionHandler: nil)
    }

    fileprivate func handleBridge(_ item: WKScriptMessage) {
        guard let body = item.body as? [String: Any],
              let cmd = body["cmd"] as? String else { return }
        switch cmd {
        case "collapse":
            onCollapse?()
        case "openMain":
            onOpenMain?()
        case "openCatchup":
            lastReturnAwayMinutes = 0
            onOpenCatchup?()
        case "dismissReturnBanner":
            lastReturnAwayMinutes = 0
            onDismissReturnBanner?()
        case "jumpSession":
            if let sid = body["session_id"] as? String,
               let sess = lastSnapshot?.sessions.first(where: { $0.session_id == sid }) {
                onJumpSession?(sess)
            }
        case "drag":
            onDragPanel?()
        case "toggleMute":
            onToggleMute?()
        case "ackAll":
            onAckAll?()
        case "ack":
            if let sid = body["session_id"] as? String {
                onAckSession?(sid)
            }
        case "configureHook":
            onConfigureClaudeHook?()
        case "setMascot":
            if let m = body["mascot"] as? String {
                lastMascot = m
                onMascotChanged?(m)
            }
        case "setTheme":
            if let t = body["theme"] as? String {
                lastTheme = t
                onThemeChanged?(t)
            }
        case "resize":
            if let hNum = body["height"] as? Double {
                let clamped = min(Self.maxPanelHeight, max(Self.minPanelHeight, CGFloat(ceil(hNum))))
                onPreferredHeightChanged?(clamped)
            }
        default:
            break
        }
    }
}
