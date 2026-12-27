import SwiftUI

extension Tone {
    var ui: UIColor {
        let (red, green, blue) = parts
        return UIColor(red: red, green: green, blue: blue, alpha: 1)
    }

    var color: Color { Color(uiColor: ui) }

    /// For small words: as light as the others with Increase Contrast.
    fileprivate var clearer: Color {
        let (usual, ink) = (ui, Tone.ink.ui)
        return Color(uiColor: UIColor { $0.accessibilityContrast == .high ? ink : usual })
    }

    static let ink = Tone(0.94, 0.024, 84)
    static let ground = Tone(0.207, 0.01, 273)
    static let side = Tone(0.176, 0.007, 275)
    static let dim = Tone(0.765, 0.014, 84).ui
}

/// What everything is painted with. Tether is dark, whatever the phone is set to.
private enum Paint {
    static let side = Tone.side.color
    static let ground = Tone.ground.color
    static let up = Tone(0.249, 0.013, 275).color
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
}

extension Hue {
    private struct Shades {
        let line, on, faint, soft: Color
        let low, middle, high: Color
        let mine, count: Color
    }

    private static let shades: [Shades] = all.map { hue in
        Shades(
            line: hue.itself.color, on: hue.touch(0.215, 0.035).color,
            faint: hue.paler(0.9, 0.53).color, soft: hue.touch(0.82, 0.027).color,
            low: hue.touch(0.238, 0.02).color, middle: hue.touch(0.3, 0.034).color, high: hue.touch(0.36, 0.046).color,
            mine: hue.touch(0.285, 0.038).color, count: hue.paler(0.85, 0.84).color
        )
    }

    /// The colour itself, for lines and names.
    var line: Color { Self.shades[number].line }
    /// Words on it.
    var on: Color { Self.shades[number].on }
    /// Names under pictures, on the usual ground.
    var name: Color { Self.shades[number].faint }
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

/// Who has which colour, by name: letter pictures and names only know that. It's their picture's, or one for their name
/// that nobody else has whom one knows (the core sees to that).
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
        var people: [String: String] = [:], groups: [String: String] = [:]
        for chat in chats {
            for person in chat.members { people[person.userId] = person.username }
            if chat.kind == .group { groups[chat.id] = chat.title }
        }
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
    /// Your own colour: what's chosen, switched on or to be tapped wears it.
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
