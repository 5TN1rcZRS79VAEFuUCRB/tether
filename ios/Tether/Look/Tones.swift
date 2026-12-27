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

/// Somebody's colour: their name, the ring round their picture, their piece of the line and whatever else is theirs
/// wear it. Which one is whose, and what they look like, the core says (core/src/hue.rs).
struct Hue: Hashable {
    private static let looks = hueTones()

    let number: Int

    init(_ number: Int) { self.number = Self.looks.indices.contains(number) ? number : 0 }

    static var all: [Hue] { looks.indices.map { Hue($0) } }

    /// The colour itself, for lines and names.
    var itself: Tone { Tone(Self.looks[number].light, Self.looks[number].strong, Self.looks[number].angle) }

    /// The same, only this light, and with this much of its strength.
    func paler(_ light: Double, _ part: Double) -> Tone { Tone(light, itself.strong * part, itself.kind) }

    /// A touch of it, on something this light.
    func touch(_ light: Double, _ strong: Double) -> Tone {
        Tone(light, strong * Self.looks[number].touch, Self.looks[number].ground)
    }
}
