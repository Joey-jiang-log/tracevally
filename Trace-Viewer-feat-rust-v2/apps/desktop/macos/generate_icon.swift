import AppKit
import CoreGraphics
import Foundation

// ============================================================================
// Trace Valley — Native macOS HIG AppIcon (.icns) & Mascot Preview Generator
// Zero external dependencies (pure Swift + AppKit / CoreGraphics)
// ============================================================================

func rgba(_ hex: UInt32, _ alpha: CGFloat = 1.0) -> NSColor {
    let r = CGFloat((hex >> 16) & 0xFF) / 255.0
    let g = CGFloat((hex >> 8) & 0xFF) / 255.0
    let b = CGFloat(hex & 0xFF) / 255.0
    return NSColor(srgbRed: r, green: g, blue: b, alpha: alpha)
}

/// True Apple macOS Sequoia continuous superellipse squircle path inside `rect`.
func appleSquirclePath(in rect: CGRect) -> CGPath {
    // Superellipse (n = 5.0) closely matches Apple macOS Sequoia continuous Dock squircle
    let cx = rect.midX
    let cy = rect.midY
    let rx = rect.width * 0.5
    let ry = rect.height * 0.5
    let n: Double = 5.0
    let invN = 2.0 / n
    let steps = 256
    let path = CGMutablePath()
    for i in 0...steps {
        let theta = (Double(i) / Double(steps)) * 2.0 * Double.pi
        let ct = cos(theta)
        let st = sin(theta)
        let x = cx + rx * CGFloat(copysign(pow(abs(ct), invN), ct))
        let y = cy + ry * CGFloat(copysign(pow(abs(st), invN), st))
        if i == 0 {
            path.move(to: CGPoint(x: x, y: y))
        } else {
            path.addLine(to: CGPoint(x: x, y: y))
        }
    }
    path.closeSubpath()
    return path
}

/// Render the Trace Valley macOS HIG AppIcon into the current graphics context
/// in a 0..1024 logical coordinate space (bottom-left origin).
func drawTraceValleyAppIcon(in ctx: CGContext, size: CGFloat) {
    let scale = size / 1024.0
    ctx.saveGState()
    ctx.scaleBy(x: scale, y: scale)
    ctx.setAllowsAntialiasing(true)
    ctx.setShouldAntialias(true)
    ctx.interpolationQuality = .high

    let cs = CGColorSpaceCreateDeviceRGB()

    // Standard macOS Sequoia icon body: 824x824 centered inside 1024x1024 canvas
    let bodyRect = CGRect(x: 100, y: 100, width: 824, height: 824)
    let squircle = appleSquirclePath(in: bodyRect)

    // 1. Soft multi-layer ambient drop shadow beneath the squircle
    ctx.saveGState()
    ctx.setShadow(
        offset: CGSize(width: 0, height: -22),
        blur: 36,
        color: rgba(0x241408, 0.30).cgColor
    )
    ctx.addPath(squircle)
    ctx.setFillColor(rgba(0xFFF9E8).cgColor)
    ctx.fillPath()
    ctx.restoreGState()

    ctx.saveGState()
    ctx.setShadow(
        offset: CGSize(width: 0, height: -6),
        blur: 10,
        color: rgba(0x241408, 0.16).cgColor
    )
    ctx.addPath(squircle)
    ctx.setFillColor(rgba(0xFFF9E8).cgColor)
    ctx.fillPath()
    ctx.restoreGState()

    // 2. Clip all interior artwork strictly inside the Apple squircle
    ctx.saveGState()
    ctx.addPath(squircle)
    ctx.clip()

    // 2a. Warm morning sky gradient (cream -> buttercream -> warm golden horizon)
    if let skyGrad = CGGradient(
        colorsSpace: cs,
        colors: [
            rgba(0xFFFDF6).cgColor,
            rgba(0xFDF0CC).cgColor,
            rgba(0xF8D589).cgColor,
            rgba(0xF1BA5E).cgColor,
        ] as CFArray,
        locations: [0.0, 0.34, 0.72, 1.0]
    ) {
        ctx.drawLinearGradient(
            skyGrad,
            start: CGPoint(x: 512, y: 924),
            end: CGPoint(x: 512, y: 310),
            options: [.drawsBeforeStartLocation, .drawsAfterEndLocation]
        )
    }

    // 2b. Silky seamless golden sunrise halo behind the sprout (startRadius = 0, no hard inner disc)
    if let sunGlow = CGGradient(
        colorsSpace: cs,
        colors: [
            rgba(0xFFFDF4, 0.88).cgColor,
            rgba(0xFFF2C2, 0.58).cgColor,
            rgba(0xF9D47C, 0.20).cgColor,
            rgba(0xF8C96B, 0.0).cgColor,
        ] as CFArray,
        locations: [0.0, 0.34, 0.68, 1.0]
    ) {
        ctx.drawRadialGradient(
            sunGlow,
            startCenter: CGPoint(x: 512, y: 660),
            startRadius: 0,
            endCenter: CGPoint(x: 512, y: 660),
            endRadius: 410,
            options: []
        )
    }

    // 2c. Subtle distant warm-sage mountain mist silhouette
    let farHill = CGMutablePath()
    farHill.move(to: CGPoint(x: 80, y: 420))
    farHill.addCurve(
        to: CGPoint(x: 540, y: 468),
        control1: CGPoint(x: 240, y: 500),
        control2: CGPoint(x: 395, y: 492)
    )
    farHill.addCurve(
        to: CGPoint(x: 960, y: 430),
        control1: CGPoint(x: 695, y: 444),
        control2: CGPoint(x: 840, y: 488)
    )
    farHill.addLine(to: CGPoint(x: 960, y: 80))
    farHill.addLine(to: CGPoint(x: 80, y: 80))
    farHill.closeSubpath()

    ctx.saveGState()
    ctx.addPath(farHill)
    ctx.clip()
    if let farGrad = CGGradient(
        colorsSpace: cs,
        colors: [rgba(0xB8D286, 0.78).cgColor, rgba(0x88B364, 0.85).cgColor] as CFArray,
        locations: [0.0, 1.0]
    ) {
        ctx.drawLinearGradient(
            farGrad,
            start: CGPoint(x: 512, y: 500),
            end: CGPoint(x: 512, y: 310),
            options: [.drawsBeforeStartLocation, .drawsAfterEndLocation]
        )
    }
    ctx.restoreGState()

    // 2d. Mid-ground sunlit emerald terraced valley hill (sweeping left-high to right-low)
    let midHill = CGMutablePath()
    midHill.move(to: CGPoint(x: 80, y: 442))
    midHill.addCurve(
        to: CGPoint(x: 960, y: 318),
        control1: CGPoint(x: 360, y: 470),
        control2: CGPoint(x: 650, y: 345)
    )
    midHill.addLine(to: CGPoint(x: 960, y: 80))
    midHill.addLine(to: CGPoint(x: 80, y: 80))
    midHill.closeSubpath()

    ctx.saveGState()
    ctx.addPath(midHill)
    ctx.clip()
    if let midGrad = CGGradient(
        colorsSpace: cs,
        colors: [
            rgba(0x76BF54).cgColor,
            rgba(0x479642).cgColor,
            rgba(0x2F7436).cgColor,
        ] as CFArray,
        locations: [0.0, 0.55, 1.0]
    ) {
        ctx.drawLinearGradient(
            midGrad,
            start: CGPoint(x: 240, y: 470),
            end: CGPoint(x: 560, y: 170),
            options: [.drawsBeforeStartLocation, .drawsAfterEndLocation]
        )
    }
    ctx.restoreGState()

    // Soft sunlit highlight rim along mid-ground crest
    ctx.saveGState()
    let midRim = CGMutablePath()
    midRim.move(to: CGPoint(x: 80, y: 440))
    midRim.addCurve(
        to: CGPoint(x: 960, y: 316),
        control1: CGPoint(x: 360, y: 468),
        control2: CGPoint(x: 650, y: 343)
    )
    ctx.addPath(midRim)
    ctx.setStrokeColor(rgba(0xDCF29B, 0.55).cgColor)
    ctx.setLineWidth(6)
    ctx.strokePath()
    ctx.restoreGState()

    // 2e. Foreground deep moss terraced hill (sweeping right-high to left-low)
    let foreHill = CGMutablePath()
    foreHill.move(to: CGPoint(x: 80, y: 242))
    foreHill.addCurve(
        to: CGPoint(x: 960, y: 392),
        control1: CGPoint(x: 390, y: 256),
        control2: CGPoint(x: 680, y: 416)
    )
    foreHill.addLine(to: CGPoint(x: 960, y: 80))
    foreHill.addLine(to: CGPoint(x: 80, y: 80))
    foreHill.closeSubpath()

    ctx.saveGState()
    ctx.addPath(foreHill)
    ctx.clip()
    if let foreGrad = CGGradient(
        colorsSpace: cs,
        colors: [
            rgba(0x37823D).cgColor,
            rgba(0x236031).cgColor,
            rgba(0x164123).cgColor,
        ] as CFArray,
        locations: [0.0, 0.52, 1.0]
    ) {
        ctx.drawLinearGradient(
            foreGrad,
            start: CGPoint(x: 720, y: 410),
            end: CGPoint(x: 420, y: 100),
            options: [.drawsBeforeStartLocation, .drawsAfterEndLocation]
        )
    }
    ctx.restoreGState()

    // Delicate top rim glow on foreground hill
    ctx.saveGState()
    let foreRim = CGMutablePath()
    foreRim.move(to: CGPoint(x: 80, y: 241))
    foreRim.addCurve(
        to: CGPoint(x: 960, y: 391),
        control1: CGPoint(x: 390, y: 255),
        control2: CGPoint(x: 680, y: 415)
    )
    ctx.addPath(foreRim)
    ctx.setStrokeColor(rgba(0x95D576, 0.40).cgColor)
    ctx.setLineWidth(5)
    ctx.strokePath()
    ctx.restoreGState()

    // 2f. Luminous Golden Trace Path Arc winding gracefully from bottom-left up through the valley
    let traceArc = CGMutablePath()
    traceArc.move(to: CGPoint(x: 138, y: 165))
    traceArc.addCurve(
        to: CGPoint(x: 512, y: 365),
        control1: CGPoint(x: 300, y: 215),
        control2: CGPoint(x: 428, y: 270)
    )
    traceArc.addCurve(
        to: CGPoint(x: 888, y: 486),
        control1: CGPoint(x: 612, y: 472),
        control2: CGPoint(x: 754, y: 506)
    )

    // Soft golden ambient glow under the trace arc
    ctx.saveGState()
    ctx.addPath(traceArc)
    ctx.setStrokeColor(rgba(0xFFE07D, 0.34).cgColor)
    ctx.setLineWidth(28)
    ctx.setLineCap(.round)
    ctx.strokePath()
    ctx.restoreGState()

    // Crisp luminous golden core arc
    ctx.saveGState()
    ctx.addPath(traceArc)
    ctx.setStrokeColor(rgba(0xFFF3B8, 0.92).cgColor)
    ctx.setLineWidth(11)
    ctx.setLineCap(.round)
    ctx.strokePath()
    ctx.restoreGState()

    // 2g. Sculpted 3D-lit Warm Gold Twin-Leaf Sprout Emblem (centered hero, clear even at 16px/32px)
    // Soft ambient shadow beneath the sprout
    ctx.saveGState()
    if let sproutShadow = CGGradient(
        colorsSpace: cs,
        colors: [rgba(0x143318, 0.36).cgColor, rgba(0x143318, 0.0).cgColor] as CFArray,
        locations: [0.0, 1.0]
    ) {
        ctx.drawRadialGradient(
            sproutShadow,
            startCenter: CGPoint(x: 512, y: 326),
            startRadius: 8,
            endCenter: CGPoint(x: 512, y: 326),
            endRadius: 112,
            options: []
        )
    }
    ctx.restoreGState()

    // Tapered organic golden stem (from valley anchor y=332 up to leaf junction y=566)
    let stemPath = CGMutablePath()
    stemPath.move(to: CGPoint(x: 492, y: 332))
    stemPath.addCurve(
        to: CGPoint(x: 502, y: 558),
        control1: CGPoint(x: 494, y: 420),
        control2: CGPoint(x: 498, y: 500)
    )
    stemPath.addLine(to: CGPoint(x: 524, y: 558))
    stemPath.addCurve(
        to: CGPoint(x: 534, y: 332),
        control1: CGPoint(x: 526, y: 500),
        control2: CGPoint(x: 530, y: 420)
    )
    stemPath.addCurve(
        to: CGPoint(x: 492, y: 332),
        control1: CGPoint(x: 522, y: 318),
        control2: CGPoint(x: 504, y: 318)
    )
    stemPath.closeSubpath()

    // Left Leaf (organic sweeping almond curving up-left)
    let leftLeaf = CGMutablePath()
    leftLeaf.move(to: CGPoint(x: 512, y: 502))
    leftLeaf.addCurve(
        to: CGPoint(x: 274, y: 694),
        control1: CGPoint(x: 378, y: 494),
        control2: CGPoint(x: 282, y: 572)
    )
    leftLeaf.addCurve(
        to: CGPoint(x: 512, y: 502),
        control1: CGPoint(x: 392, y: 726),
        control2: CGPoint(x: 502, y: 636)
    )
    leftLeaf.closeSubpath()

    // Right Leaf (slightly taller & fuller organic almond curving up-right)
    let rightLeaf = CGMutablePath()
    rightLeaf.move(to: CGPoint(x: 510, y: 512))
    rightLeaf.addCurve(
        to: CGPoint(x: 758, y: 742),
        control1: CGPoint(x: 518, y: 668),
        control2: CGPoint(x: 626, y: 756)
    )
    rightLeaf.addCurve(
        to: CGPoint(x: 510, y: 512),
        control1: CGPoint(x: 746, y: 588),
        control2: CGPoint(x: 642, y: 504)
    )
    rightLeaf.closeSubpath()

    // Helper to paint a sculpted golden leaf with cast shadow, 2-plane lighting, vein & rim shine
    func paintSculptedLeaf(
        _ path: CGPath,
        tip: CGPoint,
        base: CGPoint,
        lightStart: CGPoint,
        lightEnd: CGPoint,
        midCtrl: CGPoint
    ) {
        // Cast shadow behind leaf
        ctx.saveGState()
        ctx.setShadow(
            offset: CGSize(width: 0, height: -14),
            blur: 24,
            color: rgba(0x3A2106, 0.28).cgColor
        )
        ctx.addPath(path)
        ctx.setFillColor(rgba(0xE8A82A).cgColor)
        ctx.fillPath()
        ctx.restoreGState()

        // Main sunlit warm gold body gradient
        ctx.saveGState()
        ctx.addPath(path)
        ctx.clip()
        if let leafGrad = CGGradient(
            colorsSpace: cs,
            colors: [
                rgba(0xFFF6C2).cgColor,
                rgba(0xF8C94A).cgColor,
                rgba(0xE1981F).cgColor,
                rgba(0xC2730D).cgColor,
            ] as CFArray,
            locations: [0.0, 0.32, 0.72, 1.0]
        ) {
            ctx.drawLinearGradient(
                leafGrad,
                start: lightStart,
                end: lightEnd,
                options: [.drawsBeforeStartLocation, .drawsAfterEndLocation]
            )
        }

        // Subtle central vein highlight for crisp 3D folded-leaf dimensionality
        let vein = CGMutablePath()
        vein.move(to: base)
        vein.addQuadCurve(to: tip, control: midCtrl)
        ctx.addPath(vein)
        ctx.setStrokeColor(rgba(0xFFFBE0, 0.72).cgColor)
        ctx.setLineWidth(7.5)
        ctx.setLineCap(.round)
        ctx.strokePath()
        ctx.restoreGState()

        // Crisp subtle warm-gold contour + top edge specular rim
        ctx.saveGState()
        ctx.addPath(path)
        ctx.setStrokeColor(rgba(0xA85F08, 0.28).cgColor)
        ctx.setLineWidth(4.0)
        ctx.strokePath()
        ctx.restoreGState()
    }

    // Paint stem first (with cast shadow)
    ctx.saveGState()
    ctx.setShadow(
        offset: CGSize(width: 0, height: -10),
        blur: 18,
        color: rgba(0x281704, 0.28).cgColor
    )
    ctx.addPath(stemPath)
    ctx.setFillColor(rgba(0xDF9820).cgColor)
    ctx.fillPath()
    ctx.restoreGState()

    ctx.saveGState()
    ctx.addPath(stemPath)
    ctx.clip()
    if let stemGrad = CGGradient(
        colorsSpace: cs,
        colors: [
            rgba(0xFCE07E).cgColor,
            rgba(0xE49B21).cgColor,
            rgba(0xB86A0B).cgColor,
        ] as CFArray,
        locations: [0.0, 0.5, 1.0]
    ) {
        ctx.drawLinearGradient(
            stemGrad,
            start: CGPoint(x: 492, y: 558),
            end: CGPoint(x: 534, y: 332),
            options: [.drawsBeforeStartLocation, .drawsAfterEndLocation]
        )
    }
    ctx.restoreGState()

    // Paint left leaf, then right leaf overlapping naturally
    paintSculptedLeaf(
        leftLeaf,
        tip: CGPoint(x: 294, y: 682),
        base: CGPoint(x: 504, y: 510),
        lightStart: CGPoint(x: 310, y: 710),
        lightEnd: CGPoint(x: 495, y: 495),
        midCtrl: CGPoint(x: 392, y: 616)
    )
    paintSculptedLeaf(
        rightLeaf,
        tip: CGPoint(x: 738, y: 726),
        base: CGPoint(x: 518, y: 520),
        lightStart: CGPoint(x: 690, y: 750),
        lightEnd: CGPoint(x: 530, y: 505),
        midCtrl: CGPoint(x: 626, y: 642)
    )

    // Delicate luminous morning spark nestled gracefully above the twin leaves
    let sparkCenter = CGPoint(x: 496, y: 774)
    let sparkR: CGFloat = 26
    let sparkPath = CGMutablePath()
    sparkPath.move(to: CGPoint(x: sparkCenter.x, y: sparkCenter.y + sparkR))
    sparkPath.addQuadCurve(
        to: CGPoint(x: sparkCenter.x + sparkR, y: sparkCenter.y),
        control: CGPoint(x: sparkCenter.x + sparkR * 0.16, y: sparkCenter.y + sparkR * 0.16)
    )
    sparkPath.addQuadCurve(
        to: CGPoint(x: sparkCenter.x, y: sparkCenter.y - sparkR),
        control: CGPoint(x: sparkCenter.x + sparkR * 0.16, y: sparkCenter.y - sparkR * 0.16)
    )
    sparkPath.addQuadCurve(
        to: CGPoint(x: sparkCenter.x - sparkR, y: sparkCenter.y),
        control: CGPoint(x: sparkCenter.x - sparkR * 0.16, y: sparkCenter.y - sparkR * 0.16)
    )
    sparkPath.addQuadCurve(
        to: CGPoint(x: sparkCenter.x, y: sparkCenter.y + sparkR),
        control: CGPoint(x: sparkCenter.x - sparkR * 0.16, y: sparkCenter.y + sparkR * 0.16)
    )
    sparkPath.closeSubpath()

    ctx.saveGState()
    ctx.setShadow(
        offset: .zero,
        blur: 18,
        color: rgba(0xFFF6C2, 0.9).cgColor
    )
    ctx.addPath(sparkPath)
    ctx.setFillColor(rgba(0xFFFDF4, 0.96).cgColor)
    ctx.fillPath()
    ctx.restoreGState()

    // 2h. Tactile Apple glass top rim sheen (fades smoothly to transparent on dark moss bottom)
    ctx.saveGState()
    ctx.addPath(squircle)
    ctx.setLineWidth(6.0)
    ctx.replacePathWithStrokedPath()
    ctx.clip()
    if let rimGrad = CGGradient(
        colorsSpace: cs,
        colors: [
            rgba(0xFFFFFF, 0.72).cgColor,
            rgba(0xFFFFFF, 0.24).cgColor,
            rgba(0xFFFFFF, 0.0).cgColor,
        ] as CFArray,
        locations: [0.0, 0.45, 1.0]
    ) {
        ctx.drawLinearGradient(
            rimGrad,
            start: CGPoint(x: 512, y: 924),
            end: CGPoint(x: 512, y: 240),
            options: []
        )
    }
    ctx.restoreGState()

    // Subtle glossy top-arc highlight
    ctx.saveGState()
    if let topSheen = CGGradient(
        colorsSpace: cs,
        colors: [rgba(0xFFFFFF, 0.30).cgColor, rgba(0xFFFFFF, 0.0).cgColor] as CFArray,
        locations: [0.0, 1.0]
    ) {
        ctx.drawLinearGradient(
            topSheen,
            start: CGPoint(x: 512, y: 924),
            end: CGPoint(x: 512, y: 745),
            options: []
        )
    }
    ctx.restoreGState()

    ctx.restoreGState() // end squircle clip

    // Crisp subtle outer hairline framing (adapts cleanly on both light & dark wallpapers)
    ctx.saveGState()
    ctx.addPath(squircle)
    ctx.setStrokeColor(rgba(0x3A2410, 0.16).cgColor)
    ctx.setLineWidth(2.0)
    ctx.strokePath()
    ctx.restoreGState()

    ctx.restoreGState()
}

// ============================================================================
// 20x20 Multi-Tone Hand-Crafted Pixel Mascot Sprites (Shared with App!)
// ============================================================================

struct MascotSprite {
    let palette: [Character: UInt32]
    let rows: [String]
}

func spriteForMascot(_ kind: String) -> MascotSprite {
    switch kind {
    case "shiba":
        // 20x20 Warm Shiba Inu with dark outline, eye shine, blush, red bandana & golden bell
        return MascotSprite(
            palette: [
                "O": 0x4E2910, // warm dark brown outline
                "D": 0xC67322, // shaded cinnamon
                "M": 0xE59437, // warm Shiba coat
                "H": 0xF5B559, // sunlit coat highlight
                "P": 0xF7B8A2, // soft peach inner ear
                "C": 0xFFF5DF, // creamy fur cheeks & dots
                "E": 0x261409, // dark eyes & nose
                "W": 0xFFFFFF, // crisp eye shine
                "B": 0xF3988E, // rosy cheeks
                "R": 0xC94422, // terracotta bandana
                "r": 0x9F2E14, // bandana shadow
                "G": 0xFAD04B, // golden bell
                "g": 0xFFF6C2, // bell shine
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
                ".OMMMCEMMMMMMECMLMO.".replacingOccurrences(of: "L", with: "M"),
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
        // 20x20 Sleek Valley Black Cat with golden glowing eyes, pink ears & leaf-green bandana
        return MascotSprite(
            palette: [
                "O": 0x171520, // deep ink outline
                "K": 0x2B2838, // sleek charcoal fur
                "S": 0x413D54, // top fur sheen
                "P": 0xF299A8, // soft pink inner ear & nose
                "Y": 0xFACC15, // golden eye
                "y": 0xFEF08A, // bright eye lower glow
                "W": 0xFFFFFF, // crisp eye sparkle
                "B": 0xE07A8B, // subtle cheek blush
                "G": 0x2D7A36, // valley leaf bandana
                "L": 0x52AD52, // bandana highlight
                "D": 0x1E5625, // bandana shadow
                "A": 0xF8D254, // tiny gold charm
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
                ".OKKKKKKKOO#KKKKKKO.".replacingOccurrences(of: "#", with: "K"),
                "..OKKKKKKKKKKKKKKO..",
                "...OOOKKKKKKKKOOO...",
                "...OOGGLLLLLLGGOO...",
                "..OGGGDDGAA#DDGGGO..".replacingOccurrences(of: "#", with: "G"),
                "..OKOGDDGAA#DDGOKO..".replacingOccurrences(of: "#", with: "G"),
                "...OOOGGGGGGGGOOO...",
                "....OKKO....OKKO....",
                ".....OO......OO.....",
            ]
        )
    case "bot":
        // 20x20 Warm Valley Companion Bot with glowing golden sprout antenna & mint visor eyes
        return MascotSprite(
            palette: [
                "O": 0x263242, // crisp slate outline
                "A": 0xFACC15, // golden antenna orb
                "a": 0xFEF08A, // antenna glow
                "M": 0x566D87, // brushed steel chassis
                "H": 0x7E97B3, // sunlit top bevel
                "D": 0x3D4F65, // chassis shadow
                "V": 0x172333, // glossy dark visor
                "v": 0x223349, // visor subtle highlight
                "C": 0x5EEAD4, // cheerful mint-cyan pixel eyes
                "W": 0xFFFFFF, // eye shine
                "B": 0xF49A8E, // warm visor cheek pixels
                "G": 0x4ADE80, // green leaf heart light
                "E": 0xD99A2E, // warm brass trim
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
        // 20x20 Straw-Hat Trace Valley Farmer with rich shading, eye shine, rosy cheeks & overalls
        return MascotSprite(
            palette: [
                "O": 0x4A2A12, // warm dark brown outline
                "H": 0xF8DA74, // sunlit straw highlight
                "S": 0xE2AF3C, // straw midtone
                "D": 0xBA801F, // shaded straw brim
                "R": 0xC84B24, // terracotta hatband & kerchief
                "r": 0x993214, // dark terracotta shadow
                "F": 0xF8CFA2, // warm skin tone
                "f": 0xE5B282, // skin edge shadow
                "E": 0x2B180B, // expressive eyes
                "W": 0xFFFFFF, // eye highlight
                "B": 0xF2998D, // rosy cheeks
                "K": 0xFFF5DE, // cream shirt
                "U": 0x4176AD, // valley denim overalls
                "u": 0x2D5885, // denim shadow
                "L": 0x5F96CC, // denim highlight
                "G": 0xF9D562, // brass overall buttons
                "T": 0x5C3418, // sturdy boots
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

/// Draw the upgraded Apple-crafted Mascot medallion (`88x96` logical coordinate space).
func drawMascotMedallion(
    in ctx: CGContext,
    origin: CGPoint,
    kind: String,
    badgeCount: Int,
    hovered: Bool
) {
    let cs = CGColorSpaceCreateDeviceRGB()
    ctx.saveGState()
    ctx.translateBy(x: origin.x, y: origin.y)

    let lift: CGFloat = hovered ? 1.5 : 0.0
    let cardRect = CGRect(x: 13, y: 22 + lift, width: 62, height: 62)
    let cardPath = CGPath(roundedRect: cardRect, cornerWidth: 18, cornerHeight: 18, transform: nil)

    // 1. Real diffused ambient NSShadow-style elevation (no fake grey oval!)
    ctx.saveGState()
    ctx.setShadow(
        offset: CGSize(width: 0, height: hovered ? -6 : -4),
        blur: hovered ? 13 : 10,
        color: rgba(0x2A180A, hovered ? 0.28 : 0.22).cgColor
    )
    ctx.addPath(cardPath)
    ctx.setFillColor(rgba(0xFFFDF7).cgColor)
    ctx.fillPath()
    ctx.restoreGState()

    // 2. Warm ceramic ivory-parchment gradient fill
    ctx.saveGState()
    ctx.addPath(cardPath)
    ctx.clip()
    if let bgGrad = CGGradient(
        colorsSpace: cs,
        colors: [rgba(0xFFFDF7).cgColor, rgba(0xF5E6C4).cgColor] as CFArray,
        locations: [0.0, 1.0]
    ) {
        ctx.drawLinearGradient(
            bgGrad,
            start: CGPoint(x: cardRect.midX, y: cardRect.maxY),
            end: CGPoint(x: cardRect.midX, y: cardRect.minY),
            options: []
        )
    }

    // Subtle 1px glazed top specular inner highlight
    let innerRect = cardRect.insetBy(dx: 1.0, dy: 1.0)
    let innerPath = CGPath(roundedRect: innerRect, cornerWidth: 17, cornerHeight: 17, transform: nil)
    ctx.addPath(innerPath)
    ctx.setStrokeColor(rgba(0xFFFFFF, 0.85).cgColor)
    ctx.setLineWidth(1.2)
    ctx.strokePath()
    ctx.restoreGState()

    // 3. Hairline outer border (1px translucent warm brown; soft moss-green on hover)
    ctx.saveGState()
    ctx.addPath(cardPath)
    let borderCol = hovered
        ? rgba(0x2D7A36, 0.72)
        : (badgeCount > 0 ? rgba(0xC64C24, 0.48) : rgba(0x4A2B13, 0.22))
    ctx.setStrokeColor(borderCol.cgColor)
    ctx.setLineWidth(hovered ? 1.5 : 1.0)
    ctx.strokePath()
    ctx.restoreGState()

    // 4. Crisp 20x20 multi-tone pixel sprite centered inside cardRect (s = 2.4 -> 48x48)
    let sprite = spriteForMascot(kind)
    let s: CGFloat = 2.4
    let ox = cardRect.minX + (cardRect.width - 20 * s) * 0.5
    let oy = cardRect.minY + (cardRect.height - 20 * s) * 0.5
    ctx.saveGState()
    ctx.setShouldAntialias(false)
    for (rowIdx, row) in sprite.rows.enumerated() {
        for (colIdx, ch) in row.enumerated() {
            guard let hex = sprite.palette[ch] else { continue }
            ctx.setFillColor(rgba(hex).cgColor)
            let drawY = oy + CGFloat(19 - rowIdx) * s
            ctx.fill(CGRect(x: ox + CGFloat(colIdx) * s, y: drawY, width: s, height: s))
        }
    }
    ctx.restoreGState()

    // 5. Hover warm-charcoal pill ("Trace Valley")
    if hovered {
        let tag = "Trace Valley" as NSString
        let attrs: [NSAttributedString.Key: Any] = [
            .font: NSFont.systemFont(ofSize: 9.5, weight: .semibold),
            .foregroundColor: NSColor.white,
        ]
        let sz = tag.size(withAttributes: attrs)
        let pillW = sz.width + 12
        let pillRect = CGRect(x: (88 - pillW) * 0.5, y: 2, width: pillW, height: 15)
        let pillPath = CGPath(roundedRect: pillRect, cornerWidth: 7.5, cornerHeight: 7.5, transform: nil)
        ctx.saveGState()
        ctx.setShadow(offset: CGSize(width: 0, height: -1.5), blur: 4, color: rgba(0x180F08, 0.28).cgColor)
        ctx.addPath(pillPath)
        ctx.setFillColor(rgba(0x24180E, 0.86).cgColor)
        ctx.fillPath()
        ctx.restoreGState()

        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(cgContext: ctx, flipped: false)
        tag.draw(at: NSPoint(x: pillRect.minX + 6, y: pillRect.minY + 1.5), withAttributes: attrs)
        NSGraphicsContext.restoreGraphicsState()
    }

    // 6. Apple-style soft vermilion unread badge pill (only when badgeCount > 0)
    if badgeCount > 0 {
        let txt = (badgeCount > 99 ? "99+" : "\(badgeCount)") as NSString
        let attrs: [NSAttributedString.Key: Any] = [
            .font: NSFont.monospacedDigitSystemFont(ofSize: 10, weight: .bold),
            .foregroundColor: NSColor.white,
        ]
        let tsz = txt.size(withAttributes: attrs)
        let bh: CGFloat = 19
        let bw: CGFloat = max(19, tsz.width + 10)
        let bRect = CGRect(x: cardRect.maxX - bw * 0.65, y: cardRect.maxY - bh * 0.65, width: bw, height: bh)
        let bPath = CGPath(roundedRect: bRect, cornerWidth: bh * 0.5, cornerHeight: bh * 0.5, transform: nil)

        ctx.saveGState()
        ctx.setShadow(offset: CGSize(width: 0, height: -1.5), blur: 4, color: rgba(0x6E180A, 0.35).cgColor)
        ctx.addPath(bPath)
        ctx.setFillColor(rgba(0xD9432B).cgColor)
        ctx.fillPath()
        ctx.restoreGState()

        ctx.saveGState()
        ctx.addPath(bPath)
        ctx.clip()
        if let bGrad = CGGradient(
            colorsSpace: cs,
            colors: [rgba(0xE8563C).cgColor, rgba(0xC5331E).cgColor] as CFArray,
            locations: [0.0, 1.0]
        ) {
            ctx.drawLinearGradient(
                bGrad,
                start: CGPoint(x: bRect.midX, y: bRect.maxY),
                end: CGPoint(x: bRect.midX, y: bRect.minY),
                options: []
            )
        }
        ctx.restoreGState()

        ctx.saveGState()
        ctx.addPath(bPath)
        ctx.setStrokeColor(rgba(0xFFFFFF, 0.96).cgColor)
        ctx.setLineWidth(1.5)
        ctx.strokePath()
        ctx.restoreGState()

        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(cgContext: ctx, flipped: false)
        txt.draw(
            at: NSPoint(x: bRect.midX - tsz.width * 0.5, y: bRect.midY - tsz.height * 0.5 + 0.5),
            withAttributes: attrs
        )
        NSGraphicsContext.restoreGraphicsState()
    }

    ctx.restoreGState()
}

// ============================================================================
// PNG Writer & Preview Sheets
// ============================================================================

func renderPNG(width: Int, height: Int, scale: CGFloat = 1.0, to path: String, draw: (CGContext) -> Void) throws {
    let pw = Int(CGFloat(width) * scale)
    let ph = Int(CGFloat(height) * scale)
    guard let rep = NSBitmapImageRep(
        bitmapDataPlanes: nil,
        pixelsWide: pw,
        pixelsHigh: ph,
        bitsPerSample: 8,
        samplesPerPixel: 4,
        hasAlpha: true,
        isPlanar: false,
        colorSpaceName: .calibratedRGB,
        bytesPerRow: 0,
        bitsPerPixel: 0
    ) else {
        throw NSError(domain: "generate_icon", code: 1, userInfo: [NSLocalizedDescriptionKey: "Failed to allocate bitmap"])
    }
    rep.size = NSSize(width: width, height: height)
    guard let nsCtx = NSGraphicsContext(bitmapImageRep: rep) else {
        throw NSError(domain: "generate_icon", code: 2, userInfo: [NSLocalizedDescriptionKey: "Failed to create context"])
    }
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = nsCtx
    let ctx = nsCtx.cgContext
    ctx.clear(CGRect(x: 0, y: 0, width: width, height: height))
    draw(ctx)
    NSGraphicsContext.restoreGraphicsState()

    guard let png = rep.representation(using: .png, properties: [:]) else {
        throw NSError(domain: "generate_icon", code: 3, userInfo: [NSLocalizedDescriptionKey: "Failed to encode PNG"])
    }
    try png.write(to: URL(fileURLWithPath: path))
}

func generateIconSheet(to path: String) throws {
    // 1160 x 440 @ 2x: Left half macOS Light desktop, Right half macOS Dark desktop
    let w = 1160
    let h = 440
    try renderPNG(width: w, height: h, scale: 2.0, to: path) { ctx in
        // Light half
        ctx.setFillColor(rgba(0xF2EFE9).cgColor)
        ctx.fill(CGRect(x: 0, y: 0, width: w / 2, height: h))
        // Dark half
        ctx.setFillColor(rgba(0x1B1D23).cgColor)
        ctx.fill(CGRect(x: w / 2, y: 0, width: w / 2, height: h))

        let specs: [(CGFloat, CGFloat, String)] = [
            (256, 36, "256px"),
            (128, 308, "128px"),
            (64, 452, "64px"),
            (32, 526, "32px"),
        ]

        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(cgContext: ctx, flipped: false)

        for (halfIdx, isDark) in [(0, false), (1, true)] {
            let baseX = CGFloat(halfIdx * (w / 2))
            let title = (isDark ? "macOS Dark Desktop" : "macOS Light Desktop") as NSString
            let titleAttrs: [NSAttributedString.Key: Any] = [
                .font: NSFont.systemFont(ofSize: 15, weight: .semibold),
                .foregroundColor: isDark ? rgba(0xE8E6E0) : rgba(0x3A2718),
            ]
            title.draw(at: NSPoint(x: baseX + 36, y: CGFloat(h) - 44), withAttributes: titleAttrs)

            for (sz, xOff, label) in specs {
                let yPos = 96 + (256 - sz) * 0.5
                ctx.saveGState()
                ctx.translateBy(x: baseX + xOff, y: yPos)
                drawTraceValleyAppIcon(in: ctx, size: sz)
                ctx.restoreGState()

                let lbl = label as NSString
                let lblAttrs: [NSAttributedString.Key: Any] = [
                    .font: NSFont.monospacedDigitSystemFont(ofSize: 12, weight: .medium),
                    .foregroundColor: isDark ? rgba(0x9BA3B4) : rgba(0x705B48),
                ]
                let lsz = lbl.size(withAttributes: lblAttrs)
                lbl.draw(
                    at: NSPoint(x: baseX + xOff + (sz - lsz.width) * 0.5, y: 54),
                    withAttributes: lblAttrs
                )
            }
        }
        NSGraphicsContext.restoreGraphicsState()
    }
}

func generateMascotSheet(to path: String) throws {
    // 960 x 460 @ 2x: Top row Light desktop, Bottom row Dark desktop
    // Columns: farmer (rest), shiba (badge=3), cat (hovered), bot (rest + badge=7)
    let w = 960
    let h = 460
    try renderPNG(width: w, height: h, scale: 2.0, to: path) { ctx in
        // Top half: Light desktop
        ctx.setFillColor(rgba(0xF2EFE9).cgColor)
        ctx.fill(CGRect(x: 0, y: h / 2, width: w, height: h / 2))
        // Bottom half: Dark desktop
        ctx.setFillColor(rgba(0x1B1D23).cgColor)
        ctx.fill(CGRect(x: 0, y: 0, width: w, height: h / 2))

        let items: [(String, Int, Bool, String)] = [
            ("farmer", 0, false, "Farmer · 静息待命"),
            ("shiba", 3, false, "Shiba · 角标提醒"),
            ("cat", 0, true, "Cat · 悬停上浮"),
            ("bot", 7, true, "Bot · 悬停+角标"),
        ]

        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(cgContext: ctx, flipped: false)

        for (rowIdx, isDark) in [(0, false), (1, true)] {
            let baseY: CGFloat = isDark ? 0 : CGFloat(h / 2)
            let hdr = (isDark ? "Dark Desktop (2x Retina)" : "Light Desktop (2x Retina)") as NSString
            let hdrAttrs: [NSAttributedString.Key: Any] = [
                .font: NSFont.systemFont(ofSize: 14, weight: .semibold),
                .foregroundColor: isDark ? rgba(0xE8E6E0) : rgba(0x3A2718),
            ]
            hdr.draw(at: NSPoint(x: 34, y: baseY + CGFloat(h / 2) - 34), withAttributes: hdrAttrs)

            for (i, item) in items.enumerated() {
                let colCenterX = CGFloat(120 + i * 240)
                let ox = colCenterX - 44
                let oy = baseY + 62
                drawMascotMedallion(
                    in: ctx,
                    origin: CGPoint(x: ox, y: oy),
                    kind: item.0,
                    badgeCount: item.1,
                    hovered: item.2
                )
                let lbl = item.3 as NSString
                let lblAttrs: [NSAttributedString.Key: Any] = [
                    .font: NSFont.systemFont(ofSize: 12, weight: .medium),
                    .foregroundColor: isDark ? rgba(0xA4ACBE) : rgba(0x6B5644),
                ]
                let lsz = lbl.size(withAttributes: lblAttrs)
                lbl.draw(at: NSPoint(x: colCenterX - lsz.width * 0.5, y: baseY + 26), withAttributes: lblAttrs)
            }
            _ = rowIdx
        }
        NSGraphicsContext.restoreGraphicsState()
    }
}

func writeIcns(from iconsetDir: String, to icnsPath: String) throws {
    // Standard Apple macOS PNG-backed ICNS chunks (macOS 10.7+ through Sequoia/Tahoe)
    let entries: [(String, String)] = [
        ("icp4", "icon_16x16.png"),       // 16x16
        ("icp5", "icon_32x32.png"),       // 32x32
        ("icp6", "icon_32x32@2x.png"),    // 64x64
        ("ic07", "icon_128x128.png"),     // 128x128
        ("ic08", "icon_256x256.png"),     // 256x256
        ("ic09", "icon_512x512.png"),     // 512x512
        ("ic10", "icon_512x512@2x.png"),  // 1024x1024 (512@2x)
        ("ic11", "icon_16x16@2x.png"),    // 32x32 (16@2x)
        ("ic12", "icon_32x32@2x.png"),    // 64x64 (32@2x)
        ("ic13", "icon_128x128@2x.png"),  // 256x256 (128@2x)
        ("ic14", "icon_256x256@2x.png"),  // 512x512 (256@2x)
    ]
    var body = Data()
    for (tag, filename) in entries {
        let p = (iconsetDir as NSString).appendingPathComponent(filename)
        let png = try Data(contentsOf: URL(fileURLWithPath: p))
        body.append(contentsOf: tag.utf8)
        var chunkLen = UInt32(8 + png.count).bigEndian
        withUnsafeBytes(of: &chunkLen) { body.append(contentsOf: $0) }
        body.append(png)
    }
    var out = Data("icns".utf8)
    var totalLen = UInt32(8 + body.count).bigEndian
    withUnsafeBytes(of: &totalLen) { out.append(contentsOf: $0) }
    out.append(body)
    try out.write(to: URL(fileURLWithPath: icnsPath), options: .atomic)
}

// ============================================================================
// CLI Entrypoint
// Usage: generate_icon <output_iconset_dir> [--icns <path>] [--icon-sheet <path>] [--mascot-sheet <path>]
// ============================================================================

let args = CommandLine.arguments
guard args.count >= 2 else {
    fputs("Usage: generate_icon <output_iconset_dir> [--icns <path>] [--icon-sheet <path>] [--mascot-sheet <path>]\n", stderr)
    exit(1)
}

let iconsetDir = args[1]
var icnsOutPath: String? = nil
var iconSheetPath = "/tmp/trace-valley-icon-sheet.png"
var mascotSheetPath = "/tmp/trace-valley-mascot-sheet.png"

var idx = 2
while idx + 1 < args.count {
    if args[idx] == "--icns" {
        icnsOutPath = args[idx + 1]
        idx += 2
    } else if args[idx] == "--icon-sheet" {
        iconSheetPath = args[idx + 1]
        idx += 2
    } else if args[idx] == "--mascot-sheet" {
        mascotSheetPath = args[idx + 1]
        idx += 2
    } else {
        idx += 1
    }
}

do {
    try FileManager.default.createDirectory(atPath: iconsetDir, withIntermediateDirectories: true)

    // Logical size + scale so @2x files carry true 144 DPI metadata for macOS `iconutil`
    let sizes: [(String, Int, CGFloat)] = [
        ("icon_16x16.png", 16, 1.0),
        ("icon_16x16@2x.png", 16, 2.0),
        ("icon_32x32.png", 32, 1.0),
        ("icon_32x32@2x.png", 32, 2.0),
        ("icon_128x128.png", 128, 1.0),
        ("icon_128x128@2x.png", 128, 2.0),
        ("icon_256x256.png", 256, 1.0),
        ("icon_256x256@2x.png", 256, 2.0),
        ("icon_512x512.png", 512, 1.0),
        ("icon_512x512@2x.png", 512, 2.0),
    ]

    for (name, pt, sc) in sizes {
        let outFile = (iconsetDir as NSString).appendingPathComponent(name)
        try renderPNG(width: pt, height: pt, scale: sc, to: outFile) { ctx in
            drawTraceValleyAppIcon(in: ctx, size: CGFloat(pt))
        }
    }

    if let icnsOutPath {
        try writeIcns(from: iconsetDir, to: icnsOutPath)
    }

    try generateIconSheet(to: iconSheetPath)
    try generateMascotSheet(to: mascotSheetPath)
    print("Generated iconset at \(iconsetDir), icon sheet at \(iconSheetPath), mascot sheet at \(mascotSheetPath)")
} catch {
    fputs("generate_icon error: \(error)\n", stderr)
    exit(1)
}
