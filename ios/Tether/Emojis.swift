import Accessibility
import ImageIO
import SwiftUI

/// The emojis that people made themselves: which ones are yours, and what all those look like that are shown. (The core
/// fetches and decrypts them.) All places that show the same one share its picture.
@MainActor
@Observable
final class Emojis {
    /// Yours, the last one added first.
    private(set) var own: [CustomEmoji] = []

    @ObservationIgnored private let client: () -> TetherClient?
    /// Gets the picture of one, as large as it's needed.
    @ObservationIgnored private let read: (_ id: String, _ side: Int) async -> EmojiLook.Found
    @ObservationIgnored private var asked = 0
    /// All those that something shows, or that are kept,
    @ObservationIgnored private let looks = NSMapTable<NSString, EmojiLook>.strongToWeakObjects()
    /// and those that are kept, the one that was asked for last at the end.
    @ObservationIgnored private var kept: [EmojiLook] = []

    /// The most memory (in bytes) for these.
    private static let most = 24_000_000

    convenience init(_ client: @escaping () -> TetherClient?) {
        self.init(client, own: []) { id, side in
            guard let client = client() else { return .coming }
            let found = try? await offMain { () -> EmojiLook.Found in
                switch try client.emojiPicture(id: id) {
                case .here(let picture, _): EmojiLook.read(picture, side: side)
                case .coming: .coming
                case .gone: .gone
                }
            }
            return found ?? .coming
        }
    }

    init(_ client: @escaping () -> TetherClient?, own: [CustomEmoji], read: @escaping (_ id: String, _ side: Int) async -> EmojiLook.Found) {
        (self.client, self.own, self.read) = (client, own, read)
    }

    /// What that one looks like. It's read when something shows it.
    func look(_ id: String) -> EmojiLook {
        let look = looks.object(forKey: id as NSString) ?? new(id)
        if kept.last !== look {
            kept.removeAll { $0 === look }
            kept.append(look)
        }
        return look
    }

    private func new(_ id: String) -> EmojiLook {
        let look = EmojiLook { [read] side in await read(id, side) } onRead: { [weak self] in self?.tidy() }
        looks.setObject(look, forKey: id as NSString)
        return look
    }

    /// Read these before they're shown, as large as they'll be (in points).
    func look(up those: [String: CGFloat]) async {
        let scale = UITraitCollection.current.displayScale
        for read in those.compactMap({ look($0.key).needs($0.value * scale) }) { await read.value }
    }

    /// It's here now, or gone.
    func changed(_ id: String) { looks.object(forKey: id as NSString)?.changed() }

    func readOwn() async {
        guard let client = client() else { return }
        asked += 1
        let mine = asked
        // One that was asked for later knows better.
        guard let read = try? await offMain({ try client.ownEmojis() }), mine == asked else { return }
        if own != read { own = read }
    }

    /// Those that `written` may be the start of, yours first.
    func find(_ written: String) async -> [OfferedEmoji] {
        guard let client = client() else { return [] }
        return (try? await offMain { try client.findEmoji(written: written, most: 4).filter(\.canBeDrawn) }) ?? []
    }

    /// The first few of those in all of this that can still be saved: said, or reacted with.
    func theirs(in messages: [Message]) -> [CustomEmoji] {
        var known = Set(own.map(\.id))
        let all = messages.flatMap { one in
            let said = switch one.body {
            case .text(_, _, let emojis): emojis
            case .attachment(let attachment): attachment.emojis
            default: [CustomEmoji]()
            }
            return said + one.reactions.compactMap(\.custom)
        }
        return Array(all.filter { known.insert($0.id).inserted && !look($0.id).gone }.prefix(6))
    }

    /// Those of an account that's gone.
    func forget() {
        asked += 1
        own = []
        kept = []
        looks.removeAllObjects()
    }

    private func tidy() {
        var bytes = kept.reduce(0) { $0 + $1.bytes }
        kept.removeAll { look in
            guard bytes > Self.most, look.bytes > 0 else { return false }
            bytes -= look.bytes
            return true
        }
    }
}

/// One of the emojis that somebody made. While it's on its way there's nothing of it.
@MainActor
@Observable
final class EmojiLook {
    /// What there is of one.
    enum Found: Sendable {
        case coming, gone
        /// `largest`: it can't be had any larger.
        case here([Size], largest: Bool)
    }

    /// One picture, or all of those of one that moves, a clear pixel after each.
    struct Size: @unchecked Sendable {
        let image: CGImage
        let wide, high: Int
        var across = 1
        /// How long each of them stays, in seconds.
        var stays: [Double] = []

        var longest: Int { max(wide, high) }
        var bytes: Int { image.bytesPerRow * image.height }

        /// Where that one is in the picture of all, whose sides are 1.
        func part(_ number: Int) -> CGRect {
            let (x, y) = (number % across * (wide + 1), number / across * (high + 1))
            let (all, down) = (CGFloat(image.width), CGFloat(image.height))
            return CGRect(x: CGFloat(x) / all, y: CGFloat(y) / down, width: CGFloat(wide) / all, height: CGFloat(high) / down)
        }
    }

    /// The smallest first.
    private(set) var sizes: [Size] = []
    /// It can't be had any more: its name has to do.
    private(set) var gone = false
    var here: Bool { !sizes.isEmpty }

    /// As large as it was asked for, in pixels.
    @ObservationIgnored private var side = 0
    @ObservationIgnored private var largest = false
    @ObservationIgnored private var reading: Task<Void, Never>?
    @ObservationIgnored private let read: (Int) async -> Found
    @ObservationIgnored private let onRead: () -> Void
    var bytes: Int { sizes.reduce(0) { $0 + $1.bytes } }

    init(_ read: @escaping (_ side: Int) async -> Found, onRead: @escaping () -> Void = {}) {
        (self.read, self.onRead) = (read, onRead)
    }

    /// One that isn't kept yet.
    convenience init(_ picture: Data) {
        self.init { side in (try? await offMain { Self.read(picture, side: side) }) ?? .gone }
    }

    /// In pixels: whatever is a bit smaller is made of these.
    nonisolated private static let sides = [64, 80, 96, 128, 192, 256]
    /// None is shown any smaller.
    nonisolated private static let smallest = 40

    /// It'll be that large, in pixels: if it has to be read for that, what does it.
    @discardableResult
    func needs(_ pixels: CGFloat) -> Task<Void, Never>? {
        let wanted = Self.sides.first { CGFloat($0) >= pixels } ?? Self.sides[Self.sides.count - 1]
        if wanted > side, !largest {
            side = wanted
            start()
        }
        return reading
    }

    fileprivate func changed() {
        if !here, side > 0 { start() }
    }

    private func start() {
        reading?.cancel()
        reading = Task {
            let found = await read(side)
            if Task.isCancelled { return }
            var gone = false
            switch found {
            case .coming: break
            case .gone: gone = true
            case .here(let new, let largest):
                // Smaller places go on with the smaller ones.
                sizes = (sizes.filter { old in !new.contains { $0.longest == old.longest } } + new).sorted { $0.longest < $1.longest }
                self.largest = largest
            }
            if gone != self.gone { self.gone = gone }
            onRead()
        }
    }

    /// For a place of so many pixels. One that has to be stretched is blurred, and with one that's much too large edges look
    /// ragged.
    func size(for pixels: CGFloat) -> Size? { sizes.first { CGFloat($0.longest) >= pixels - 1 } ?? sizes.last }

    /// As a picture that stands still, for a menu.
    func still(_ side: CGFloat) -> UIImage? {
        let scale = UITraitCollection.current.displayScale
        guard let size = size(for: side * scale), let one = size.image.cropping(to: CGRect(x: 0, y: 0, width: size.wide, height: size.high))
        else { return nil }
        let room = CGRect(x: 0, y: 0, width: side, height: side)
        return UIGraphicsImageRenderer(size: room.size).image { _ in UIImage(cgImage: one).draw(in: size.fitted(room)) }
            .withRenderingMode(.alwaysOriginal)
    }

    /// Not on the main thread.
    nonisolated static func read(_ picture: Data, side: Int) -> Found {
        if let sheet = emojiSheet(file: picture, side: UInt32(side)) {
            guard let large = Size(sheet) else { return .gone }
            // A smaller one as well, for smaller places.
            let half = large.longest / 2
            let small = half < sides[0] ? nil : emojiSheet(file: picture, side: UInt32(half)).flatMap(Size.init)
            return .here([small, large].compactMap { $0 }, largest: large.longest < side)
        }
        // Every size there'll ever be, each half as large as the one before.
        guard var one = upright(picture, longest: sides[sides.count - 1]) else { return .gone }
        var all = [one]
        while max(one.width, one.height) >= smallest * 2 {
            let (wide, high) = (max(one.width / 2, 1), max(one.height / 2, 1))
            let larger = one
            guard let half = drawn(wide, high, { $0.draw(larger, in: CGRect(x: 0, y: 0, width: wide, height: high)) }) else { break }
            all.append(half)
            one = half
        }
        return .here(all.reversed().map { Size(image: $0, wide: $0.width, high: $0.height) }, largest: true)
    }

}

extension EmojiLook.Size {
    fileprivate init?(_ sheet: EmojiSheet) {
        let wide = Int(sheet.across) * (Int(sheet.width) + 1)
        let high = sheet.pixels.count / 4 / max(wide, 1)
        guard high > 0, let pixels = CGDataProvider(data: sheet.pixels as CFData), let space = CGColorSpace(name: CGColorSpace.sRGB),
              let image = CGImage(
                  width: wide, height: high, bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: wide * 4, space: space,
                  bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.premultipliedLast.rawValue), provider: pixels, decode: nil,
                  shouldInterpolate: false, intent: .defaultIntent
              ),
              let all = drawn(wide, high, { $0.draw(image, in: CGRect(x: 0, y: 0, width: wide, height: high)) })
        else { return nil }
        let stays = sheet.stays.map { Double($0) / 1000 }
        self.init(image: all, wide: Int(sheet.width), high: Int(sheet.height), across: Int(sheet.across), stays: stays)
    }

    /// All of it, in the middle.
    fileprivate func fitted(_ room: CGRect) -> CGRect {
        let by = min(room.width / CGFloat(wide), room.height / CGFloat(high))
        let (wide, high) = (CGFloat(wide) * by, CGFloat(high) * by)
        return CGRect(x: room.midX - wide / 2, y: room.midY - high / 2, width: wide, height: high)
    }

    /// Shows one after another, over and over, in step with everything else that shows this one.
    fileprivate var movement: CAKeyframeAnimation {
        let all = stays.reduce(0, +)
        let moves = CAKeyframeAnimation(keyPath: "contentsRect")
        moves.values = stays.indices.map(part)
        var until = 0.0
        moves.keyTimes = [0] + stays.map { stay in
            until += stay
            return NSNumber(value: min(until / all, 1))
        }
        moves.calculationMode = .discrete
        moves.duration = all
        moves.repeatCount = .infinity
        moves.isRemovedOnCompletion = false
        moves.timeOffset = CACurrentMediaTime().truncatingRemainder(dividingBy: all)
        // The display needn't hurry for it.
        moves.preferredFrameRateRange = CAFrameRateRange(minimum: 10, maximum: 60, preferred: 30)
        return moves
    }
}

/// The way a display takes it: any other would be converted on the main thread, and hold up everything that moves.
private func drawn(_ wide: Int, _ high: Int, _ draw: (CGContext) -> Void) -> CGImage? {
    guard let space = CGColorSpace(name: CGColorSpace.sRGB), let context = CGContext(
        data: nil, width: wide, height: high, bitsPerComponent: 8, bytesPerRow: 0, space: space,
        bitmapInfo: CGImageAlphaInfo.premultipliedFirst.rawValue | CGBitmapInfo.byteOrder32Little.rawValue
    ) else { return nil }
    context.interpolationQuality = .high
    draw(context)
    return context.makeImage()
}

/// A picture the way it's meant to be seen, neither side longer than that.
func upright(_ picture: Data, longest: Int) -> CGImage? {
    guard let source = CGImageSourceCreateWithData(picture as CFData, nil) else { return nil }
    let how = [
        kCGImageSourceCreateThumbnailFromImageAlways: true, kCGImageSourceCreateThumbnailWithTransform: true,
        kCGImageSourceThumbnailMaxPixelSize: longest,
    ] as CFDictionary
    guard let image = CGImageSourceCreateThumbnailAtIndex(source, 0, how) else { return nil }
    return drawn(image.width, image.height) { $0.draw(image, in: CGRect(x: 0, y: 0, width: image.width, height: image.height)) }
}

// MARK: - Showing them

/// Where one goes.
struct EmojiPlace: Equatable {
    let look: EmojiLook
    let room: CGRect

    static func == (one: EmojiPlace, other: EmojiPlace) -> Bool { one.look === other.look && one.room == other.room }
}

/// One of them, all of it, in a square place.
struct Emoji: View {
    let look: EmojiLook
    let side: CGFloat

    init(_ look: EmojiLook, _ side: CGFloat) { (self.look, self.side) = (look, side) }

    var body: some View {
        EmojisInPlace(places: [EmojiPlace(look: look, room: CGRect(x: 0, y: 0, width: side, height: side))])
            .frame(width: side, height: side)
            .accessibilityHidden(true)
    }
}

private struct EmojisInPlace: View {
    let places: [EmojiPlace]

    // Whatever changes what there is of one is read here.
    var body: some View { EmojiLayers(places: places, sizes: places.map(\.look.sizes.count)).allowsHitTesting(false) }
}

private struct EmojiLayers: UIViewRepresentable {
    let places: [EmojiPlace]
    let sizes: [Int]

    func makeUIView(context: Context) -> EmojisView { EmojisView() }
    func updateUIView(_ view: EmojisView, context: Context) { view.places = places }
}

/// What moves is moved by the system, outside of Tether: that goes on whatever else there is to do, and costs next to nothing.
private final class EmojisView: UIView {
    var places: [EmojiPlace] = [] { didSet { show() } }
    private var pieces: [Piece] = []

    override init(frame: CGRect) {
        super.init(frame: frame)
        isUserInteractionEnabled = false
        for name in picturesMayMoveChanges { NotificationCenter.default.addObserver(self, selector: #selector(show), name: name, object: nil) }
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    override func didMoveToWindow() {
        super.didMoveToWindow()
        // What isn't in a window doesn't move, and may have lost what makes it.
        pieces.forEach { $0.rest() }
        show()
    }

    @objc private func show() {
        let scale = max(traitCollection.displayScale, 1)
        let moves = window != nil && picturesMayMove
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        while pieces.count > places.count { pieces.removeLast().layer.removeFromSuperlayer() }
        while pieces.count < places.count {
            pieces.append(Piece())
            layer.addSublayer(pieces[pieces.count - 1].layer)
        }
        for (place, piece) in zip(places, pieces) {
            let pixels = max(place.room.width, place.room.height) * scale
            place.look.needs(pixels)
            piece.show(place.look.size(for: pixels), in: place.room, seen: window != nil, moves: moves)
        }
        CATransaction.commit()
    }

    private final class Piece {
        let layer = CALayer()
        private var shown: CGImage?
        /// Somebody has seen that there was nothing.
        private var empty = false

        func rest() { layer.removeAnimation(forKey: "moves") }

        func show(_ size: EmojiLook.Size?, in room: CGRect, seen: Bool, moves: Bool) {
            guard let size else {
                rest()
                (layer.contents, shown, empty) = (nil, nil, seen)
                return
            }
            layer.frame = size.fitted(room)
            if shown !== size.image {
                rest()
                (layer.contents, layer.contentsRect, shown) = (size.image, size.part(0), size.image)
                if empty {
                    let fade = CABasicAnimation(keyPath: "opacity")
                    (fade.fromValue, fade.toValue, fade.duration) = (0, 1, 0.2)
                    layer.add(fade, forKey: "comes")
                }
            }
            empty = false
            if !moves || size.stays.count < 2 { rest() } else if layer.animation(forKey: "moves") == nil {
                layer.add(size.movement, forKey: "moves")
            }
        }
    }
}

// MARK: - In reactions

extension Reaction {
    /// What one reacts with: the emoji, or which one it is of those that somebody made.
    var sent: String { custom?.id ?? emoji }
    var spoken: String { custom?.spoken ?? emoji }
}

extension String {
    /// Some emoji are written with a mark that asks for the picture, and mean the same without it.
    func isSame(emoji other: String?) -> Bool {
        func plain(_ text: String) -> [Unicode.Scalar] { text.unicodeScalars.filter { $0 != "\u{FE0F}" } }
        return other.map { plain($0) == plain(self) } ?? false
    }
}

/// What people have reacted with.
struct ReactedWith: View {
    let reaction: Reaction
    @Environment(AppModel.self) private var model
    @ScaledMetric(relativeTo: .subheadline) private var side = 19.0

    var body: some View {
        if let look = reaction.custom.map({ model.emojis.look($0.id) }), !look.gone { Emoji(look, side) } else {
            Text(reaction.emoji.count > 22 ? reaction.emoji.prefix(20) + "…:" : reaction.emoji[...]).font(.look(14, like: .subheadline))
        }
    }
}

// MARK: - Among words

/// Says which one a text keeps room for there.
private struct Stands: TextAttribute { let id: String }

extension EmojiLook {
    /// So much larger than the letters around them are they,
    nonisolated static let large: CGFloat = 1.45
    /// and so far over the line on which letters stand is their middle, as with those of the keyboard.
    fileprivate static let middle: CGFloat = 0.35
}

extension CustomEmoji: Identifiable {
    /// As a screen reader says it.
    var spoken: String { name.replacing("_", with: " ") }
}

extension Emojis {
    /// The one that's there instead of a name. If it can't be had any more, that has to do.
    fileprivate func shown(_ span: TextSpan) -> String? { span.emoji.flatMap { look($0).gone ? nil : $0 } }

    /// Whether any of it isn't just words.
    func any(of spans: [TextSpan]) -> Bool { spans.contains { shown($0) != nil } }

    /// With their names in place of them, apart from what's beside them, or they'd be read as one word with that.
    func spoken(_ spans: [TextSpan]) -> [TextSpan] {
        spans.map { span in
            guard let id = shown(span) else { return span }
            var name = span
            (name.text, name.emoji) = (" \(CustomEmoji(id: id, name: span.name).spoken) ", nil)
            return name
        }
    }
}

extension TextSpan {
    /// What the emoji there is called.
    fileprivate var name: String { text.trimmingCharacters(in: [":"]) }
}

/// Words, `styled`, among which there are emojis that somebody made. The letters are that large.
struct WordsWithEmojis: View {
    let spans: [TextSpan]
    let letters: CGFloat
    let emojis: Emojis
    let styled: ([TextSpan]) -> AttributedString

    var body: some View {
        Text(spans, among: letters, emojis, styled)
            .emojis(among: letters, emojis.look)
            // Of a text with pictures in it a screen reader is told neither what they are nor what its links say.
            .accessibilityRepresentation { Text(styled(emojis.spoken(spans))) }
    }
}

extension Text {
    /// With room among the words for the emojis. `emojis` puts them there.
    @MainActor
    fileprivate init(_ spans: [TextSpan], among letters: CGFloat, _ emojis: Emojis, _ styled: ([TextSpan]) -> AttributedString) {
        var (pieces, words) = ([Text](), [TextSpan]())
        for span in spans {
            guard let id = emojis.shown(span) else {
                words.append(span)
                continue
            }
            if !words.isEmpty { pieces.append(Text(styled(words))) }
            words = []
            pieces.append(.room(for: id, among: letters))
        }
        if !words.isEmpty { pieces.append(Text(styled(words))) }
        self = .joined(pieces[...])
    }

    /// One after another. Put together one by one, a text would be as deep as it has pieces.
    private static func joined(_ pieces: ArraySlice<Text>) -> Text {
        guard pieces.count > 1 else { return pieces.first ?? Text(verbatim: "") }
        let half = pieces.startIndex + pieces.count / 2
        return joined(pieces[..<half]) + joined(pieces[half...])
    }

    @MainActor
    private static func room(for emoji: String, among letters: CGFloat) -> Text {
        // It's lower than what's drawn there: a line that has one gets only a little higher.
        let room = CGSize(width: (letters * (EmojiLook.large + 0.12)).rounded(), height: letters * 1.05)
        return Text(Image(uiImage: .clear(room))).customAttribute(Stands(id: emoji))
    }

    /// With the emojis that it keeps room for, among letters of that size.
    @MainActor
    fileprivate func emojis(among letters: CGFloat, _ look: @escaping (String) -> EmojiLook) -> some View {
        overlayPreferenceValue(LayoutKey.self) { texts in
            GeometryReader { place in
                EmojisInPlace(places: texts.flatMap { text in
                    let from = place[text.origin]
                    return text.layout.flatMap { line in
                        line.compactMap { run -> EmojiPlace? in
                            guard let id = run[Stands.self]?.id else { return nil }
                            let (bounds, side) = (run.typographicBounds, letters * EmojiLook.large)
                            let middle = CGPoint(x: from.x + bounds.rect.midX, y: from.y + bounds.origin.y - letters * EmojiLook.middle)
                            return EmojiPlace(
                                look: look(id), room: CGRect(x: middle.x - side / 2, y: middle.y - side / 2, width: side, height: side)
                            )
                        }
                    }
                })
            }
            .allowsHitTesting(false)
        }
    }
}

extension UIImage {
    @MainActor private static var clears: [String: UIImage] = [:]

    /// Nothing, of that size.
    @MainActor
    fileprivate static func clear(_ size: CGSize) -> UIImage {
        let name = "\(size)"
        if let known = clears[name] { return known }
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        let new = UIGraphicsImageRenderer(size: size, format: format).image { _ in }
        clears[name] = new
        return new
    }
}
