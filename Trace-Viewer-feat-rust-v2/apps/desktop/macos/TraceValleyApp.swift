import AppKit
import CoreGraphics
import Foundation
import ServiceManagement
import UserNotifications
import WebKit

// ============================================================================
// Frameless Borderless Resizable Window (No native macOS grey titlebar chrome)
// ============================================================================

final class FramelessDesktopWindow: NSWindow {
    override var canBecomeKey: Bool { true }
    override var canBecomeMain: Bool { true }
}

// ============================================================================
// Always-Alive Floating Desktop Mascot Pill (Warm Ceramic Stardew Aesthetic)
// ============================================================================

final class MascotPanel: NSPanel {
    override var canBecomeKey: Bool { false }
    override var canBecomeMain: Bool { false }
}

private struct PixelSprite20 {
    let palette: [Character: UInt32]
    let rows: [String]
}

private func mascotSprite20(_ kind: String) -> PixelSprite20 {
    switch kind {
    case "shiba":
        return PixelSprite20(
            palette: [
                "O": 0x4E2910, "D": 0xC67322, "M": 0xE59437, "H": 0xF5B559,
                "P": 0xF7B8A2, "C": 0xFFF5DF, "E": 0x261409, "W": 0xFFFFFF,
                "B": 0xF3988E, "R": 0xC94422, "r": 0x9F2E14, "G": 0xFAD04B, "g": 0xFFF6C2,
            ],
            rows: [
                "....................",
                "...OO..........OO...",
                "..OMMO........OMMO..",
                "..OMPMO......OMPMO..",
                "..OMPMOOOOOOOOOMMO..",
                "..OMMMHHHHHHHHMMMO..",
                "..OMHHMMMMMMMMHHMO..",
                ".OMMMMMMMCCMMMMMMMO.",
                ".OMMMCEMMMMMMECMMMO.",
                ".OMMMCEWMMMMCEWMMMO.",
                ".OMMBCCCCCCCCCCCMMO.",
                ".OCCBCCCCEECCCCBCCO.",
                "..OCCCCCCOOCCCCCCO..",
                "...OCCCCCCCCCCCCO...",
                "...OORRRRRRRRRROO...",
                "..ORRRrrGGggrrRRRO..",
                "..OCORrrGGGGrrROCO..",
                "...OOORRRRRRRROOO...",
                "....OCCO....OCCO....",
                ".....OO......OO.....",
            ]
        )
    case "cat":
        return PixelSprite20(
            palette: [
                "O": 0x171520, "K": 0x2B2838, "S": 0x413D54, "P": 0xF299A8,
                "Y": 0xFACC15, "y": 0xFEF08A, "W": 0xFFFFFF, "B": 0xE07A8B,
                "G": 0x2D7A36, "L": 0x52AD52, "D": 0x1E5625, "A": 0xF8D254,
            ],
            rows: [
                "....................",
                "...OO..........OO...",
                "..OKKO........OKKO..",
                "..OKPKO......OKPKO..",
                "..OKPKOOOOOOOOOKKO..",
                "..OKKKSSSSSSSSKKKO..",
                "..OKSSKKKKKKKKSSKO..",
                ".OKKKKKKKKKKKKKKKKO.",
                ".OKKKYWKKKKKKYWKKKO.",
                ".OKKKyOKKKKKKyOKKKO.",
                ".OKKBKKKKPPKKKKBKKO.",
                ".OKKKKKKKOOKKKKKKKO.",
                "..OKKKKKKKKKKKKKKO..",
                "...OOOKKKKKKKKOOO...",
                "...OOGGLLLLLLGGOO...",
                "..OGGGDDGAAGDDGGGO..",
                "..OKOGDDGAAGDDGOKO..",
                "...OOOGGGGGGGGOOO...",
                "....OKKO....OKKO....",
                ".....OO......OO.....",
            ]
        )
    case "bot":
        return PixelSprite20(
            palette: [
                "O": 0x263242, "A": 0xFACC15, "a": 0xFEF08A, "M": 0x566D87,
                "H": 0x7E97B3, "D": 0x3D4F65, "V": 0x172333, "v": 0x223349,
                "C": 0x5EEAD4, "W": 0xFFFFFF, "B": 0xF49A8E, "G": 0x4ADE80, "E": 0xD99A2E,
            ],
            rows: [
                "........OO..........",
                ".......OAaO.........",
                "........OO..........",
                "....OOOOOOOOOOOO....",
                "...OHHHHHHHHHHHHO...",
                "..OHMMMMMMMMMMMMHO..",
                "..OMOVVVVVVVVVVOMO..",
                ".OOMOVvVVVVVVvVOMOO.",
                ".OEOVVCCWVVCCWVVEO..",
                ".OEOVVCCVVVCCVVVEO..",
                ".OOMOVBVVVVVVBVMOO..",
                "..OMOVVVVvvVVVVOMO..",
                "..ODMMMMMMMMMMMMDO..",
                "...OODDDDDDDDDDOO...",
                "...OOMMHHHHHHMMOO...",
                "..OMMDMMGAAGMMDMDO..",
                "..OMMDMMGAGGMMDMDO..",
                "...OODDDDDDDDDDOO...",
                "....ODDO....ODDO....",
                ".....OO......OO.....",
            ]
        )
    default:
        return PixelSprite20(
            palette: [
                "O": 0x4A2A12, "H": 0xF8DA74, "S": 0xE2AF3C, "D": 0xBA801F,
                "R": 0xC84B24, "r": 0x993214, "F": 0xF8CFA2, "f": 0xE5B282,
                "E": 0x2B180B, "W": 0xFFFFFF, "B": 0xF2998D, "K": 0xFFF5DE,
                "U": 0x4176AD, "u": 0x2D5885, "L": 0x5F96CC, "G": 0xF9D562, "T": 0x5C3418,
            ],
            rows: [
                "....................",
                ".....OOOOOOOOOO.....",
                "....OHHHHHHHSSSO....",
                "...OHHSSSSSSSSSSO...",
                "...ORRRRRRRRRRRRO...",
                ".OODDDDDDDDDDDDDDOO.",
                "OSSSSSSSSSSSSSSSSSSO",
                ".OODDDDDDDDDDDDDDOO.",
                "...OFFFFFFFFFFFFO...",
                "...OFFEWFFFFEWFFO...",
                "...OFFEFFFFFFEFFO...",
                "...OFBFFFFFFFFBFO...",
                "....OfFFFrrFFFFO....",
                "....OOOKRRRRKOOO....",
                "...OKKOUrRRrUOKKO...",
                "...OKKOGLLLLGOKKO...",
                "....OOOUUUUUUOOO....",
                "....OuuUUUUUUuuO....",
                "....OTTO....OTTO....",
                ".....OO......OO.....",
            ]
        )
    }
}

final class MascotCanvasView: NSView {
    var mascotKind: String = "farmer" { didSet { needsDisplay = true } }
    var themeKind: String = "wheat" { didSet { needsDisplay = true } }
    var badgeCount: Int = 0 { didSet { refreshVisualState(animated: true) } }
    var live = LiveCapsule() {
        didSet {
            if live != oldValue || live.leadTitle != oldValue.leadTitle || live.leadSubtitle != oldValue.leadSubtitle {
                refreshVisualState(animated: true)
            }
        }
    }
    var panelExpanded: Bool = false { didSet { needsDisplay = true } }
    var hovered: Bool = false { didSet { needsDisplay = true } }
    var pressed: Bool = false { didSet { needsDisplay = true } }

    var onClick: (() -> Void)?
    var onDoubleClick: (() -> Void)?
    var onContextMenu: ((NSEvent) -> Void)?
    var onPositionChanged: ((NSPoint) -> Void)?
    var onPreferredSizeChanged: ((NSSize, Bool) -> Void)?

    private var dragStartScreen: NSPoint = .zero
    private var winStartOrigin: NSPoint = .zero
    private var moved: Bool = false
    private var dragSamples: [(pt: NSPoint, t: TimeInterval)] = []
    private var tracking: NSTrackingArea?
    private var pulsePhase: CGFloat = 0
    private var pulseTimer: Timer?
    private var lastReportedSize: NSSize = .zero

    // Outer frame leaves 10pt shadow margin + 27pt top perch room for the perched pixel mascot.
    static let shadowPad: CGFloat = 10
    static let perchRoom: CGFloat = 27
    static let quietBodyHeight: CGFloat = 44
    static let activeBodyHeight: CGFloat = 38
    static let waitingBodyHeight: CGFloat = 54
    static let pillHeight: CGFloat = quietBodyHeight + shadowPad * 2
    static let logoSize: CGFloat = 28
    static let logoStep: CGFloat = 20
    static func logoStackWidth(_ count: Int) -> CGFloat { count == 0 ? 0 : logoSize + CGFloat(count - 1) * logoStep }

    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

    private func updatePulseTimer() {
        let shouldPulse = (live.tone == .waiting || live.tone == .working)
            && !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
        if shouldPulse && pulseTimer == nil {
            let t = Timer.scheduledTimer(withTimeInterval: 0.05, repeats: true) { [weak self] _ in
                guard let self else { return }
                self.pulsePhase = (self.pulsePhase + 0.16).truncatingRemainder(dividingBy: .pi * 2)
                self.needsDisplay = true
            }
            RunLoop.main.add(t, forMode: .common)
            pulseTimer = t
        } else if !shouldPulse, let t = pulseTimer {
            t.invalidate()
            pulseTimer = nil
            pulsePhase = 0
        }
    }

    func preferredPillSize() -> NSSize {
        if live.tone == .waiting {
            return NSSize(width: 264 + Self.shadowPad * 2, height: Self.waitingBodyHeight + Self.perchRoom + Self.shadowPad * 2)
        }
        guard let text = live.text else {
            return NSSize(width: Self.quietBodyHeight + Self.shadowPad * 2, height: Self.pillHeight)
        }
        let attrs: [NSAttributedString.Key: Any] = [
            .font: NSFont.monospacedDigitSystemFont(ofSize: 12.5, weight: .semibold),
        ]
        let textW = ceil((text as NSString).size(withAttributes: attrs).width)
        let logosW = Self.logoStackWidth(live.agents.count)
        let leftBlock: CGFloat = logosW > 0 ? (8 + logosW + 5) : 13
        let rightIndicator: CGFloat = (live.tone == .working) ? (8 + 11) : (live.tone == .done ? (7 + 10) : 0)
        let bodyW = min(280, max(108, ceil(leftBlock + textW + rightIndicator + 13)))
        return NSSize(width: bodyW + Self.shadowPad * 2, height: Self.activeBodyHeight + Self.perchRoom + Self.shadowPad * 2)
    }

    func refreshVisualState(animated: Bool) {
        updatePulseTimer()
        needsDisplay = true
        let sz = preferredPillSize()
        if abs(sz.width - lastReportedSize.width) > 0.5 || abs(sz.height - lastReportedSize.height) > 0.5 {
            lastReportedSize = sz
            onPreferredSizeChanged?(sz, animated)
        }
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        if let t = tracking { removeTrackingArea(t) }
        let area = NSTrackingArea(
            rect: bounds,
            options: [.mouseEnteredAndExited, .activeAlways, .inVisibleRect],
            owner: self,
            userInfo: nil
        )
        addTrackingArea(area)
        tracking = area
    }

    override func mouseEntered(with event: NSEvent) {
        hovered = true
        NSCursor.pointingHand.set()
    }

    override func mouseExited(with event: NSEvent) {
        hovered = false
        pressed = false
        NSCursor.arrow.set()
    }

    override func mouseDown(with event: NSEvent) {
        guard let win = window else { return }
        pressed = true
        dragStartScreen = NSEvent.mouseLocation
        winStartOrigin = win.frame.origin
        moved = false
        dragSamples = [(dragStartScreen, event.timestamp)]
    }

    override func mouseDragged(with event: NSEvent) {
        guard let win = window else { return }
        let cur = NSEvent.mouseLocation
        let dx = cur.x - dragStartScreen.x
        let dy = cur.y - dragStartScreen.y
        if hypot(dx, dy) > 6 { moved = true }
        dragSamples.append((cur, event.timestamp))
        if dragSamples.count > 6 { dragSamples.removeFirst() }
        win.setFrameOrigin(NSPoint(x: winStartOrigin.x + dx, y: winStartOrigin.y + dy))
    }

    override func mouseUp(with event: NSEvent) {
        pressed = false
        if moved, let win = window {
            var target = win.frame.origin
            if dragSamples.count >= 2,
               let first = dragSamples.first,
               let last = dragSamples.last {
                let dt = last.t - first.t
                if dt > 0.005 && dt < 0.25 {
                    let vx = (last.pt.x - first.pt.x) / CGFloat(dt)
                    let vy = (last.pt.y - first.pt.y) / CGFloat(dt)
                    let decel: CGFloat = 0.990
                    let factor = decel / (1.0 - decel) / 1000.0
                    target.x += max(-220, min(220, vx * factor))
                    target.y += max(-220, min(220, vy * factor))
                }
            }
            let frames = NSScreen.screens.map(\.visibleFrame)
            if !frames.isEmpty {
                let fallback = (win.screen ?? NSScreen.main ?? NSScreen.screens.first)?.visibleFrame ?? frames[0]
                let vis = bestVisibleFrame(for: NSRect(origin: target, size: win.frame.size), in: frames, fallback: fallback)
                target = clampMascotOrigin(target, size: win.frame.size, in: vis, pad: 4)
            }
            let destFrame = NSRect(origin: target, size: win.frame.size)
            if NSWorkspace.shared.accessibilityDisplayShouldReduceMotion {
                win.setFrameOrigin(target)
            } else {
                NSAnimationContext.runAnimationGroup { ctx in
                    ctx.duration = 0.26
                    ctx.timingFunction = CAMediaTimingFunction(controlPoints: 0.22, 1.0, 0.36, 1.0)
                    win.animator().setFrame(destFrame, display: true)
                }
            }
            onPositionChanged?(target)
        } else if !moved {
            if event.clickCount >= 2 {
                onDoubleClick?()
            } else {
                onClick?()
            }
        }
    }

    override func rightMouseDown(with event: NSEvent) {
        onContextMenu?(event)
    }

    override func draw(_ dirtyRect: NSRect) {
        NSColor.clear.setFill()
        dirtyRect.fill()

        guard let ctx = NSGraphicsContext.current?.cgContext else { return }
        let pad = Self.shadowPad
        let lift: CGFloat = pressed ? -0.8 : (hovered ? 1.0 : 0.0)

        let cardBg: NSColor
        let cardEdge: NSColor
        let titleInk: NSColor
        let subInk: NSColor
        let cadenceCol: NSColor
        let doneCol: NSColor
        let urgentCol: NSColor
        switch themeKind {
        case "pine":
            cardBg = tvColor(0x1D382B, 0.98)
            cardEdge = tvColor(0xFFFFFF, hovered || panelExpanded ? 0.28 : 0.16)
            titleInk = tvColor(0xF3F8F4)
            subInk = tvColor(0xA7C2B2)
            cadenceCol = tvColor(0xA3E6B8)
            doneCol = tvColor(0xA3E6B8)
            urgentCol = tvColor(0xD94E1A)
        case "espresso":
            cardBg = tvColor(0x221D18, 0.98)
            cardEdge = tvColor(0xFFE2B8, hovered || panelExpanded ? 0.28 : 0.16)
            titleInk = tvColor(0xF5EDE2)
            subInk = tvColor(0xB5A594)
            cadenceCol = tvColor(0x4ADE80)
            doneCol = tvColor(0xFBBF24)
            urgentCol = tvColor(0xFF7A45)
        default:
            cardBg = tvColor(0xFFFBF2, 0.985)
            cardEdge = tvColor(0x5C3A16, hovered || panelExpanded ? 0.36 : 0.22)
            titleInk = tvColor(0x24160A)
            subInk = tvColor(0x654C34)
            cadenceCol = tvColor(0x257A3E)
            doneCol = tvColor(0xB87308)
            urgentCol = tvColor(0xD44C1C)
        }

        let isQuiet = (live.text == nil && live.tone == .quiet)
        let bodyH: CGFloat = (live.tone == .waiting) ? Self.waitingBodyHeight : (isQuiet ? Self.quietBodyHeight : Self.activeBodyHeight)
        let bodyRect = CGRect(
            x: pad,
            y: pad + lift,
            width: bounds.width - pad * 2,
            height: bodyH
        )
        let corner: CGFloat = isQuiet ? 13 : (live.tone == .waiting ? 12 : 11)
        let bodyPath = CGPath(roundedRect: bodyRect, cornerWidth: corner, cornerHeight: corner, transform: nil)

        // 1. Soft diffused shadow + sculpted card surface
        ctx.saveGState()
        ctx.setShadow(
            offset: CGSize(width: 0, height: pressed ? -1.5 : (hovered ? -5 : -3.5)),
            blur: pressed ? 5 : (hovered ? 13 : 10),
            color: tvColor(0x181008, themeKind == "espresso" ? 0.45 : 0.20).cgColor
        )
        ctx.addPath(bodyPath)
        ctx.setFillColor(cardBg.cgColor)
        ctx.fillPath()
        ctx.restoreGState()

        // 2. Top rim for waiting state (persimmon accent rim)
        if live.tone == .waiting {
            ctx.saveGState()
            ctx.addPath(bodyPath)
            ctx.clip()
            ctx.setFillColor(urgentCol.cgColor)
            ctx.fill(CGRect(x: bodyRect.minX, y: bodyRect.maxY - 3.5, width: bodyRect.width, height: 3.5))
            ctx.restoreGState()
        }

        // 3. Hairline outer edge
        ctx.saveGState()
        ctx.addPath(bodyPath)
        ctx.setStrokeColor((live.tone == .waiting ? urgentCol.withAlphaComponent(0.55) : cardEdge).cgColor)
        ctx.setLineWidth(1.0)
        ctx.strokePath()
        ctx.restoreGState()

        let sprite = mascotSprite20(mascotKind)
        let bob: CGFloat = (!NSWorkspace.shared.accessibilityDisplayShouldReduceMotion && (live.tone == .working || live.tone == .waiting))
            ? sin(pulsePhase) * 1.1
            : 0

        if isQuiet {
            // Centered mascot medallion when completely idle
            let px: CGFloat = 1.6
            let sz = 20 * px
            drawSprite(sprite, px: px, ox: round(bodyRect.midX - sz * 0.5), oy: round(bodyRect.midY - sz * 0.5), in: ctx)
            if badgeCount > 0 {
                let d: CGFloat = 8
                let dotRect = CGRect(x: bodyRect.maxX - d - 3, y: bodyRect.maxY - d - 3, width: d, height: d)
                ctx.setFillColor(urgentCol.cgColor)
                ctx.fillEllipse(in: dotRect)
            }
            return
        }

        // 4. Perched pixel mascot resting cleanly on top-left rim (boots flush on top border)
        let px: CGFloat = 1.45
        let mascotX = round(bodyRect.minX + 12)
        let mascotY = round(bodyRect.maxY - 1.5 + bob)
        ctx.saveGState()
        ctx.setShadow(offset: CGSize(width: 0, height: -2), blur: 3.5, color: tvColor(0x000000, 0.16).cgColor)
        drawSprite(sprite, px: px, ox: mascotX, oy: mascotY, in: ctx)
        ctx.restoreGState()

        if live.tone == .waiting {
            // Perched speech flag next to mascot ("Codex 等你")
            let flagText = (live.leadAgentLabel ?? "等你确认") as NSString
            let flagAttrs: [NSAttributedString.Key: Any] = [
                .font: NSFont.systemFont(ofSize: 10.5, weight: .semibold),
                .foregroundColor: NSColor.white,
            ]
            let fsz = flagText.size(withAttributes: flagAttrs)
            let flagRect = CGRect(x: mascotX + 33, y: bodyRect.maxY + 4, width: ceil(fsz.width) + 14, height: 18)
            let flagPath = CGPath(roundedRect: flagRect, cornerWidth: 5.5, cornerHeight: 5.5, transform: nil)
            ctx.saveGState()
            ctx.setFillColor(urgentCol.cgColor)
            ctx.addPath(flagPath)
            ctx.fillPath()
            ctx.restoreGState()
            flagText.draw(at: NSPoint(x: flagRect.minX + 7, y: flagRect.midY - fsz.height * 0.5 + 0.5), withAttributes: flagAttrs)

            // Card interior: direct native app icon on left + 2-line task & prompt
            let tileRect = CGRect(x: bodyRect.minX + 8, y: round(bodyRect.midY - 18), width: 34, height: 34)
            drawAgentMark(agent: live.agents.first ?? "codex", in: tileRect, backing: nil, ctx: ctx)

            let tx = tileRect.maxX + 7
            let availW = bodyRect.maxX - tx - 12
            let pStyle = NSMutableParagraphStyle()
            pStyle.lineBreakMode = .byTruncatingTail

            let t1 = (live.leadTitle ?? "需要你确认") as NSString
            t1.draw(
                in: NSRect(x: tx, y: bodyRect.midY - 0.5, width: availW, height: 16),
                withAttributes: [
                    .font: NSFont.systemFont(ofSize: 12.5, weight: .semibold),
                    .foregroundColor: titleInk,
                    .paragraphStyle: pStyle,
                ]
            )
            let t2 = (live.leadSubtitle ?? (live.text ?? "等待输入")) as NSString
            t2.draw(
                in: NSRect(x: tx, y: bodyRect.midY - 16.5, width: availW, height: 15),
                withAttributes: [
                    .font: NSFont.systemFont(ofSize: 11.2, weight: .regular),
                    .foregroundColor: subInk,
                    .paragraphStyle: pStyle,
                ]
            )
            return
        }

        // 5. Symmetrical compact working / done pill: [Agent icon(s)] [Status text] [Cadence / Check]
        let logosW = Self.logoStackWidth(live.agents.count)
        let logosStart = bodyRect.minX + 8
        let stackBacking: NSColor? = live.agents.count > 1 ? cardBg : nil
        for (idx, agent) in live.agents.enumerated().reversed() {
            let rect = CGRect(
                x: logosStart + CGFloat(idx) * Self.logoStep,
                y: round(bodyRect.midY - Self.logoSize * 0.5),
                width: Self.logoSize,
                height: Self.logoSize
            )
            drawAgentMark(agent: agent, in: rect, backing: stackBacking, ctx: ctx)
        }

        let textX = logosW > 0 ? (logosStart + logosW + 5) : (bodyRect.minX + 13)
        let rightSpace: CGFloat = (live.tone == .working) ? 32 : (live.tone == .done ? 30 : 13)
        if let text = live.text {
            let pStyle = NSMutableParagraphStyle()
            pStyle.lineBreakMode = .byTruncatingTail
            let attrs: [NSAttributedString.Key: Any] = [
                .font: NSFont.monospacedDigitSystemFont(ofSize: 12.5, weight: .semibold),
                .foregroundColor: titleInk,
                .paragraphStyle: pStyle,
            ]
            let ns = text as NSString
            let sz = ns.size(withAttributes: attrs)
            let availW = max(24, bodyRect.maxX - textX - rightSpace)
            ns.draw(
                in: NSRect(x: textX, y: round(bodyRect.midY - sz.height * 0.5) - 0.5, width: availW, height: ceil(sz.height) + 1),
                withAttributes: attrs
            )
        }

        if live.tone == .working {
            // 3-bar rhythmic live cadence neatly anchored on the right edge
            let baseX = bodyRect.maxX - 13 - 11
            let heights: [CGFloat] = [6, 11, 8]
            let phases: [CGFloat] = [0.0, 1.1, 2.2]
            ctx.saveGState()
            ctx.setFillColor(cadenceCol.cgColor)
            for i in 0..<3 {
                let wave = NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
                    ? 0.85
                    : (0.48 + 0.52 * (0.5 + 0.5 * sin(pulsePhase * 1.4 - phases[i])))
                let bh = max(3.0, heights[i] * wave)
                let bx = baseX + CGFloat(i) * 4.2
                let by = bodyRect.midY - bh * 0.5
                let bar = CGPath(roundedRect: CGRect(x: bx, y: by, width: 2.2, height: bh), cornerWidth: 1.1, cornerHeight: 1.1, transform: nil)
                ctx.addPath(bar)
                ctx.fillPath()
            }
            ctx.restoreGState()
        } else if live.tone == .done {
            // Crisp minimal completion checkmark on the right edge
            let cx = bodyRect.maxX - 13 - 10
            let cy = bodyRect.midY
            ctx.saveGState()
            ctx.setStrokeColor(doneCol.cgColor)
            ctx.setLineWidth(1.8)
            ctx.setLineCap(.round)
            ctx.setLineJoin(.round)
            ctx.move(to: CGPoint(x: cx + 1.0, y: cy + 0.2))
            ctx.addLine(to: CGPoint(x: cx + 3.8, y: cy - 2.8))
            ctx.addLine(to: CGPoint(x: cx + 9.2, y: cy + 3.2))
            ctx.strokePath()
            ctx.restoreGState()
        }
    }

    private func drawSprite(_ sprite: PixelSprite20, px: CGFloat, ox: CGFloat, oy: CGFloat, in ctx: CGContext) {
        ctx.saveGState()
        ctx.setShouldAntialias(false)
        for (rowIdx, row) in sprite.rows.enumerated() {
            for (colIdx, ch) in row.enumerated() {
                guard let hex = sprite.palette[ch] else { continue }
                ctx.setFillColor(tvColor(hex).cgColor)
                let drawY = oy + CGFloat(19 - rowIdx) * px
                ctx.fill(CGRect(x: ox + CGFloat(colIdx) * px, y: drawY, width: px, height: px))
            }
        }
        ctx.restoreGState()
    }

    /// Draws the agent's native macOS icon directly (no extra box-inside-box frame).
    /// When overlapping multiple icons, adds a subtle card-background knockout behind each tile.
    private func drawAgentMark(agent: String, in rect: CGRect, backing: NSColor?, ctx: CGContext) {
        if let backing {
            ctx.saveGState()
            let maskRect = rect.insetBy(dx: rect.width * 0.08, dy: rect.height * 0.08)
            let maskPath = CGPath(roundedRect: maskRect, cornerWidth: maskRect.width * 0.24, cornerHeight: maskRect.height * 0.24, transform: nil)
            ctx.setFillColor(backing.cgColor)
            ctx.addPath(maskPath)
            ctx.fillPath()
            ctx.restoreGState()
        }
        AgentLogo.image(for: agent).draw(in: rect)
    }
}

// ============================================================================
// Main App Controller
// ============================================================================

@main
final class TraceValleyApp: NSObject, NSApplicationDelegate, NSWindowDelegate, WKNavigationDelegate, WKScriptMessageHandler, UNUserNotificationCenterDelegate {
    private var window: FramelessDesktopWindow!
    private var mascotPanel: MascotPanel!
    private var mascotView: MascotCanvasView!
    private var livePanel: LiveMonitorPanel!
    private var liveContentView: LiveMonitorContentView!
    private var livePollTimer: Timer?
    private var idlePollTimer: Timer?
    private var idleTracker = IdleReturnTracker(thresholdSeconds: 600)
    private var pendingReturnAwayMinutes: Int = 0
    private var liveInbox = LiveInbox()
    private var latestSnapshot: LiveSnapshotDTO? { liveInbox.latest }
    private var liveRequestPending = false
    private var liveIssue: String?
    private var isLiveMuted: Bool = false
    private var isLivePanelVisible: Bool = false
    private var liveAnchorRight: Bool = true
    private var liveAnchorTop: Bool = false
    private var hudTheme: String = "wheat"
    private var statusItem: NSStatusItem?
    private var webView: WKWebView!
    private var server: Process?
    private var outputPipe: Pipe?
    private var errorPipe: Pipe?
    private var outputBuffer = Data()
    private var errorBuffer = Data()
    private var loadedURL: URL?
    private var isPinned: Bool = false
    private var isMascotVisible: Bool = true
    private var windowFoldMenuItem: NSMenuItem?
    private var windowPinMenuItem: NSMenuItem?
    private var windowMascotMenuItem: NSMenuItem?

    static func main() {
        let app = NSApplication.shared
        let delegate = TraceValleyApp()
        app.delegate = delegate
        app.run()
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        NSApp.setActivationPolicy(.regular)
        if let icnsURL = Bundle.main.resourceURL?.appendingPathComponent("AppIcon.icns"),
           let appIcon = NSImage(contentsOf: icnsURL) {
            NSApp.applicationIconImage = appIcon
        }
        setupMainMenu()

        let ud = UserDefaults.standard
        let savedIdleSecs = ud.object(forKey: "tv_return_idle_secs") != nil
            ? ud.double(forKey: "tv_return_idle_secs")
            : 600.0
        idleTracker = IdleReturnTracker(thresholdSeconds: savedIdleSecs)
        let idleMinInt = Int(round(savedIdleSecs / 60.0))

        let cfg = WKWebViewConfiguration()
        cfg.userContentController.add(self, name: "desktop")
        let nativeFlagScript = WKUserScript(
            source: "window.__TV_NATIVE_MAC = true; window.__TV_RETURN_IDLE_MIN = \(idleMinInt); document.documentElement.classList.add('tv-native-mac');",
            injectionTime: .atDocumentStart,
            forMainFrameOnly: true
        )
        cfg.userContentController.addUserScript(nativeFlagScript)
        webView = WKWebView(frame: .zero, configuration: cfg)
        webView.navigationDelegate = self
        webView.setValue(false, forKey: "drawsBackground")
        webView.autoresizingMask = [.width, .height]
        // Until the local server answers. The page then shows #boot-splash (ui/index.html, .boot-* in ui/style.css):
        // the same picture in the same place, so the hand-over doesn't jump. Change the two together.
        webView.loadHTMLString(
            """
            <!doctype html><meta charset="utf-8">
            <style>
              body { margin:0; height:100vh; display:grid; place-items:center; background:#F5ECD8; color:#2A1A0E; font-family:-apple-system,BlinkMacSystemFont,"SF Pro Text","PingFang SC","Hiragino Sans GB",sans-serif; -webkit-font-smoothing:antialiased; text-rendering:optimizeLegibility; cursor:default; -webkit-user-select:none; }
              .mark { display:flex; flex-direction:column; align-items:center; }
              img { width:64px; height:64px; border-radius:16px; box-shadow:0 6px 18px rgba(64,38,16,0.16),0 0 0 0.5px rgba(0,0,0,0.08); }
              .title { margin-top:16px; font-family:-apple-system,BlinkMacSystemFont,"SF Pro Display","PingFang SC","Hiragino Sans GB",sans-serif; font-size:20px; font-weight:600; line-height:1.2; letter-spacing:-0.02em; }
              .sub { margin-top:6px; font-size:13px; line-height:20px; color:#725840; }
              .bar { margin-top:18px; width:120px; height:3px; border-radius:2px; background:rgba(112,74,36,0.12); overflow:hidden; }
              .bar i { display:block; width:40%; height:100%; margin-left:30%; border-radius:inherit; background:#4A2E14; animation:sweep 1.4s ease-in-out infinite; }
              @keyframes sweep { from { transform:translateX(-175%); } to { transform:translateX(175%); } }
              @media (prefers-reduced-motion: reduce) { .bar i { animation:none; } }
            </style>
            <body><div class="mark">
              <img alt="" src="data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 36 36'%3E%3Cdefs%3E%3ClinearGradient id='s' x1='0' y1='0' x2='0' y2='1'%3E%3Cstop offset='0' stop-color='%23FFFBF0'/%3E%3Cstop offset='0.55' stop-color='%23FCE3AE'/%3E%3Cstop offset='1' stop-color='%23EEB969'/%3E%3C/linearGradient%3E%3ClinearGradient id='g' x1='0' y1='0' x2='1' y2='1'%3E%3Cstop offset='0' stop-color='%23FFF2A8'/%3E%3Cstop offset='0.55' stop-color='%23F2B643'/%3E%3Cstop offset='1' stop-color='%23C67F1A'/%3E%3C/linearGradient%3E%3C/defs%3E%3Crect width='36' height='36' rx='9' fill='url(%23s)'/%3E%3Cpath d='M0 24 Q10 17 20 21 T36 19 L36 36 L0 36 Z' fill='%234E9650'/%3E%3Cpath d='M0 28 Q13 22 25 26 T36 24 L36 36 L0 36 Z' fill='%23285D30'/%3E%3Cpath d='M4 25 Q14 19 21 22 T32 17' fill='none' stroke='%23FFEBAD' stroke-width='1.5' stroke-linecap='round' opacity='0.85'/%3E%3Cpath d='M18 25 V15.5' stroke='%23FFF2B5' stroke-width='2' stroke-linecap='round'/%3E%3Cpath d='M18 17 C14.5 16.8 11 14 11.4 10.2 C15.2 9.8 18 12.6 18 17 Z' fill='url(%23g)'/%3E%3Cpath d='M18 16 C21 15.6 24.4 13 24 9.5 C20.4 9.4 18 12 18 16 Z' fill='url(%23g)'/%3E%3C/svg%3E">
              <div class="title">Trace Valley</div>
              <div class="sub">正在打开农场…</div>
              <div class="bar"><i></i></div>
            </div></body>
            """,
            baseURL: nil
        )

        let visible = Self.activeVisibleFrame()
        let targetW = min(1420, max(1020, floor(visible.width * 0.91)))
        let targetH = min(900, max(660, floor(visible.height * 0.91)))
        let winOrigin = NSPoint(
            x: round(visible.midX - targetW * 0.5),
            y: round(visible.midY - targetH * 0.5)
        )

        // Frameless continuous-squircle macOS window with warm Stardew parchment canvas
        window = FramelessDesktopWindow(
            contentRect: NSRect(origin: winOrigin, size: NSSize(width: targetW, height: targetH)),
            styleMask: [.borderless, .resizable],
            backing: .buffered,
            defer: false
        )
        window.title = "Trace Valley"
        window.isOpaque = false
        window.backgroundColor = .clear
        window.hasShadow = true
        window.isMovableByWindowBackground = false
        window.minSize = NSSize(width: 980, height: 640)
        window.collectionBehavior = [.managed, .fullScreenAuxiliary]

        let rootContainer = NSView(frame: NSRect(x: 0, y: 0, width: targetW, height: targetH))
        rootContainer.wantsLayer = true
        rootContainer.layer?.cornerRadius = 15
        rootContainer.layer?.cornerCurve = .continuous
        rootContainer.layer?.masksToBounds = true
        rootContainer.layer?.backgroundColor = tvColor(0xF5ECD8).cgColor
        rootContainer.layer?.borderWidth = 1.0
        rootContainer.layer?.borderColor = tvColor(0x7A4F26, 0.24).cgColor

        webView.frame = rootContainer.bounds
        rootContainer.addSubview(webView)

        window.contentView = rootContainer
        window.setFrameOrigin(winOrigin)
        window.delegate = self
        window.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)

        setupFloatingMascot(visible: visible)
        setupLiveMonitorPanel()
        setupNotifications()
        setupMenuBarItem()
        setupIdleReturnMonitor()
        refreshMenus()
        startRustEngine()
    }

    private static func currentVisibleFrames() -> [NSRect] {
        NSScreen.screens.map(\.visibleFrame)
    }

    private static func activeVisibleFrame() -> NSRect {
        let mouse = NSEvent.mouseLocation
        if let hit = NSScreen.screens.first(where: { NSMouseInRect(mouse, $0.frame, false) }) {
            return hit.visibleFrame
        }
        return (NSScreen.main ?? NSScreen.screens.first)?.visibleFrame ?? NSRect(x: 0, y: 0, width: 1380, height: 860)
    }

    private static func savedMascotPosition() -> (origin: NSPoint, width: CGFloat?)? {
        let ud = UserDefaults.standard
        guard ud.object(forKey: "tv_mascot_x") != nil, ud.object(forKey: "tv_mascot_y") != nil else {
            return nil
        }
        let pt = NSPoint(
            x: CGFloat(ud.double(forKey: "tv_mascot_x")),
            y: CGFloat(ud.double(forKey: "tv_mascot_y"))
        )
        let w: CGFloat? = ud.object(forKey: "tv_mascot_w") != nil ? CGFloat(ud.double(forKey: "tv_mascot_w")) : nil
        return (pt, w)
    }

    private static func persistMascotPosition(origin: NSPoint, width: CGFloat) {
        let ud = UserDefaults.standard
        ud.set(Double(origin.x), forKey: "tv_mascot_x")
        ud.set(Double(origin.y), forKey: "tv_mascot_y")
        ud.set(Double(width), forKey: "tv_mascot_w")
    }

    private func setupFloatingMascot(visible: NSRect) {
        let size = NSSize(width: MascotCanvasView.pillHeight, height: MascotCanvasView.pillHeight)
        let ud = UserDefaults.standard
        let saved = Self.savedMascotPosition()
        let origin = resolveMascotOrigin(
            savedOrigin: saved?.origin,
            savedWidth: saved?.width,
            size: size,
            visibleFrames: Self.currentVisibleFrames(),
            fallback: visible,
            pad: 4
        )
        mascotPanel = MascotPanel(
            contentRect: NSRect(origin: origin, size: size),
            styleMask: [.borderless, .nonactivatingPanel],
            backing: .buffered,
            defer: false
        )
        mascotPanel.isOpaque = false
        mascotPanel.backgroundColor = .clear
        mascotPanel.hasShadow = false
        mascotPanel.level = .floating
        mascotPanel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]
        mascotPanel.hidesOnDeactivate = false

        mascotView = MascotCanvasView(frame: NSRect(origin: .zero, size: size))
        mascotView.mascotKind = ud.string(forKey: "tc_mascot") ?? "farmer"
        hudTheme = ud.string(forKey: "tv_hud_theme") ?? "wheat"
        mascotView.themeKind = hudTheme
        mascotView.onClick = { [weak self] in
            self?.toggleLivePanel()
        }
        mascotView.onDoubleClick = { [weak self] in
            self?.setLivePanelVisible(false)
            self?.showMainWindow()
        }
        mascotView.onContextMenu = { [weak self] event in
            guard let self else { return }
            let menu = self.buildQuickMenu(fromMascot: true)
            NSMenu.popUpContextMenu(menu, with: event, for: self.mascotView)
        }
        mascotView.onPositionChanged = { [weak self] point in
            let w = self?.mascotPanel.frame.width ?? MascotCanvasView.pillHeight
            Self.persistMascotPosition(origin: point, width: w)
            if self?.isLivePanelVisible == true {
                self?.positionLivePanelNearMascot(animated: true, destination: point)
            }
        }
        mascotView.onPreferredSizeChanged = { [weak self] newSize, animated in
            self?.resizeFloatingPill(to: newSize, animated: animated)
        }
        mascotPanel.contentView = mascotView
        mascotView.refreshVisualState(animated: false)

        if UserDefaults.standard.object(forKey: "tc_mascot_visible") != nil {
            isMascotVisible = UserDefaults.standard.bool(forKey: "tc_mascot_visible")
        } else {
            isMascotVisible = true
        }
        if isMascotVisible {
            mascotPanel.orderFrontRegardless()
        } else {
            mascotPanel.orderOut(nil)
        }
    }

    private func resizeFloatingPill(to newSize: NSSize, animated: Bool) {
        let cur = mascotPanel.frame
        let vis = bestVisibleFrame(for: cur, in: Self.currentVisibleFrames(), fallback: Self.activeVisibleFrame())
        let pad: CGFloat = 12
        // Anchor right edge when docked on right half of screen; anchor left edge on left half.
        let anchorRight = cur.midX > vis.midX
        var newX = anchorRight ? (cur.maxX - newSize.width) : cur.minX
        newX = min(max(newX, vis.minX + pad), vis.maxX - newSize.width - pad)
        let newY = min(max(cur.minY, vis.minY + pad), vis.maxY - newSize.height - pad)
        let target = NSRect(x: newX, y: newY, width: newSize.width, height: newSize.height)
        if animated && !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion {
            NSAnimationContext.runAnimationGroup { ctx in
                ctx.duration = 0.20
                ctx.timingFunction = CAMediaTimingFunction(controlPoints: 0.22, 1.0, 0.36, 1.0)
                mascotPanel.animator().setFrame(target, display: true)
            }
        } else {
            mascotPanel.setFrame(target, display: true)
        }
        mascotPanel.invalidateShadow()
    }

    private func sfIcon(_ symbolName: String) -> NSImage? {
        guard let img = NSImage(systemSymbolName: symbolName, accessibilityDescription: nil) else {
            return nil
        }
        let cfg = NSImage.SymbolConfiguration(pointSize: 13, weight: .regular)
        return img.withSymbolConfiguration(cfg) ?? img
    }

    private func setupMainMenu() {
        let mainMenu = NSMenu(title: "MainMenu")

        // 1. Trace Valley (App Menu)
        let appMenuItem = NSMenuItem()
        let appMenu = NSMenu(title: "Trace Valley")
        let aboutItem = makeItem("关于 Trace Valley", action: #selector(menuShowAbout))
        appMenu.addItem(aboutItem)
        appMenu.addItem(NSMenuItem.separator())
        appMenu.addItem(makeItem("设置…", action: #selector(menuOpenSettings), keyEquivalent: ","))
        appMenu.addItem(NSMenuItem.separator())
        appMenu.addItem(withTitle: "隐藏 Trace Valley", action: #selector(NSApplication.hide(_:)), keyEquivalent: "h")
        let hideOthers = appMenu.addItem(withTitle: "隐藏其他", action: #selector(NSApplication.hideOtherApplications(_:)), keyEquivalent: "h")
        hideOthers.keyEquivalentModifierMask = [.command, .option]
        appMenu.addItem(withTitle: "全部显示", action: #selector(NSApplication.unhideAllApplications(_:)), keyEquivalent: "")
        appMenu.addItem(NSMenuItem.separator())
        appMenu.addItem(withTitle: "退出 Trace Valley", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q")
        appMenuItem.submenu = appMenu
        mainMenu.addItem(appMenuItem)

        // 2. 编辑 (Edit Menu — ⌘Z / ⌘⇧Z / ⌘X / ⌘C / ⌘V / ⌘A inside borderless WKWebView)
        let editMenuItem = NSMenuItem()
        let editMenu = NSMenu(title: "编辑")
        editMenu.addItem(withTitle: "撤销", action: Selector(("undo:")), keyEquivalent: "z")
        let redoItem = editMenu.addItem(withTitle: "重做", action: Selector(("redo:")), keyEquivalent: "z")
        redoItem.keyEquivalentModifierMask = [.command, .shift]
        editMenu.addItem(NSMenuItem.separator())
        editMenu.addItem(withTitle: "剪切", action: #selector(NSText.cut(_:)), keyEquivalent: "x")
        editMenu.addItem(withTitle: "拷贝", action: #selector(NSText.copy(_:)), keyEquivalent: "c")
        editMenu.addItem(withTitle: "粘贴", action: #selector(NSText.paste(_:)), keyEquivalent: "v")
        editMenu.addItem(withTitle: "全选", action: #selector(NSText.selectAll(_:)), keyEquivalent: "a")
        editMenuItem.submenu = editMenu
        mainMenu.addItem(editMenuItem)

        // 3. 前往 (Go Menu — ⌘1/2/3/4 + ⌘K + ⌘R)
        let goMenuItem = NSMenuItem()
        let goMenu = NSMenu(title: "前往")
        goMenu.addItem(makeItem("农场", action: #selector(menuGoToday), keyEquivalent: "1"))
        goMenu.addItem(makeItem("任务", action: #selector(menuGoTasks), keyEquivalent: "2"))
        goMenu.addItem(makeItem("记忆", action: #selector(menuGoMemory), keyEquivalent: "3"))
        goMenu.addItem(makeItem("社区", action: #selector(menuGoCommunity), keyEquivalent: "4"))
        goMenu.addItem(NSMenuItem.separator())
        goMenu.addItem(makeItem("开工前查记忆", action: #selector(menuQuickRecall), keyEquivalent: "k"))
        goMenu.addItem(makeItem("扫描本机轨迹", action: #selector(menuQuickSync), keyEquivalent: "r"))
        goMenuItem.submenu = goMenu
        mainMenu.addItem(goMenuItem)

        // 4. 窗口 (Window Menu — ⌘W / ⌘M / 窗口置顶 / 显示桌面悬浮宠)
        let windowMenuItem = NSMenuItem()
        let windowMenu = NSMenu(title: "窗口")
        let foldItem = makeItem("收起为桌宠", action: #selector(menuToggleWindow), keyEquivalent: "w")
        windowFoldMenuItem = foldItem
        windowMenu.addItem(foldItem)
        windowMenu.addItem(withTitle: "最小化", action: #selector(NSWindow.performMiniaturize(_:)), keyEquivalent: "m")
        windowMenu.addItem(NSMenuItem.separator())
        let pinItem = makeItem("窗口置顶", action: #selector(menuTogglePin))
        windowPinMenuItem = pinItem
        windowMenu.addItem(pinItem)
        let mascotItem = makeItem("显示桌面悬浮宠", action: #selector(menuToggleMascotVisibility))
        windowMascotMenuItem = mascotItem
        windowMenu.addItem(mascotItem)
        windowMenuItem.submenu = windowMenu
        mainMenu.addItem(windowMenuItem)

        NSApp.mainMenu = mainMenu
    }

    /// 18x18 native macOS vector template image (dual-leaf sprout + subtle valley arc).
    /// Automatically adapts to macOS Light and Dark menu bars via `isTemplate = true`.
    private func makeMenuBarSproutIcon() -> NSImage {
        let img = NSImage(size: NSSize(width: 18, height: 18), flipped: false) { _ in
            NSColor.black.setFill()
            NSColor.black.setStroke()

            // Subtle valley horizon arc at base
            let ground = NSBezierPath()
            ground.move(to: NSPoint(x: 2.5, y: 3.4))
            ground.curve(
                to: NSPoint(x: 15.5, y: 3.4),
                controlPoint1: NSPoint(x: 6.5, y: 5.2),
                controlPoint2: NSPoint(x: 11.5, y: 5.2)
            )
            ground.lineWidth = 1.4
            ground.lineCapStyle = .round
            ground.stroke()

            // Rising stem
            let stem = NSBezierPath()
            stem.move(to: NSPoint(x: 9.0, y: 4.3))
            stem.line(to: NSPoint(x: 9.0, y: 10.2))
            stem.lineWidth = 1.65
            stem.lineCapStyle = .round
            stem.stroke()

            // Left sprout leaf
            let leftLeaf = NSBezierPath()
            leftLeaf.move(to: NSPoint(x: 8.8, y: 8.8))
            leftLeaf.curve(
                to: NSPoint(x: 3.0, y: 13.8),
                controlPoint1: NSPoint(x: 5.4, y: 8.6),
                controlPoint2: NSPoint(x: 3.1, y: 10.6)
            )
            leftLeaf.curve(
                to: NSPoint(x: 8.8, y: 8.8),
                controlPoint1: NSPoint(x: 5.8, y: 14.4),
                controlPoint2: NSPoint(x: 8.5, y: 12.2)
            )
            leftLeaf.close()
            leftLeaf.fill()

            // Right sprout leaf (slightly taller for organic silhouette)
            let rightLeaf = NSBezierPath()
            rightLeaf.move(to: NSPoint(x: 9.1, y: 9.2))
            rightLeaf.curve(
                to: NSPoint(x: 15.2, y: 15.0),
                controlPoint1: NSPoint(x: 9.3, y: 13.0),
                controlPoint2: NSPoint(x: 11.8, y: 15.3)
            )
            rightLeaf.curve(
                to: NSPoint(x: 9.1, y: 9.2),
                controlPoint1: NSPoint(x: 14.9, y: 11.2),
                controlPoint2: NSPoint(x: 12.4, y: 9.0)
            )
            rightLeaf.close()
            rightLeaf.fill()

            return true
        }
        img.isTemplate = true
        return img
    }

    private func setupMenuBarItem() {
        let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.squareLength)
        item.button?.image = makeMenuBarSproutIcon()
        item.button?.imagePosition = .imageOnly
        item.button?.toolTip = "Trace Valley — Let your agent learn from the best agent online."
        item.menu = buildQuickMenu(fromMascot: false)
        statusItem = item
    }

    private func buildQuickMenu(fromMascot: Bool) -> NSMenu {
        let menu = NSMenu()
        menu.autoenablesItems = false

        // Header status row (disabled)
        let headerTitle: String
        if let snap = latestSnapshot, (snap.needs_input_count + snap.working_count + snap.done_count) > 0 {
            var bits: [String] = []
            if snap.needs_input_count > 0 { bits.append("\(snap.needs_input_count) 等你输入") }
            if snap.working_count > 0 { bits.append("\(snap.working_count) 运行中") }
            if snap.done_count > 0 { bits.append("\(snap.done_count) 刚完成") }
            headerTitle = "实时监测 · " + bits.joined(separator: " / ")
        } else {
            let pending = mascotView?.badgeCount ?? 0
            headerTitle = pending > 0 ? "Trace Valley · \(pending) 条待确认" : "Trace Valley"
        }
        let headerItem = NSMenuItem(title: headerTitle, action: nil, keyEquivalent: "")
        headerItem.isEnabled = false
        headerItem.image = sfIcon("leaf.fill")
        menu.addItem(headerItem)
        menu.addItem(NSMenuItem.separator())

        // Primary actions
        menu.addItem(makeItem(
            isLivePanelVisible ? "收起实时监测浮窗" : "展开实时监测浮窗",
            action: #selector(menuToggleLivePanel),
            symbol: "waveform.path.ecg"
        ))
        let winVisible = window?.isVisible ?? true
        menu.addItem(makeItem(
            winVisible ? "收起为桌宠" : "展开主窗口",
            action: #selector(menuToggleWindow),
            keyEquivalent: "w",
            symbol: winVisible ? "arrow.down.right.and.arrow.up.left" : "macwindow"
        ))
        menu.addItem(makeItem(
            "开工前查记忆",
            action: #selector(menuQuickRecall),
            keyEquivalent: "k",
            symbol: "magnifyingglass"
        ))
        menu.addItem(makeItem(
            "立即扫描轨迹",
            action: #selector(menuQuickSync),
            keyEquivalent: "r",
            symbol: "arrow.clockwise"
        ))

        menu.addItem(NSMenuItem.separator())

        // 前往页面 submenu
        let goSub = NSMenu()
        goSub.addItem(makeItem("农场", action: #selector(menuGoToday), keyEquivalent: "1", symbol: "sun.max"))
        goSub.addItem(makeItem("任务", action: #selector(menuGoTasks), keyEquivalent: "2", symbol: "checklist"))
        goSub.addItem(makeItem("记忆", action: #selector(menuGoMemory), keyEquivalent: "3", symbol: "tray.full"))
        goSub.addItem(makeItem("社区（待上线）", action: #selector(menuGoCommunity), keyEquivalent: "4", symbol: "globe.asia.australia"))
        let goRoot = NSMenuItem(title: "前往页面", action: nil, keyEquivalent: "")
        goRoot.image = sfIcon("square.grid.2x2")
        goRoot.submenu = goSub
        menu.addItem(goRoot)

        menu.addItem(NSMenuItem.separator())

        // 更换桌宠形象 submenu
        let mascotSub = NSMenu()
        for (id, name) in [("farmer", "稻草帽农夫"), ("shiba", "像素柴犬"), ("cat", "像素黑猫"), ("bot", "像素小机")] {
            let mi = makeItem(name, action: #selector(menuPickMascot(_:)))
            mi.representedObject = id
            mi.state = (mascotView?.mascotKind == id) ? .on : .off
            mascotSub.addItem(mi)
        }
        let mascotRoot = NSMenuItem(title: "更换桌宠形象", action: nil, keyEquivalent: "")
        mascotRoot.image = sfIcon("sparkles")
        mascotRoot.submenu = mascotSub
        menu.addItem(mascotRoot)

        let themeSub = NSMenu()
        for (id, name) in [("wheat", "麦田暖阳"), ("pine", "松林苔绿"), ("espresso", "琥珀夜灯")] {
            let ti = makeItem(name, action: #selector(menuPickHudTheme(_:)))
            ti.representedObject = id
            ti.state = (hudTheme == id) ? .on : .off
            themeSub.addItem(ti)
        }
        let themeRoot = NSMenuItem(title: "浮窗配色", action: nil, keyEquivalent: "")
        themeRoot.image = sfIcon("paintpalette")
        themeRoot.submenu = themeSub
        menu.addItem(themeRoot)

        let muteItem = makeItem(
            "静音实时提醒",
            action: #selector(menuToggleLiveMute),
            symbol: isLiveMuted ? "bell.slash" : "bell"
        )
        muteItem.state = isLiveMuted ? .on : .off
        menu.addItem(muteItem)

        let pinItem = makeItem(
            "窗口置顶",
            action: #selector(menuTogglePin),
            symbol: isPinned ? "pin.fill" : "pin"
        )
        pinItem.state = isPinned ? .on : .off
        menu.addItem(pinItem)

        if fromMascot {
            menu.addItem(makeItem("暂时隐藏桌宠", action: #selector(menuHideMascot), symbol: "eye.slash"))
        } else {
            let visItem = makeItem(
                "显示桌面悬浮宠",
                action: #selector(menuToggleMascotVisibility),
                symbol: isMascotVisible ? "eye" : "eye.slash"
            )
            visItem.state = isMascotVisible ? .on : .off
            menu.addItem(visItem)
        }

        let loginItem = makeItem(
            "开机自动启动",
            action: #selector(menuToggleLaunchAtLogin),
            symbol: "power.circle"
        )
        loginItem.state = isLaunchAtLoginEnabled ? .on : .off
        menu.addItem(loginItem)

        menu.addItem(NSMenuItem.separator())
        menu.addItem(makeItem("退出 Trace Valley", action: #selector(menuQuit), keyEquivalent: "q", symbol: "power"))
        return menu
    }

    private func makeItem(
        _ title: String,
        action: Selector,
        keyEquivalent: String = "",
        symbol: String? = nil
    ) -> NSMenuItem {
        let item = NSMenuItem(title: title, action: action, keyEquivalent: keyEquivalent)
        item.target = self
        if let symbol {
            item.image = sfIcon(symbol)
        }
        return item
    }

    private func refreshMenus() {
        let winVisible = window?.isVisible ?? true
        windowFoldMenuItem?.title = winVisible ? "收起为桌宠" : "展开主窗口"
        windowPinMenuItem?.state = isPinned ? .on : .off
        windowMascotMenuItem?.state = isMascotVisible ? .on : .off
        statusItem?.menu = buildQuickMenu(fromMascot: false)
    }

    private func setMascotVisible(_ visible: Bool, persist: Bool = true) {
        if !visible && isLivePanelVisible { setLivePanelVisible(false) }
        isMascotVisible = visible
        if persist {
            UserDefaults.standard.set(visible, forKey: "tc_mascot_visible")
        }
        if visible {
            reconcileMascotScreenPosition()
            if !isLivePanelVisible {
                mascotPanel.orderFrontRegardless()
            }
        } else {
            mascotPanel.orderOut(nil)
        }
        refreshMenus()
    }

    private func dispatchWebAction(_ action: String, revealWindow: Bool) {
        if revealWindow {
            showMainWindow()
        }
        let escaped = action.replacingOccurrences(of: "'", with: "\\'")
        webView.evaluateJavaScript(
            "window.__tcDesktopAction && window.__tcDesktopAction('\(escaped)')",
            completionHandler: nil
        )
    }

    private func showMainWindow() {
        let reduceMotion = NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
        if !window.isVisible && !reduceMotion {
            window.alphaValue = 0.0
            window.makeKeyAndOrderFront(nil)
            NSApp.activate(ignoringOtherApps: true)
            NSAnimationContext.runAnimationGroup { ctx in
                ctx.duration = 0.18
                ctx.timingFunction = CAMediaTimingFunction(controlPoints: 0.22, 1.0, 0.36, 1.0)
                window.animator().alphaValue = 1.0
            }
        } else {
            window.alphaValue = 1.0
            window.makeKeyAndOrderFront(nil)
            NSApp.activate(ignoringOtherApps: true)
        }
        refreshMenus()
    }

    private func hideToMascot() {
        let reduceMotion = NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
        if !isMascotVisible {
            isMascotVisible = true
            UserDefaults.standard.set(true, forKey: "tc_mascot_visible")
        }
        if Self.savedMascotPosition() == nil, let winVis = window?.screen?.visibleFrame {
            let pt = resolveMascotOrigin(
                savedOrigin: nil,
                size: mascotPanel.frame.size,
                visibleFrames: Self.currentVisibleFrames(),
                fallback: winVis,
                pad: 4
            )
            mascotPanel.setFrameOrigin(pt)
        } else {
            reconcileMascotScreenPosition()
        }
        if !isLivePanelVisible {
            mascotPanel.orderFrontRegardless()
        }
        if reduceMotion {
            window.orderOut(nil)
            refreshMenus()
        } else {
            NSAnimationContext.runAnimationGroup({ ctx in
                ctx.duration = 0.15
                ctx.timingFunction = CAMediaTimingFunction(name: .easeIn)
                window.animator().alphaValue = 0.0
            }, completionHandler: { [weak self] in
                guard let self else { return }
                self.window.orderOut(nil)
                self.window.alphaValue = 1.0
                self.refreshMenus()
            })
        }
    }

    private func toggleMainWindow() {
        if window.isVisible {
            hideToMascot()
        } else {
            showMainWindow()
        }
    }

    @objc private func menuShowAbout() {
        NSApp.activate(ignoringOtherApps: true)
        let style = NSMutableParagraphStyle()
        style.alignment = .center
        let credits = NSAttributedString(
            string: "Let your agent learn from the best agent online.\n\n本地优先的 AI 协作复盘与经验记忆桌面端",
            attributes: [
                .font: NSFont.systemFont(ofSize: 12),
                .foregroundColor: NSColor.secondaryLabelColor,
                .paragraphStyle: style,
            ]
        )
        var opts: [NSApplication.AboutPanelOptionKey: Any] = [
            .applicationName: "Trace Valley",
            .credits: credits,
        ]
        if let icon = NSApp.applicationIconImage {
            opts[.applicationIcon] = icon
        }
        NSApp.orderFrontStandardAboutPanel(options: opts)
    }

    @objc private func menuToggleWindow() { toggleMainWindow() }
    @objc private func menuGoToday() { dispatchWebAction("goto:today", revealWindow: true) }
    @objc private func menuGoTasks() { dispatchWebAction("goto:tasks", revealWindow: true) }
    @objc private func menuGoMemory() { dispatchWebAction("goto:memory", revealWindow: true) }
    @objc private func menuGoCommunity() { dispatchWebAction("goto:community", revealWindow: true) }
    @objc private func menuQuickRecall() { dispatchWebAction("recall", revealWindow: true) }
    @objc private func menuQuickSync() { dispatchWebAction("sync", revealWindow: false) }
    @objc private func menuOpenSettings() { dispatchWebAction("settings", revealWindow: true) }

    @objc private func menuPickMascot(_ sender: NSMenuItem) {
        guard let kind = sender.representedObject as? String else { return }
        applyMascot(kind, notifyWeb: true)
    }

    @objc private func menuPickHudTheme(_ sender: NSMenuItem) {
        guard let theme = sender.representedObject as? String else { return }
        applyHudTheme(theme, notifyHud: true)
    }

    @objc private func menuTogglePin() {
        isPinned.toggle()
        window.level = isPinned ? .floating : .normal
        refreshMenus()
    }

    @objc private func menuToggleMascotVisibility() {
        setMascotVisible(!isMascotVisible, persist: true)
    }

    @objc private func menuHideMascot() {
        // Temporary hide for the current run only; restarting or rebooting brings the mascot back.
        setMascotVisible(false, persist: false)
    }

    private var isLaunchAtLoginEnabled: Bool {
        SMAppService.mainApp.status == .enabled
    }

    @objc private func menuToggleLaunchAtLogin() {
        do {
            if isLaunchAtLoginEnabled {
                try SMAppService.mainApp.unregister()
            } else {
                try SMAppService.mainApp.register()
            }
        } catch {
            let alert = NSAlert()
            alert.messageText = "无法更改开机启动设置"
            alert.informativeText = error.localizedDescription
            alert.runModal()
        }
        refreshMenus()
    }

    @objc private func menuQuit() {
        NSApp.terminate(nil)
    }

    private func applyMascot(_ kind: String, notifyWeb: Bool) {
        mascotView.mascotKind = kind
        UserDefaults.standard.set(kind, forKey: "tc_mascot")
        liveContentView?.update(snapshot: latestSnapshot, muted: isLiveMuted, issue: liveIssue, mascot: kind, theme: hudTheme)
        refreshMenus()
        if notifyWeb {
            webView.evaluateJavaScript("window.__tcSetMascot && window.__tcSetMascot('\(kind)')", completionHandler: nil)
        }
    }

    private func applyHudTheme(_ theme: String, notifyHud: Bool) {
        hudTheme = theme
        mascotView.themeKind = theme
        UserDefaults.standard.set(theme, forKey: "tv_hud_theme")
        if notifyHud {
            liveContentView?.update(snapshot: latestSnapshot, muted: isLiveMuted, issue: liveIssue, mascot: mascotView.mascotKind, theme: theme)
        }
        refreshMenus()
    }

    func windowDidMiniaturize(_ notification: Notification) { refreshMenus() }
    func windowDidDeminiaturize(_ notification: Notification) { refreshMenus() }

    func windowDidMove(_ notification: Notification) {
        guard let movedWin = notification.object as? NSWindow, movedWin === livePanel, isLivePanelVisible else { return }
        syncMascotOriginFromLivePanel()
    }

    // JS -> Swift bridge (`window.webkit.messageHandlers.desktop.postMessage(...)`)
    func userContentController(_ userContentController: WKUserContentController, didReceive message: WKScriptMessage) {
        guard let dict = message.body as? [String: Any], let cmd = dict["cmd"] as? String else { return }
        switch cmd {
        case "drag":
            if let ev = NSApp.currentEvent {
                window.performDrag(with: ev)
            }
        case "hideToMascot":
            hideToMascot()
        case "minimize":
            window.miniaturize(nil)
        case "zoom":
            if let vis = (window.screen ?? NSScreen.main)?.visibleFrame {
                let isNearFull = abs(window.frame.width - vis.width) < 40 && abs(window.frame.height - vis.height) < 40
                let targetFrame: NSRect
                if isNearFull {
                    let w = min(1320, floor(vis.width * 0.86))
                    let h = min(840, floor(vis.height * 0.86))
                    targetFrame = NSRect(x: vis.midX - w * 0.5, y: vis.midY - h * 0.5, width: w, height: h)
                } else {
                    targetFrame = vis.insetBy(dx: 12, dy: 12)
                }
                if NSWorkspace.shared.accessibilityDisplayShouldReduceMotion {
                    window.setFrame(targetFrame, display: true)
                } else {
                    NSAnimationContext.runAnimationGroup { ctx in
                        ctx.duration = 0.24
                        ctx.timingFunction = CAMediaTimingFunction(controlPoints: 0.22, 1.0, 0.36, 1.0)
                        window.animator().setFrame(targetFrame, display: true)
                    }
                }
            }
        case "togglePin":
            menuTogglePin()
        case "quit":
            NSApp.terminate(nil)
        case "setMascot":
            if let kind = dict["mascot"] as? String {
                applyMascot(kind, notifyWeb: false)
            }
        case "setBadge":
            if let n = dict["count"] as? Int {
                mascotView.badgeCount = n
                refreshMenus()
            }
        case "jumpSession":
            if let sid = dict["session_id"] as? String {
                if let liveMatch = latestSnapshot?.sessions.first(where: { $0.session_id == sid }) {
                    jump(to: liveMatch)
                } else {
                    let agentId = (dict["agent_id"] as? String) ?? ""
                    let agentLabel = (dict["agent_label"] as? String) ?? agentId
                    let proj = (dict["project_name"] as? String) ?? ""
                    let dir = dict["directory"] as? String
                    let stub = LiveSessionDTO(
                        session_id: sid,
                        agent_id: agentId,
                        agent_label: agentLabel,
                        project_name: proj,
                        directory: dir,
                        status: "idle",
                        source: "history",
                        summary: "",
                        recent_actions: nil,
                        edited_files: nil,
                        log_size_mb: nil,
                        current_tool: nil,
                        detail: nil,
                        step_count: 0,
                        turn_count: 0,
                        todo_done: nil,
                        todo_total: nil,
                        todo_step: nil,
                        started_at_ms: 0,
                        updated_at_ms: 0,
                        status_since_ms: 0,
                        turn_started_ms: nil,
                        unread: false,
                        notify_seq: 0
                    )
                    jump(to: stub)
                }
            }
        case "setReturnIdleMinutes":
            if let mins = dict["minutes"] as? Int {
                let clamped = max(0, min(120, mins))
                let secs = Double(clamped * 60)
                UserDefaults.standard.set(secs, forKey: "tv_return_idle_secs")
                idleTracker.thresholdSeconds = secs
            }
        case "clearReturnBadge":
            pendingReturnAwayMinutes = 0
            liveContentView?.update(
                snapshot: latestSnapshot,
                muted: isLiveMuted,
                issue: liveIssue,
                mascot: mascotView?.mascotKind ?? "farmer",
                theme: hudTheme,
                returnAwayMinutes: 0
            )
        default:
            break
        }
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        // Keep running in background when folded into the floating mascot!
        return false
    }

    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        if !flag { showMainWindow() }
        return true
    }

    func applicationWillTerminate(_ notification: Notification) {
        livePollTimer?.invalidate()
        idlePollTimer?.invalidate()
        NotificationCenter.default.removeObserver(self)
        NSWorkspace.shared.notificationCenter.removeObserver(self)
        outputPipe?.fileHandleForReading.readabilityHandler = nil
        errorPipe?.fileHandleForReading.readabilityHandler = nil
        if let server, server.isRunning {
            server.terminate()
        }
    }

    private func startRustEngine() {
        guard let bin = Bundle.main.resourceURL?.appendingPathComponent("trace-server"),
              FileManager.default.isExecutableFile(atPath: bin.path) else {
            showError("应用包中缺少 trace-server 二进制，请重新执行 scripts/build-macos.sh。")
            return
        }

        let proc = Process()
        proc.executableURL = bin
        proc.arguments = ["--port", "0", "--auto-ingest"]
        proc.environment = ProcessInfo.processInfo.environment

        let out = Pipe()
        let err = Pipe()
        proc.standardOutput = out
        proc.standardError = err
        outputPipe = out
        errorPipe = err
        server = proc

        out.fileHandleForReading.readabilityHandler = { [weak self] h in
            let d = h.availableData
            guard !d.isEmpty else {
                h.readabilityHandler = nil
                return
            }
            DispatchQueue.main.async { self?.handleStdout(d) }
        }
        err.fileHandleForReading.readabilityHandler = { [weak self] h in
            let d = h.availableData
            guard !d.isEmpty else {
                h.readabilityHandler = nil
                return
            }
            DispatchQueue.main.async { self?.errorBuffer.append(d) }
        }
        proc.terminationHandler = { [weak self] _ in
            DispatchQueue.main.async {
                guard let self, self.loadedURL == nil else { return }
                let msg = String(data: self.errorBuffer, encoding: .utf8) ?? ""
                self.showError("Rust 本地服务启动失败。\n\(msg)")
            }
        }

        do {
            try proc.run()
        } catch {
            showError("无法启动内置 Rust 服务：\(error.localizedDescription)")
        }
    }

    private func handleStdout(_ data: Data) {
        guard loadedURL == nil else { return }
        outputBuffer.append(data)
        guard let text = String(data: outputBuffer, encoding: .utf8),
              let firstLine = text.split(whereSeparator: \.isNewline).first,
              let url = URL(string: String(firstLine).trimmingCharacters(in: .whitespaces)) else {
            return
        }
        loadedURL = url
        webView.load(URLRequest(url: url))
        liveContentView.load(baseURL: url)
        startLivePolling()
    }

    // ========================================================================
    // Live Coding Agent Monitor Controller + Notifications + Window Jump
    // ========================================================================

    private func setupLiveMonitorPanel() {
        isLiveMuted = UserDefaults.standard.bool(forKey: "tv_live_muted")
        let size = NSSize(width: LiveMonitorContentView.panelWidth, height: LiveMonitorContentView.minPanelHeight)
        livePanel = LiveMonitorPanel(
            contentRect: NSRect(origin: .zero, size: size),
            styleMask: [.borderless, .nonactivatingPanel],
            backing: .buffered,
            defer: false
        )
        livePanel.isOpaque = false
        livePanel.backgroundColor = .clear
        livePanel.hasShadow = false
        livePanel.becomesKeyOnlyIfNeeded = true
        livePanel.level = .floating
        livePanel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]
        livePanel.hidesOnDeactivate = false
        livePanel.delegate = self

        liveContentView = LiveMonitorContentView(frame: NSRect(origin: .zero, size: size))
        liveContentView.onCollapse = { [weak self] in
            self?.setLivePanelVisible(false)
        }
        liveContentView.onOpenMain = { [weak self] in
            self?.setLivePanelVisible(false)
            self?.showMainWindow()
        }
        liveContentView.onOpenCatchup = { [weak self] in
            guard let self else { return }
            let mins = self.pendingReturnAwayMinutes
            self.pendingReturnAwayMinutes = 0
            self.setLivePanelVisible(false)
            self.showMainWindow()
            self.webView.evaluateJavaScript(
                "window.__tcOpenCatchup && window.__tcOpenCatchup(\(mins));",
                completionHandler: nil
            )
        }
        liveContentView.onDismissReturnBanner = { [weak self] in
            self?.pendingReturnAwayMinutes = 0
        }
        liveContentView.onDragPanel = { [weak self] in
            guard let self, let ev = NSApp.currentEvent else { return }
            self.livePanel.performDrag(with: ev)
            self.syncMascotOriginFromLivePanel()
        }
        liveContentView.onToggleMute = { [weak self] in
            self?.toggleLiveMute()
        }
        liveContentView.onAckAll = { [weak self] in
            self?.ackLiveSession(sessionId: nil, all: true)
        }
        liveContentView.onAckSession = { [weak self] sid in
            self?.ackLiveSession(sessionId: sid, all: false)
        }
        liveContentView.onJumpSession = { [weak self] session in
            self?.jump(to: session)
        }
        liveContentView.onConfigureClaudeHook = { [weak self] in
            self?.previewAndToggleClaudeLiveHook()
        }
        liveContentView.onMascotChanged = { [weak self] kind in
            self?.applyMascot(kind, notifyWeb: true)
        }
        liveContentView.onThemeChanged = { [weak self] theme in
            self?.applyHudTheme(theme, notifyHud: false)
        }
        liveContentView.onPreferredHeightChanged = { [weak self] newH in
            guard let self, abs(self.livePanel.frame.height - newH) > 2 else { return }
            let width = LiveMonitorContentView.panelWidth
            if !self.isLivePanelVisible {
                self.livePanel.setContentSize(NSSize(width: width, height: newH))
                return
            }
            let cur = self.livePanel.frame
            let vis = bestVisibleFrame(for: cur, in: Self.currentVisibleFrames(), fallback: Self.activeVisibleFrame())
            let pad: CGFloat = 10
            // Keep top rim (perched mascot + tabs) pinned when content height changes!
            var newY = cur.maxY - newH
            newY = min(max(newY, vis.minY + pad), vis.maxY - newH - pad)
            let target = NSRect(x: cur.origin.x, y: newY, width: width, height: newH)
            self.livePanel.setFrame(target, display: true)
        }
        livePanel.contentView = liveContentView
        liveContentView.update(
            snapshot: nil,
            muted: isLiveMuted,
            mascot: mascotView?.mascotKind ?? "farmer",
            theme: hudTheme
        )
    }

    private func setupNotifications() {
        guard Bundle.main.bundleIdentifier != nil else { return }
        let center = UNUserNotificationCenter.current()
        center.delegate = self
        center.requestAuthorization(options: [.alert, .sound]) { [weak self] granted, error in
            if let error { NSLog("Trace Valley notification authorization failed: %@", error.localizedDescription) }
            if !granted {
                DispatchQueue.main.async {
                    self?.mascotView.toolTip = "系统通知未开启，仍会在桌宠上显示进度与提醒。"
                }
            }
        }
    }

    @objc private func menuToggleLivePanel() { toggleLivePanel() }
    @objc private func menuToggleLiveMute() { toggleLiveMute() }

    private func toggleLiveMute() {
        isLiveMuted.toggle()
        UserDefaults.standard.set(isLiveMuted, forKey: "tv_live_muted")
        liveContentView.update(snapshot: latestSnapshot, muted: isLiveMuted, issue: liveIssue, mascot: mascotView.mascotKind, theme: hudTheme)
        refreshMenus()
    }

    private func toggleLivePanel() {
        setLivePanelVisible(!isLivePanelVisible)
    }

    private func setLivePanelVisible(_ visible: Bool, immediate: Bool = false) {
        guard visible != isLivePanelVisible else { return }
        if visible {
            if !isMascotVisible {
                isMascotVisible = true
                UserDefaults.standard.set(true, forKey: "tc_mascot_visible")
            }
            positionLivePanelNearMascot(animated: false)
            isLivePanelVisible = true
            mascotView.panelExpanded = true
            liveContentView.update(snapshot: latestSnapshot, muted: isLiveMuted, issue: liveIssue, mascot: mascotView.mascotKind, theme: hudTheme)
            // Morph in place: hide the collapsed pill so strictly ONE mascot is ever on screen.
            mascotPanel.orderOut(nil)
            let reduceMotion = immediate || NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
            if reduceMotion {
                livePanel.alphaValue = 1.0
                livePanel.orderFrontRegardless()
            } else {
                livePanel.alphaValue = 0.0
                livePanel.orderFrontRegardless()
                NSAnimationContext.runAnimationGroup { ctx in
                    ctx.duration = 0.16
                    ctx.timingFunction = CAMediaTimingFunction(controlPoints: 0.22, 1.0, 0.36, 1.0)
                    livePanel.animator().alphaValue = 1.0
                }
            }
            pollLiveSessions()
        } else {
            isLivePanelVisible = false
            mascotView.panelExpanded = false
            syncMascotOriginFromLivePanel()
            if isMascotVisible {
                mascotPanel.orderFrontRegardless()
            }
            let reduceMotion = immediate || NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
            if reduceMotion {
                livePanel.orderOut(nil)
                livePanel.alphaValue = 1.0
            } else {
                NSAnimationContext.runAnimationGroup({ ctx in
                    ctx.duration = 0.12
                    ctx.timingFunction = CAMediaTimingFunction(name: .easeIn)
                    livePanel.animator().alphaValue = 0.0
                }, completionHandler: { [weak self] in
                    guard self?.isLivePanelVisible == false else { return }
                    self?.livePanel.orderOut(nil)
                    self?.livePanel.alphaValue = 1.0
                })
            }
        }
        refreshMenus()
    }

    private func positionLivePanelNearMascot(animated: Bool, destination: NSPoint? = nil) {
        var mf = mascotPanel.frame
        if let destination { mf.origin = destination }
        let pw = livePanel.frame.width
        let ph = livePanel.frame.height
        let vis = bestVisibleFrame(for: mf, in: Self.currentVisibleFrames(), fallback: Self.activeVisibleFrame())
        let pad: CGFloat = 10

        // Morph directly from the mascot pill's anchor corner (zero duplicate floating stack).
        liveAnchorRight = mf.midX > vis.midX
        liveAnchorTop = mf.midY > vis.midY
        var x = liveAnchorRight ? (mf.maxX - pw) : mf.minX
        var y = liveAnchorTop ? (mf.maxY - ph) : mf.minY
        x = min(max(x, vis.minX + pad), vis.maxX - pw - pad)
        y = min(max(y, vis.minY + pad), vis.maxY - ph - pad)

        let target = NSRect(x: x, y: y, width: pw, height: ph)
        if animated && !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion {
            NSAnimationContext.runAnimationGroup { ctx in
                ctx.duration = 0.20
                ctx.timingFunction = CAMediaTimingFunction(controlPoints: 0.22, 1.0, 0.36, 1.0)
                livePanel.animator().setFrame(target, display: true)
            }
        } else {
            livePanel.setFrame(target, display: true)
        }
    }

    private func syncMascotOriginFromLivePanel() {
        let lf = livePanel.frame
        guard lf.width > 0, lf.height > 0 else { return }
        let mf = mascotPanel.frame
        let vis = bestVisibleFrame(for: lf, in: Self.currentVisibleFrames(), fallback: Self.activeVisibleFrame())
        let pad: CGFloat = 4
        var x = liveAnchorRight ? (lf.maxX - mf.width) : lf.minX
        var y = liveAnchorTop ? (lf.maxY - mf.height) : lf.minY
        x = min(max(x, vis.minX + pad), vis.maxX - mf.width - pad)
        y = min(max(y, vis.minY + pad), vis.maxY - mf.height - pad)
        let pt = NSPoint(x: x, y: y)
        mascotPanel.setFrameOrigin(pt)
        Self.persistMascotPosition(origin: pt, width: mf.width)
    }

    private func startLivePolling() {
        livePollTimer?.invalidate()
        pollLiveSessions()
        let timer = Timer.scheduledTimer(withTimeInterval: 1.5, repeats: true) { [weak self] _ in
            self?.pollLiveSessions()
        }
        RunLoop.main.add(timer, forMode: .common)
        livePollTimer = timer
    }

    private func pollLiveSessions() {
        guard !liveRequestPending, let base = loadedURL,
              let url = URL(string: "/api/live/sessions", relativeTo: base) else { return }
        liveRequestPending = true
        fetchSnapshot(URLRequest(url: url, timeoutInterval: 4))
    }

    private func fetchSnapshot(_ req: URLRequest) {
        URLSession.shared.dataTask(with: req) { [weak self] data, response, error in
            DispatchQueue.main.async {
                guard let self else { return }
                if req.httpMethod == "GET" { self.liveRequestPending = false }
                do {
                    if let error { throw error }
                    guard (response as? HTTPURLResponse)?.statusCode == 200, let data else {
                        throw URLError(.badServerResponse)
                    }
                    self.applyLiveSnapshot(try JSONDecoder().decode(LiveSnapshotDTO.self, from: data))
                } catch {
                    if self.liveIssue == nil { NSLog("Trace Valley live sessions: %@", error.localizedDescription) }
                    self.liveIssue = req.httpMethod == "POST" ? "未能标为已读" : "连接中断，正在重试"
                    if self.isLivePanelVisible {
                        self.liveContentView.update(snapshot: self.latestSnapshot, muted: self.isLiveMuted, issue: self.liveIssue, mascot: self.mascotView.mascotKind, theme: self.hudTheme)
                    }
                }
            }
        }.resume()
    }

    private func applyLiveSnapshot(_ snap: LiveSnapshotDTO) {
        let prevCounts = (
            latestSnapshot?.needs_input_count ?? -1,
            latestSnapshot?.working_count ?? -1,
            latestSnapshot?.done_count ?? -1
        )
        guard let fresh = liveInbox.receive(snap) else { return }
        liveIssue = nil
        if let last = snap.scanned_at_ms, last != 0, snap.generated_at_ms - last > 20_000 {
            liveIssue = "更新延迟，显示上次进度"
        }

        mascotView.live = liveCapsule(snap.sessions, now: snap.generated_at_ms)

        if isLivePanelVisible {
            liveContentView.update(snapshot: snap, muted: isLiveMuted, issue: liveIssue, mascot: mascotView.mascotKind, theme: hudTheme)
        }
        if prevCounts != (snap.needs_input_count, snap.working_count, snap.done_count) {
            refreshMenus()
        }

        for s in fresh { postLiveNotification(for: s) }
    }

    private func postLiveNotification(for s: LiveSessionDTO) {
        guard Bundle.main.bundleIdentifier != nil else { return }
        let content = UNMutableNotificationContent()
        if s.status == "needs_input" {
            content.title = "\(s.agent_label) · \(s.project_name) 等你输入"
        } else {
            content.title = "\(s.agent_label) · \(s.project_name) 已完成"
        }
        // Never put a prompt, a command or a transcript snippet on the lock screen.
        content.body = s.status == "needs_input"
            ? "请回到会话回答问题或确认操作。"
            : s.turnDuration.map { liveSpan("用时", $0) + "，点此查看结果。" } ?? "点此查看结果。"
        if !isLiveMuted {
            content.sound = .default
        }
        content.userInfo = [
            "session_id": s.session_id,
            "agent_id": s.agent_id,
            "sequence": s.notify_seq,
        ]
        let req = UNNotificationRequest(
            identifier: "tv-live-\(s.session_id)",
            content: content,
            trigger: nil
        )
        UNUserNotificationCenter.current().add(req) { error in
            if let error { NSLog("Trace Valley notification: %@", error.localizedDescription) }
        }
    }

    func userNotificationCenter(
        _ center: UNUserNotificationCenter,
        willPresent notification: UNNotification,
        withCompletionHandler completionHandler: @escaping (UNNotificationPresentationOptions) -> Void
    ) {
        completionHandler(notification.request.content.sound == nil ? [.banner] : [.banner, .sound])
    }

    func userNotificationCenter(
        _ center: UNUserNotificationCenter,
        didReceive response: UNNotificationResponse,
        withCompletionHandler completionHandler: @escaping () -> Void
    ) {
        let info = response.notification.request.content.userInfo
        DispatchQueue.main.async { [weak self] in
            defer { completionHandler() }
            guard let self else { return }
            if let id = info["session_id"] as? String,
               let s = self.latestSnapshot?.sessions.first(where: { $0.session_id == id }),
               s.notify_seq == info["sequence"] as? UInt64 {
                self.jump(to: s)
            } else {
                self.setLivePanelVisible(true)
            }
        }
    }

    private func ackLiveSession(sessionId: String?, all: Bool) {
        guard let base = loadedURL,
              let url = URL(string: "/api/live/ack", relativeTo: base) else { return }
        var req = URLRequest(url: url)
        req.httpMethod = "POST"
        req.setValue("application/json", forHTTPHeaderField: "Content-Type")
        var body: [String: Any] = ["all": all]
        if let sessionId { body["session_id"] = sessionId }
        req.httpBody = try? JSONSerialization.data(withJSONObject: body)
        req.timeoutInterval = 4
        fetchSnapshot(req)
    }

    private func setupIdleReturnMonitor() {
        NotificationCenter.default.addObserver(
            self,
            selector: #selector(handleScreenParametersChanged),
            name: NSApplication.didChangeScreenParametersNotification,
            object: nil
        )
        let wsCenter = NSWorkspace.shared.notificationCenter
        wsCenter.addObserver(
            self,
            selector: #selector(handleSystemWake),
            name: NSWorkspace.didWakeNotification,
            object: nil
        )
        wsCenter.addObserver(
            self,
            selector: #selector(handleSystemWake),
            name: NSWorkspace.screensDidWakeNotification,
            object: nil
        )
        let timer = Timer.scheduledTimer(withTimeInterval: 2.0, repeats: true) { [weak self] _ in
            self?.checkSystemIdleReturn()
        }
        RunLoop.main.add(timer, forMode: .common)
        idlePollTimer = timer
    }

    @objc private func handleScreenParametersChanged() {
        reconcileMascotScreenPosition()
    }

    private func reconcileMascotScreenPosition() {
        guard mascotPanel != nil else { return }
        let frames = Self.currentVisibleFrames()
        let fallback = (window?.screen)?.visibleFrame ?? Self.activeVisibleFrame()
        let curSize = mascotPanel.frame.size
        let targetOrigin: NSPoint
        if let saved = Self.savedMascotPosition() {
            let probeW = saved.width.flatMap { $0 > 0 ? $0 : nil } ?? curSize.width
            let desiredVis = bestVisibleFrame(
                for: NSRect(origin: saved.origin, size: NSSize(width: probeW, height: curSize.height)),
                in: frames,
                fallback: fallback
            )
            let curVis = bestVisibleFrame(for: mascotPanel.frame, in: frames, fallback: fallback)
            if curVis == desiredVis {
                targetOrigin = clampMascotOrigin(mascotPanel.frame.origin, size: curSize, in: desiredVis, pad: 4)
            } else {
                targetOrigin = resolveMascotOrigin(
                    savedOrigin: saved.origin,
                    savedWidth: saved.width,
                    size: curSize,
                    visibleFrames: frames,
                    fallback: fallback,
                    pad: 4
                )
            }
        } else {
            let curVis = bestVisibleFrame(for: mascotPanel.frame, in: frames, fallback: fallback)
            targetOrigin = clampMascotOrigin(mascotPanel.frame.origin, size: curSize, in: curVis, pad: 4)
        }
        if abs(mascotPanel.frame.origin.x - targetOrigin.x) > 0.5 || abs(mascotPanel.frame.origin.y - targetOrigin.y) > 0.5 {
            mascotPanel.setFrameOrigin(targetOrigin)
        }
        if isLivePanelVisible {
            positionLivePanelNearMascot(animated: false, destination: targetOrigin)
            livePanel.orderFrontRegardless()
        } else if isMascotVisible {
            mascotPanel.orderFrontRegardless()
        }
    }

    @objc private func handleSystemWake() {
        reconcileMascotScreenPosition()
        DispatchQueue.main.asyncAfter(deadline: .now() + 1.2) { [weak self] in
            self?.reconcileMascotScreenPosition()
            self?.checkSystemIdleReturn()
        }
    }

    private func checkSystemIdleReturn() {
        let anyInput = CGEventType(rawValue: ~0)!
        let idle = CGEventSource.secondsSinceLastEventType(.combinedSessionState, eventType: anyInput)
        guard let awayMins = idleTracker.sample(now: Date().timeIntervalSince1970, idleSeconds: idle) else {
            return
        }
        pendingReturnAwayMinutes = awayMins
        liveContentView?.update(
            snapshot: latestSnapshot,
            muted: isLiveMuted,
            issue: liveIssue,
            mascot: mascotView?.mascotKind ?? "farmer",
            theme: hudTheme,
            returnAwayMinutes: awayMins
        )
        webView?.evaluateJavaScript(
            "window.__tcOnReturnedFromAway && window.__tcOnReturnedFromAway(\(awayMins));",
            completionHandler: nil
        )
    }

    private enum SessionFocusResult {
        case herdr
        case orca
        case tmux
        case terminalApp(String)
        case none
    }

    private func jump(to session: LiveSessionDTO) {
        // Resolve exact session host off the main thread: herdr pane -> orca terminal/worktree -> tmux pane -> iTerm2/Terminal tab.
        let isOrcaRunning = NSWorkspace.shared.runningApplications.contains {
            $0.activationPolicy == .regular && (
                $0.localizedName?.caseInsensitiveCompare("Orca") == .orderedSame
                    || $0.bundleURL?.deletingPathExtension().lastPathComponent.caseInsensitiveCompare("Orca") == .orderedSame
            )
        }
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            var result: SessionFocusResult = .none
            if let pane = Self.runCLI(Self.herdrURL, ["agent", "list"]).flatMap({
                herdrPaneID(for: session.session_id, agentId: session.agent_id, directory: session.directory, agentList: $0)
            }), Self.runCLI(Self.herdrURL, ["agent", "focus", pane]) != nil {
                result = .herdr
            } else if isOrcaRunning,
                      let target = Self.runCLI(Self.orcaURL, ["agent", "list", "--json"]).flatMap({
                          orcaJumpTarget(for: session.session_id, agentId: session.agent_id, directory: session.directory, agentList: $0)
                      }) {
                var ok = false
                if let term = target.terminalHandle {
                    ok = Self.runCLI(Self.orcaURL, ["terminal", "switch", "--terminal", term]) != nil
                }
                if !ok, let wt = target.worktreeSelector {
                    ok = Self.runCLI(Self.orcaURL, ["worktree", "activate", "--worktree", wt]) != nil
                }
                if ok { result = .orca }
            } else if ["claude_code", "codex", "opencode"].contains(session.agent_id),
                      let raw = Self.runCLI(Self.tmuxURL, ["list-panes", "-a", "-F", "#{session_name}:#{window_index}.#{pane_index}\t#{pane_current_path}\t#{pane_current_command}"]),
                      let text = String(data: raw, encoding: .utf8),
                      let target = tmuxPaneTarget(directory: session.directory, agentId: session.agent_id, paneList: text) {
                _ = Self.runCLI(Self.tmuxURL, ["select-window", "-t", target.paneAddress])
                _ = Self.runCLI(Self.tmuxURL, ["select-pane", "-t", target.paneAddress])
                _ = Self.runCLI(Self.tmuxURL, ["switch-client", "-t", target.sessionName])
                result = .tmux
            } else if ["claude_code", "codex", "opencode"].contains(session.agent_id),
                      let termName = Self.focusMatchingTerminalTab(directory: session.directory, project: session.project_name) {
                result = .terminalApp(termName)
            }
            DispatchQueue.main.async { self?.finishJump(to: session, focusResult: result) }
        }
    }

    private func finishJump(to session: LiveSessionDTO, focusResult: SessionFocusResult) {
        // Collapse immediately before handing focus to the target Coding Agent app.
        setLivePanelVisible(false, immediate: true)

        let workspace = NSWorkspace.shared
        let terminals = ["Ghostty", "iTerm2", "Warp", "WezTerm", "Alacritty", "kitty", "Terminal"]
        let landed: Bool
        switch focusResult {
        case .herdr, .tmux:
            landed = activateFirstRunning(terminals)
        case .orca:
            landed = activateFirstRunning(["Orca"]) || activateRunningByScheme("orca")
        case .terminalApp(let termName):
            landed = activateFirstRunning([termName] + terminals)
        case .none:
            if let url = session.threadURL, workspace.urlForApplication(toOpen: url) != nil, workspace.open(url) {
                landed = true
            } else if session.agent_id == "cursor",
                      let dir = session.directory, !dir.isEmpty,
                      FileManager.default.fileExists(atPath: dir),
                      let cursorURL = workspace.urlForApplication(toOpen: URL(string: "cursor://")!) {
                let cfg = NSWorkspace.OpenConfiguration()
                cfg.activates = true
                workspace.open([URL(fileURLWithPath: dir)], withApplicationAt: cursorURL, configuration: cfg) { _, _ in }
                landed = true
            } else {
                let own: [String]
                let scheme: String?
                switch session.agent_id {
                case "codex":
                    own = ["Codex"]
                    scheme = "codex"
                case "opencode":
                    own = ["OpenCode"]
                    scheme = "opencode"
                case "grok":
                    own = ["Grok Bot"]
                    scheme = "grokbot"
                case "cursor":
                    own = ["Cursor"]
                    scheme = "cursor"
                case "antigravity":
                    own = ["Antigravity"]
                    scheme = "antigravity"
                default:
                    own = []
                    scheme = nil
                }
                if let scheme, activateRunningByScheme(scheme) {
                    landed = true
                } else {
                    landed = activateFirstRunning(own + terminals + ["Orca", "Cursor", "Antigravity", "Code", "Claude"])
                }
            }
        }
        guard landed else {
            setLivePanelVisible(true, immediate: true)
            let alert = NSAlert()
            alert.messageText = "找不到对应的应用"
            alert.informativeText = "请回到运行 \(session.agent_label) 的窗口，查看 \(session.project_name) 的会话。"
            alert.runModal()
            return
        }
        ackLiveSession(sessionId: session.session_id, all: false)
    }

    private func activateRunningByScheme(_ scheme: String) -> Bool {
        let workspace = NSWorkspace.shared
        guard let url = URL(string: "\(scheme)://"),
              let appURL = workspace.urlForApplication(toOpen: url) else { return false }
        let targetPath = appURL.standardizedFileURL.path
        let regularApps = workspace.runningApplications.filter { $0.activationPolicy == .regular }
        guard let app = regularApps.first(where: { $0.bundleURL?.standardizedFileURL.path == targetPath }) else {
            return false
        }
        activateApp(app)
        return true
    }

    private func activateApp(_ app: NSRunningApplication) {
        // Activate immediately for visible windows, and trigger reopen so minimized Dock windows restore too.
        app.activate(options: [.activateIgnoringOtherApps])
        if let bundleURL = app.bundleURL {
            let cfg = NSWorkspace.OpenConfiguration()
            cfg.activates = true
            NSWorkspace.shared.openApplication(at: bundleURL, configuration: cfg) { _, _ in }
        }
    }

    /// Brings the first running app with one of these names forward.
    private func activateFirstRunning(_ names: [String]) -> Bool {
        let workspace = NSWorkspace.shared
        let regularApps = workspace.runningApplications.filter { $0.activationPolicy == .regular }
        for name in names {
            guard let app = regularApps.first(where: {
                ($0.localizedName?.caseInsensitiveCompare(name) == .orderedSame)
                    || ($0.bundleURL?.deletingPathExtension().lastPathComponent.caseInsensitiveCompare(name) == .orderedSame)
            }) else { continue }
            activateApp(app)
            return true
        }
        return false
    }

    private static let herdrURL: URL? = ["~/.local/bin/herdr", "/opt/homebrew/bin/herdr", "/usr/local/bin/herdr"]
        .map { URL(fileURLWithPath: NSString(string: $0).expandingTildeInPath) }
        .first { FileManager.default.isExecutableFile(atPath: $0.path) }

    private static let orcaURL: URL? = ["/usr/local/bin/orca", "/opt/homebrew/bin/orca", "~/.local/bin/orca"]
        .map { URL(fileURLWithPath: NSString(string: $0).expandingTildeInPath) }
        .first { FileManager.default.isExecutableFile(atPath: $0.path) }

    private static let tmuxURL: URL? = ["/opt/homebrew/bin/tmux", "/usr/local/bin/tmux", "/usr/bin/tmux"]
        .map { URL(fileURLWithPath: $0) }
        .first { FileManager.default.isExecutableFile(atPath: $0.path) }

    /// Runs a local helper CLI off the main thread; nil when missing, fails, or exceeds two seconds.
    private static func runCLI(_ url: URL?, _ arguments: [String]) -> Data? {
        guard let url else { return nil }
        let process = Process()
        process.executableURL = url
        process.arguments = arguments
        let out = Pipe()
        process.standardOutput = out
        process.standardError = FileHandle.nullDevice
        do { try process.run() } catch { return nil }
        DispatchQueue.global().asyncAfter(deadline: .now() + 2) {
            if process.isRunning { process.terminate() }
        }
        let data = out.fileHandleForReading.readDataToEndOfFile()
        process.waitUntilExit()
        return process.terminationStatus == 0 ? data : nil
    }

    /// Best-effort tab selection for running iTerm2 / Terminal windows matching the project name.
    private static func focusMatchingTerminalTab(directory: String?, project: String) -> String? {
        let needle = !project.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            ? project.trimmingCharacters(in: .whitespacesAndNewlines)
            : (directory.map { URL(fileURLWithPath: $0).lastPathComponent } ?? "")
        guard !needle.isEmpty else { return nil }
        let running = Set(
            NSWorkspace.shared.runningApplications
                .filter { $0.activationPolicy == .regular }
                .compactMap { $0.localizedName }
        )
        let osa = URL(fileURLWithPath: "/usr/bin/osascript")
        if running.contains("iTerm2") {
            let script = """
            on run argv
                set needle to item 1 of argv
                tell application "iTerm2"
                    repeat with w in windows
                        repeat with t in tabs of w
                            repeat with s in sessions of t
                                if (name of s) contains needle then
                                    select t
                                    select w
                                    return "OK"
                                end if
                            end repeat
                        end repeat
                    end repeat
                end tell
                return ""
            end run
            """
            if let out = runCLI(osa, ["-e", script, needle]),
               String(data: out, encoding: .utf8)?.contains("OK") == true {
                return "iTerm2"
            }
        }
        if running.contains("Terminal") {
            let script = """
            on run argv
                set needle to item 1 of argv
                tell application "Terminal"
                    repeat with w in windows
                        repeat with t in tabs of w
                            if (custom title of t) contains needle or (name of w) contains needle then
                                set selected of t to true
                                set index of w to 1
                                return "OK"
                            end if
                        end repeat
                    end repeat
                end tell
                return ""
            end run
            """
            if let out = runCLI(osa, ["-e", script, needle]),
               String(data: out, encoding: .utf8)?.contains("OK") == true {
                return "Terminal"
            }
        }
        return nil
    }

    private func previewAndToggleClaudeLiveHook() {
        guard let base = loadedURL else { return }
        let installed = latestSnapshot?.claude_live_hook_installed ?? false
        requestClaudeHook(base: base, removing: installed, preview: true)
    }

    private func requestClaudeHook(base: URL, removing: Bool, preview: Bool) {
        let action = preview ? "preview" : (removing ? "revert" : "apply")
        guard let url = URL(string: "/api/deploy/\(action)", relativeTo: base) else { return }
        var req = URLRequest(url: url, timeoutInterval: 8)
        req.httpMethod = "POST"
        req.setValue("application/json", forHTTPHeaderField: "Content-Type")
        req.httpBody = try? JSONSerialization.data(withJSONObject: [
            "target": "claude_live_hook",
            "scope": "global",
            "mode": removing ? "remove" : "live",
        ])
        URLSession.shared.dataTask(with: req) { [weak self] data, response, error in
            DispatchQueue.main.async {
                guard let self else { return }
                let obj = data.flatMap { try? JSONSerialization.jsonObject(with: $0) as? [String: Any] }
                let alert = NSAlert()
                guard (response as? HTTPURLResponse)?.statusCode == 200,
                      let obj, preview ? obj["diff"] is String : obj["ok"] as? Bool == true else {
                    alert.messageText = "无法更新 Claude 审批提醒"
                    alert.informativeText = obj?["error"] as? String ?? error?.localizedDescription ?? "本机服务没有返回有效结果。"
                    alert.runModal()
                    return
                }
                guard preview, let diff = obj["diff"] as? String else {
                    self.pollLiveSessions()
                    return
                }
                let path = obj["path"] as? String ?? "~/.claude/settings.json"
                alert.messageText = removing ? "关闭 Claude 审批提醒" : "开启 Claude 审批提醒"
                alert.informativeText = removing
                    ? "请核对 \(path) 的改动。关闭后，桌宠仍会读取本机已有的会话记录。"
                    : "请核对 \(path) 的改动。启用后 Claude Code 会向本机的 Trace Valley 报告审批请求和任务进度。"
                let scroll = NSScrollView(frame: NSRect(x: 0, y: 0, width: 460, height: 210))
                scroll.hasVerticalScroller = true
                scroll.borderType = .bezelBorder
                let tv = NSTextView(frame: scroll.bounds)
                tv.isEditable = false
                tv.font = NSFont.monospacedSystemFont(ofSize: 10.5, weight: .regular)
                tv.string = diff
                scroll.documentView = tv
                alert.accessoryView = scroll
                alert.addButton(withTitle: removing ? "确认移除" : "确认写入")
                alert.addButton(withTitle: "取消")
                NSApp.activate(ignoringOtherApps: true)
                if alert.runModal() == .alertFirstButtonReturn {
                    self.requestClaudeHook(base: base, removing: removing, preview: false)
                }
            }
        }.resume()
    }

    private func showError(_ msg: String) {
        let escaped = msg.replacingOccurrences(of: "<", with: "&lt;")
        webView.loadHTMLString(
            """
            <!doctype html><meta charset="utf-8">
            <body style="margin:40px;background:#FAF2DC;color:#2C1A0D;font-family:-apple-system,PingFang SC,sans-serif;">
            <h2>启动异常</h2><pre style="white-space:pre-wrap;">\(escaped)</pre>
            </body>
            """,
            baseURL: nil
        )
    }
}
