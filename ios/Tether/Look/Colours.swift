import os
import SwiftUI

extension Tone {
    var color: Color { Color(uiColor: ui) }

    /// For small words: as light as the others with Increase Contrast.
    fileprivate var clearer: Color {
        let (usual, ink) = (ui, Tone.ink.ui)
        return Color(uiColor: UIColor { $0.accessibilityContrast == .high ? ink : usual })
    }

    static let ink = Tone(0.94, 0.024, 84)
    static let ground = Tone(0.207, 0.01, 273)
    static let side = Tone(0.176, 0.007, 275)
    static let up = Tone(0.249, 0.013, 275)
    static let dim = Tone(0.765, 0.014, 84).ui
}

/// What everything is painted with. Tether is dark, whatever the phone is set to.
private enum Paint {
    static let side = Tone.side.color
    static let ground = Tone.ground.color
    static let up = Tone.up.color
    static let higher = Tone(0.294, 0.017, 277).color
    static let highest = Tone(0.346, 0.02, 275).color
    static let ink = Tone.ink.color
    static let dim = Tone(0.765, 0.014, 84).clearer
    static let faint = Tone(0.66, 0.012, 84).clearer
    static let rule = Tone(0.28, 0.014, 275).color
    static let bad = Tone(0.7, 0.13, 22).color
    static let leave = Tone(0.62, 0.15, 24).color
    static let good = Tone(0.62, 0.1, 165).color
    static let warned = Tone(0.84, 0.1, 88).color
    static let paper = Tone(0.94, 0.012, 75).color
    static let print = Tone(0.22, 0.015, 275).color
    static let linked = Tone(0.76, 0.11, 250).color
}

extension ShapeStyle where Self == Color {
    /// Grounds, each lighter than the one before: behind the list, behind a chat, what lies on those (a field, a
    /// sheet), what lies on that (a button, a row), and what's pressed or chosen there.
    static var side: Color { Paint.side }
    static var ground: Color { Paint.ground }
    static var up: Color { Paint.up }
    static var higher: Color { Paint.higher }
    static var highest: Color { Paint.highest }
    /// Words, and less important ones.
    static var ink: Color { Paint.ink }
    static var dim: Color { Paint.dim }
    static var faint: Color { Paint.faint }
    /// Thin lines.
    static var rule: Color { Paint.rule }
    /// Something went wrong, or will be gone; hanging up; switched on; careful.
    static var bad: Color { Paint.bad }
    static var leave: Color { Paint.leave }
    static var good: Color { Paint.good }
    static var warned: Color { Paint.warned }
    /// What's said for a moment, over everything: light with dark words.
    static var paper: Color { Paint.paper }
    static var print: Color { Paint.print }
    /// What leads out of Tether, whoever wrote it. (SwiftUI has a `link` of its own.)
    static var linked: Color { Paint.linked }
}

extension Hue {
    private struct Shades {
        let line, turned, on, after, soft, letters: Color
        let both, pale, face: Gradient
        let low, middle, high: Color
        let mine, count: Color
    }

    private static let shades: [Shades] = all.map { hue in
        let parts = [0, 0.5, 1].map(hue.at)
        func paler(_ tone: Tone) -> Color { Tone(0.87, tone.strong * 0.8, tone.kind).color }
        return Shades(
            line: hue.first.color, turned: hue.second.color, on: hue.touch(0.215, 0.045).color, after: paler(hue.second),
            soft: hue.touch(0.82, 0.035).color, letters: hue.written.color, both: Gradient(colors: parts.map(\.color)),
            pale: Gradient(colors: parts.map(paler)), face: Gradient(colors: [hue.upper.color, hue.lower.color]),
            low: hue.touch(0.243, 0.036).color, middle: hue.touch(0.305, 0.057).color, high: hue.touch(0.365, 0.073).color,
            mine: hue.touch(0.29, 0.06).color, count: Tone(0.85, hue.first.strong * 0.84, hue.first.kind).color
        )
    }

    /// The first of both, for signs and buttons too, and the second, which the line has turned to beside what they say.
    var line: Color { Self.shades[number].line }
    var turned: Color { Self.shades[number].turned }
    /// From one to the other.
    var both: Gradient { Self.shades[number].both }
    /// That across a name, and round a picture: to the right, and a little down.
    var across: LinearGradient { LinearGradient(gradient: both, startPoint: .leading, endPoint: .trailing) }
    var ring: LinearGradient { LinearGradient(gradient: both, startPoint: Self.from, endPoint: Self.to) }
    /// Names beside pictures, on the usual ground, and signs after them.
    var pale: LinearGradient { LinearGradient(gradient: Self.shades[number].pale, startPoint: .leading, endPoint: .trailing) }
    var after: Color { Self.shades[number].after }
    /// Under the letters that stand for a picture, and those.
    var face: LinearGradient { LinearGradient(gradient: Self.shades[number].face, startPoint: .topLeading, endPoint: .bottomTrailing) }
    var letters: Color { Self.shades[number].letters }
    /// Words on the first.
    var on: Color { Self.shades[number].on }
    /// Small words on one of the grounds below.
    var soft: Color { Self.shades[number].soft }
    /// Dark grounds with a touch of it, each lighter than the one before.
    var low: Color { Self.shades[number].low }
    var middle: Color { Self.shades[number].middle }
    var high: Color { Self.shades[number].high }
    /// Under a reaction of theirs, and how many there are.
    var mine: Color { Self.shades[number].mine }
    var count: Color { Self.shades[number].count }
}

extension Hue {
    private static let down = Spot(0.45, 0.215)
    private static let (from, to) = (UnitPoint(x: 0.5 - down.x, y: 0.5 - down.y), UnitPoint(x: 0.5 + down.x, y: 0.5 + down.y))

    /// From the middle of something this large to where the second colour is reached.
    static func tilt(_ size: Spot) -> Spot { size * down }

    /// Which part of the way from the first colour to the second that side of somebody has, whose ring goes round them.
    static func spot(_ side: Spot) -> Double { min(max(0.5 + (side * down).sum() / max(side.long, 0.001), 0), 1) }
}

/// From somebody's colours to somebody else's. The core says what's between them.
struct Way {
    let tones: [Tone]
    let gradient: Gradient

    private static let known = OSAllocatedUnfairLock(initialState: [Int: Way]())

    /// From so far between both of the one's to so far between both of the other's, straight over; where there's nothing else
    /// on a piece of the line it `lingers` with each of them for a while.
    static func from(_ one: Hue, _ leaves: Double, to other: Hue, _ comes: Double, lingers: Bool = false) -> Way {
        // As exact as anybody sees.
        let (leaves, comes) = (Int((leaves * 8).rounded()), Int((comes * 8).rounded()))
        let which = (((one.number * 100 + other.number) * 10 + leaves) * 10 + comes) * 2 + (lingers ? 1 : 0)
        return known.withLock { known in
            if let way = known[which] { return way }
            let (from, to) = (one.at(Double(leaves) / 8).told, other.at(Double(comes) / 8).told)
            let way = Way(hueWay(from: from, to: to, lingers: lingers).map(Tone.init))
            known[which] = way
            return way
        }
    }

    init(_ tones: [Tone]) { (self.tones, gradient) = (tones, Gradient(colors: tones.map(\.color))) }
}

/// Who has which colours, by name: letter pictures and names only know that. They're their picture's, or those for their
/// name that nobody else has whom one knows (the core sees to that).
@MainActor @Observable
final class Hues {
    static let shared = Hues()
    private var known: [String: Hue] = [:]

    static func of(_ name: String) -> Hue { shared.known[name] ?? Hue(Int(hueOf(name: name))) }

    func know(_ hues: [String: Hue]?) {
        if let hues, hues != known { known = hues }
    }

    /// The colours of everybody in these chats, and of the groups. New pictures are looked at here, so it can take a
    /// moment.
    nonisolated static func given(_ chats: [Conversation], _ client: TetherClient) -> [String: Hue]? {
        let (people, groups) = chats.names
        guard var hues = try? client.hues(people: people, groups: groups) else { return nil }
        if !hues.unseen.isEmpty {
            for id in hues.unseen {
                let picture = (try? client.picture(id: id)).flatMap { $0 }.flatMap(UIImage.init(data:))
                try? client.lookAtPicture(id: id, rgba: picture.flatMap(square) ?? Data())
            }
            guard let now = try? client.hues(people: people, groups: groups) else { return nil }
            hues = now
        }
        return hues.of.mapValues { Hue(Int($0)) }
    }

    /// The middle square of a picture, small, as RGBA bytes.
    nonisolated static func square(_ picture: UIImage) -> Data? {
        let side = 96
        guard let image = picture.cgImage, let space = CGColorSpace(name: CGColorSpace.sRGB),
            let context = CGContext(
                data: nil, width: side, height: side, bitsPerComponent: 8, bytesPerRow: side * 4, space: space,
                bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
            )
        else { return nil }
        let scale = Double(side) / Double(max(min(image.width, image.height), 1))
        let (width, height) = (Double(image.width) * scale, Double(image.height) * scale)
        context.interpolationQuality = .high
        context.draw(image, in: CGRect(x: (Double(side) - width) / 2, y: (Double(side) - height) / 2, width: width, height: height))
        return context.data.map { Data(bytes: UnsafeRawPointer($0), count: side * side * 4) }
    }
}

private struct MyHue: EnvironmentKey {
    static let defaultValue = Hue(1)
}

private struct TheirHue: EnvironmentKey {
    static let defaultValue: Hue? = nil
}

extension EnvironmentValues {
    /// Your own colours: what's chosen, switched on or to be tapped wears the first.
    var mine: Hue {
        get { self[MyHue.self] }
        set { self[MyHue.self] = newValue }
    }

    /// Of whoever says what's shown there; else yours.
    var speaker: Hue {
        get { self[TheirHue.self] ?? mine }
        set { self[TheirHue.self] = newValue }
    }
}
