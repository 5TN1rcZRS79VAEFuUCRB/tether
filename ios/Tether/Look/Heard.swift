import Foundation

/// How loud a voice is, for the line that trembles with it. It's taken from the sound itself, as it's played or sent:
/// the server says it only a few times a second, and late. The same as in Tether for computers.
struct Heard {
    /// Less is silence, in decibels below the loudest there can be, and a voice doesn't get louder than the other.
    private static let quiet = -48.0
    private static let full = -16.0
    /// Something is a voice when it's this much louder than the noise there is.
    private static let overNoise = 8.0
    /// Nobody talks this long without a gap between two sounds. The least there was in twice this time is the noise.
    private static let stretch = 1.5
    /// What's left of a sound after each 10 ms of something quieter. It's asked for less often than that.
    private static let left = 0.85
    /// Nobody listens any more once there was nothing for this long.
    private static let old = 0.5

    /// How loud it was just now: a share of the loudest there can be.
    private var level = 0.0
    /// The least there was in this stretch of time and in the one before, in decibels, and since when this one is.
    private var least = (now: 0.0, before: 0.0)
    private var since: TimeInterval?
    private var at: TimeInterval?

    /// A piece of it, that many seconds long.
    mutating func sound(_ loud: Double, lasting: TimeInterval, at now: TimeInterval) {
        at = now
        level = max(loud, level * pow(Self.left, lasting / 0.01))
        let loud = Self.decibels(loud)
        if let since, now - since < Self.stretch {
            least.now = min(least.now, loud)
        } else {
            least = (loud, since == nil ? loud : least.now)
            since = now
        }
    }

    /// From 0 to 1. None if there's nothing to go by.
    func loudness(at now: TimeInterval) -> Double? {
        guard let at, now - at <= Self.old else { return nil }
        // A long loud note isn't noise.
        let least = min(max(min(least.now, least.before) + Self.overNoise, Self.quiet), Self.full - 10)
        return min(max((Self.decibels(level) - least) / (Self.full - least), 0), 1)
    }

    /// The same for what the server says somebody's level is.
    static func said(_ level: Float) -> Double {
        min(max((decibels(Double(level)) - quiet) / (full - quiet), 0), 1)
    }

    private static func decibels(_ level: Double) -> Double { 20 * log10(max(level, 1e-5)) }
}
