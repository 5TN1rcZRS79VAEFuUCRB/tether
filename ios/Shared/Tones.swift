import Foundation

/// A colour as eyes see it (OKLCH): how light it is from 0 to 1, how strong from grey at 0 to about 0.3, and of
/// which kind, as an angle. So everybody's stands out as much as anybody else's.
struct Tone: Equatable {
    let light: Double
    let strong: Double
    let kind: Double

    init(_ light: Double, _ strong: Double, _ kind: Double) {
        (self.light, self.strong, self.kind) = (light, strong, kind)
    }

    /// As the core says it.
    init(_ tone: HueTone) { self.init(tone.light, tone.strong, tone.angle) }

    var told: HueTone { HueTone(light: light, strong: strong, angle: kind) }

    /// How far it is to that one round the circle of all kinds, in degrees: 180 at most.
    func apart(_ other: Tone) -> Double { abs(remainder(other.kind - kind, 360)) }

    /// Red, green and blue as screens have them, from 0 to 1.
    var parts: (red: Double, green: Double, blue: Double) {
        let angle = kind * .pi / 180
        let (a, b) = (strong * cos(angle), strong * sin(angle))
        let long = pow(light + 0.3963377774 * a + 0.2158037573 * b, 3)
        let middle = pow(light - 0.1055613458 * a - 0.0638541728 * b, 3)
        let short = pow(light - 0.0894841775 * a - 1.2914855480 * b, 3)
        func part(_ linear: Double) -> Double {
            let linear = min(max(linear, 0), 1)
            return linear <= 0.0031308 ? 12.92 * linear : 1.055 * pow(linear, 1 / 2.4) - 0.055
        }
        return (
            part(4.0767416621 * long - 3.3077115913 * middle + 0.2309699292 * short),
            part(-1.2684380046 * long + 2.6097574011 * middle - 0.3413193965 * short),
            part(-0.0041960863 * long - 0.7034186147 * middle + 1.7076147010 * short)
        )
    }
}

/// Somebody's two colours. The ring round their picture, or the letters in its place, their name and their piece of the
/// line go from one to the other. What's small or there to be tapped only wears the first. Which ones are whose, and what
/// they look like, the core says (core/src/hue.rs).
struct Hue: Hashable {
    private static let looks = hueColours()

    let number: Int

    init(_ number: Int) { self.number = Self.looks.indices.contains(number) ? number : 0 }

    static var all: [Hue] { looks.indices.map { Hue($0) } }

    var first: Tone { Tone(Self.looks[number].first) }
    var second: Tone { Tone(Self.looks[number].second) }

    /// Under the letters that stand for a picture, from the upper left to the lower right, and those.
    var upper: Tone { Tone(Self.looks[number].upper) }
    var lower: Tone { Tone(Self.looks[number].lower) }
    var written: Tone { touch(0.965, 0.03) }

    /// What's between both: 0 is the first, and 1 the second.
    func at(_ part: Double) -> Tone {
        let (one, other, part) = (first, second, min(max(part, 0), 1))
        return Tone(
            one.light + (other.light - one.light) * part, one.strong + (other.strong - one.strong) * part,
            one.kind + remainder(other.kind - one.kind, 360) * part
        )
    }

    /// A touch of the first, on something this light.
    func touch(_ light: Double, _ strong: Double) -> Tone { Tone(light, strong, first.kind) }
}
