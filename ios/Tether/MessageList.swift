import SwiftUI
import UIKit

/// A chat's messages, one under the other, the newest at the end.
///
/// It isn't SwiftUI's own lazy list. That one works out where its rows are again and again while it scrolls to one, and
/// now and then it never got done with that: the app stood still for good. Here everything about where rows are is
/// decided in one place, once for each picture (`Scrolling` knows how, `RowsView` does it), and what's in a row is up to
/// SwiftUI as anywhere else.
struct MessageList<Input: Equatable, Row: View>: UIViewRepresentable {
    let place: ListPlace
    /// The rows, the oldest first.
    let ids: [String]
    /// Where it opens.
    let opensAt: Scrolling.Spot
    /// The newest one is your own: when it comes, it's shown wherever you are.
    let mine: Bool
    /// One that's kept in view: it's being changed.
    let kept: String?
    /// There are more before the first one, and this loads them.
    let older: (() -> Void)?
    /// What the line is like so far under the upper edge of a row, which is so high. None where it's still the one's before.
    var line: (_ row: Int, _ y: CGFloat, _ high: CGFloat) -> LineAt? = { _, _, _ in nil }
    /// What there is to see in a part of it. A part is only drawn anew when that's something else.
    let input: (ListPart) -> Input
    /// It doesn't get more or less of anything, but says something else: that fades over into it.
    var turns: (_ was: Input, _ now: Input) -> Bool = { _, _ in false }
    /// Nothing from around the list gets into its rows by itself, so whatever they need has to be given to them here.
    @ViewBuilder let row: (Input) -> Row

    func makeUIView(context: Context) -> RowsView { RowsView() }

    func updateUIView(_ list: RowsView, context: Context) {
        let (input, turns, row, change) = (input, turns, row, context.transaction)
        place.list = list
        list.place = place
        list.make = { Host(input($0), row) }
        list.renew = { ($0 as? Host<Input, Row>)?.take(input($1), $2, turns) ?? false }
        list.line = line
        list.take(RowsView.News(
            ids: ids, opensAt: opensAt, mine: mine, kept: kept, older: older,
            eased: change.animation != nil && !change.disablesAnimations
        ))
    }

    func sizeThatFits(_ proposal: ProposedViewSize, uiView: RowsView, context: Context) -> CGSize? {
        proposal.replacingUnspecifiedDimensions()
    }

    static func dismantleUIView(_ list: RowsView, coordinator: ()) { list.stop() }
}

enum ListPart {
    /// Over the first row, and under the last one.
    case top, end
    case row(Int)
}

/// Where a chat's list is, and the way to move it.
@MainActor @Observable
final class ListPlace {
    /// Well up from its end.
    fileprivate(set) var away = false
    /// Its end shows, or will in a moment.
    fileprivate(set) var atEnd = true
    @ObservationIgnored fileprivate weak var list: RowsView?
    /// Where it's wanted, until it's on its way there.
    @ObservationIgnored fileprivate var wish: Scrolling.Spot?
    /// The words of your own messages that are on their way there from where they've been written.
    @ObservationIgnored let hops = Hops()
    /// It goes on from the one that's through the list.
    @ObservationIgnored fileprivate weak var line: StrandEndView?

    func take(_ line: StrandEndView) {
        guard line !== self.line else { return }
        self.line = line
        list?.setNeedsLayout()
    }

    func goToEnd() { go(to: .end) }

    /// One that isn't there yet is gone to when it comes.
    func show(_ row: String) { go(to: .middle(row)) }

    /// Your own message is on its way to its end.
    func expect() { list?.expect() }

    /// It's at its very end, or on its way there and all but there.
    var ends: Bool { list?.ends ?? false }

    /// How high the list will be once nothing around it moves any more.
    func willBe(_ high: CGFloat) { list?.soon = high }

    fileprivate func go(to spot: Scrolling.Spot) {
        wish = spot
        list?.setNeedsLayout()
    }
}

/// How something goes over into what it's to be: where rows are, and what's in them.
enum Pace {
    /// A small change, wherever that is.
    case short
    /// With the chat, while that goes to its end.
    case along

    private var long: Double { self == .along ? Hops.long : 0.25 }
    private var bounce: Double { self == .along ? 0 : 0.15 }

    /// These two are the same: SwiftUI's own, and UIKit's.
    var animation: Animation { .spring(duration: long, bounce: bounce) }

    @MainActor
    func animate(_ changes: @escaping () -> Void) {
        UIView.animate(springDuration: long, bounce: bounce, options: .allowUserInteraction, animations: changes)
    }
}

/// The list itself. Whatever happens, it only asks for a layout, and that puts everything where it belongs.
final class RowsView: UIScrollView {
    struct News {
        let ids: [String]
        let opensAt: Scrolling.Spot
        let mine: Bool
        let kept: String?
        let older: (() -> Void)?
        var eased: Bool
    }

    fileprivate var place: ListPlace?
    fileprivate var make: (ListPart) -> RowHost = { _ in RowHost(UIView()) }
    fileprivate var renew: (RowHost, ListPart, Pace?) -> Bool = { _, _, _ in false }
    fileprivate var line: (Int, CGFloat, CGFloat) -> LineAt? = { _, _, _ in nil }
    private var scrolling = Scrolling()
    private var ids: [String] = []
    private var older: (() -> Void)?
    /// The rows that are made, and what's over and under all of them.
    private var hosts: [String: RowHost] = [:]
    private var over: RowHost?
    private var under: RowHost?
    /// Holds all of these.
    private let content = AllRows()
    /// For this width they're as high as they are.
    private var wide: CGFloat = 0
    /// From the first of them to the last.
    private var around = CGRect.zero

    /// What has come since the last layout.
    private var news: News?
    private var changed = false
    private var easesChange = false
    private var passed: CFTimeInterval = 0
    fileprivate var soon: CGFloat = 0
    /// How often your own message was waited for, and whether that has been long enough.
    private var waits = 0
    private var waited = false

    private var link: CADisplayLink?
    private var ticked: CFTimeInterval?
    private let touches = Touches()
    /// From when a finger begins to scroll until nothing runs on any more.
    private var grabbed = false
    /// Until then the display takes it to where it's going, by itself.
    private var glides: CFTimeInterval = 0
    /// And until then something comes or goes over what's being written.
    fileprivate var rises: CFTimeInterval = 0
    /// When it last moved, and whether it's going to look again soon if it still does.
    private var movedAt: CFTimeInterval = 0
    private var looksAgain = false
    /// Older ones were asked for when this one was the first.
    private var askedAt: String?
    private var busy = false
    private var again = false
    private var layouts = 0
    private var layoutsSince: CFTimeInterval = 0
    /// From when on spare rows are made for this picture, and whether one of them is.
    private var spareSince: CFTimeInterval = 0
    private var spared = false

    init() {
        super.init(frame: .zero)
        contentInsetAdjustmentBehavior = .never
        alwaysBounceVertical = true
        keyboardDismissMode = .interactive
        delegate = touches
        addSubview(content)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not from a file") }

    fileprivate func take(_ news: News) {
        var news = news
        // Two at once: what came without easing in isn't to drop and spring back.
        if let before = self.news { news.eased = news.eased && before.eased }
        self.news = news
        setNeedsLayout()
    }

    /// A row has become higher or lower by itself.
    fileprivate func rowChanged(eased: Bool) {
        easesChange = changed ? easesChange && eased : eased
        changed = true
        setNeedsLayout()
    }

    fileprivate var ends: Bool { scrolling.ends }

    /// Your own message is on its way.
    fileprivate func expect() {
        scrolling.expect()
        waits += 1
        let this = waits
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.7) { [weak self] in
            guard let self, waits == this else { return }
            waited = true
            setNeedsLayout()
        }
    }

    // MARK: Moving

    /// A finger begins to scroll.
    fileprivate func grab() {
        place?.wish = nil
        place?.hops.drop(into: content)
        grabbed = true
        scrolling.grabbed()
        run()
    }

    /// At every picture, as long as something moves.
    private func run() {
        if link == nil {
            let link = CADisplayLink(target: Ticks(self), selector: #selector(Ticks.tick))
            // As many pictures as the display has: what a finger moves shows every one that's missing.
            link.preferredFrameRateRange = CAFrameRateRange(minimum: 80, maximum: 120, preferred: 120)
            link.add(to: .main, forMode: .common)
            self.link = link
        }
        if link?.isPaused == true { ticked = nil }
        link?.isPaused = false
    }

    fileprivate func tick(_ link: CADisplayLink) {
        passed += ticked.map { link.timestamp - $0 } ?? link.duration
        ticked = link.timestamp
        if grabbed, !isTracking, !isDragging, !isDecelerating {
            grabbed = false
            movedAt = link.timestamp
            scrolling.rested()
        }
        setNeedsLayout()
    }

    fileprivate func stop() {
        link?.invalidate()
        link = nil
    }

    override func didMoveToWindow() {
        super.didMoveToWindow()
        if window == nil { stop() } else { setNeedsLayout() }
    }

    // MARK: Layout

    /// The keyboard comes or goes, and this gets lower or higher along with it. What's in it goes the same way at the same
    /// time only if it's told so here, inside of that animation: by the next layout that's over, and it would just be there.
    override var frame: CGRect {
        didSet {
            guard frame.height != oldValue.height, frame.width == wide, UIView.inheritedAnimationDuration > 0, !busy else { return }
            // The row that's to be changed goes along with it, too.
            if let row = news?.kept { UIView.performWithoutAnimation { scrolling.keep(row) { [unowned self] in high(of: $0) } } }
            scrolling.window(top: contentOffset.y, high: bounds.height, held: isDragging, coasting: isDecelerating)
            scrolling.hurry()
            movedAt = CACurrentMediaTime()
            UIView.performWithoutAnimation { limit() }
            move()
            place?.hops.follow()
        }
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        guard !busy, bounds.width > 0, bounds.height > 0 else { return }
        // However wrong something may go, the app never stands still for it: there's one more go at it after everything
        // else has had its turn.
        let now = CACurrentMediaTime()
        if now - layoutsSince > 0.016 { (layouts, layoutsSince) = (0, now) }
        layouts += 1
        guard layouts <= 30 else { return later() }
        busy = true
        arrange(now)
        busy = false
    }

    private func later() {
        guard !again else { return }
        again = true
        DispatchQueue.main.async { [weak self] in
            self?.again = false
            self?.setNeedsLayout()
        }
    }

    private func arrange(_ now: CFTimeInterval) {
        let high: Scrolling.Measure = { [unowned self] in self.high(of: $0) }
        let news = news
        self.news = nil
        let quiet = news == nil && !changed && place?.wish == nil
        let was = scrolling.top
        var eased = news?.eased ?? true

        // The window, as it is by now.
        scrolling.soon = soon
        scrolling.rises = now < rises
        if bounds.width == wide {
            scrolling.window(top: contentOffset.y, high: bounds.height, held: isDragging, coasting: isDecelerating)
        } else {
            wide = bounds.width
            scrolling.turn(high: bounds.height, head: over?.high(wide) ?? 0, foot: under?.high(wide) ?? 0, high)
            eased = false
        }
        let before = scrolling.top

        // The rows, and what's in them.
        if let news {
            let opens = scrolling.rows.made.isEmpty
            // What makes room for a new one at the end goes as that does.
            let comes = news.ids.last.map { scrolling.rows.number(of: $0) == nil } ?? false
            let along = scrolling.going == .end || comes && (news.mine || scrolling.following)
            let pace: Pace? = eased ? along ? .along : .short : nil
            ids = news.ids
            older = news.older
            let numbers = Dictionary(ids.enumerated().map { ($1, $0) }) { $1 }
            for (id, host) in hosts { if let number = numbers[id] { host.stale = renew(host, .row(number), pace) || host.stale } }
            if let over { over.stale = renew(over, .top, pace) || over.stale }
            if let under { under.stale = renew(under, .end, pace) || under.stale }
            if opens {
                makeRoom()
                var spot = news.opensAt
                if let wish = place?.wish, wish.row.map({ numbers[$0] != nil }) ?? !ids.isEmpty {
                    // Nothing shows yet that would have to be left first.
                    spot = wish
                    place?.wish = nil
                }
                scrolling.take(ids, opensAt: spot, high)
                scrolling.straighten()
            } else {
                scrolling.take(ids, mine: news.mine, high)
                makeRoom()
            }
            scrolling.keep(news.kept, high)
        } else if changed {
            scrolling.settle(high)
            makeRoom()
        }
        if changed { eased = eased && easesChange }
        changed = false
        if let wish = place?.wish, scrolling.go(to: wish, high) { place?.wish = nil }
        if waited { scrolling.expectNoMore(high) }
        waited = false

        // On its way, if it is. It doesn't run on from a finger then.
        if scrolling.going != nil, isDecelerating { setContentOffset(contentOffset, animated: false) }
        if passed > 0, !isTracking, now >= glides { scrolling.step(after: passed) }
        let shifted = scrolling.top != before
        passed = 0
        let full = scrolling.fill(spare: spare(now), high)
        if !quiet || scrolling.top != was { movedAt = now }
        let moves = scrolling.going != nil || grabbed || isTracking
        if quiet, !moves, now - movedAt > 0.5, isCrooked {
            scrolling.straighten()
            eased = false
        }

        show(eased: eased && !shifted && scrolling.leaving.isEmpty)
        glide(now)
        // What moves it at every picture is a finger, or this list. Otherwise it's just somewhere else now.
        place?.line?.goOn(from: lineAtEnd(), eased: now < glides || !moves)
        if moves || !full { run() } else { link?.isPaused = true }
        if !moves, isCrooked { lookAgain() }
        tell()
    }

    /// To its end, as something new is there. The display does that by itself, so that all of it shows however busy the app
    /// is just then. The words of your own message go along.
    private func glide(_ now: CFTimeInterval) {
        guard let hops = place?.hops else { return }
        hops.rows = content
        var setsOut = false
        for id in hops.waiting {
            guard let host = hosts[id] else { continue }
            UIView.performWithoutAnimation { host.layoutIfNeeded() }
            hops.ready(id)
            setsOut = true
        }
        guard scrolling.land() else {
            // The first ones in a chat are at their place at once. Their words still have their way before them.
            return setsOut ? Pace.along.animate { hops.follow() } : hops.follow()
        }
        glides = now + Hops.long
        movedAt = glides
        Pace.along.animate { [self] in
            move()
            hops.follow()
        }
        // There's room for all of it already. If there was more, that's only taken away now: UIKit doesn't let a list be beyond
        // its end, and it'd just be there.
        UIView.performWithoutAnimation { limit() }
    }

    /// What the line through the chat is like where the list ends, wherever in the chat that is.
    private func lineAtEnd() -> LineAt? {
        let (rows, end) = (scrolling.rows, scrolling.top + scrolling.high)
        guard let last = rows.made.lastIndex(where: { $0.top < end }) else { return nil }
        for number in (0...last).reversed() {
            let row = rows.made[number]
            if let line = line(rows.first + number, end - row.top, row.high) { return line }
        }
        return nil
    }

    /// It doesn't begin where counting does: some rows were higher or lower than it took them for. That's no harm, but
    /// UIKit doesn't scroll to anything that's before there, for VoiceOver for one.
    private var isCrooked: Bool { abs(scrolling.rows.limits(bounds.height).lowerBound) > 0.5 }

    /// Once nothing has moved for a while.
    private func lookAgain() {
        guard !looksAgain else { return }
        looksAgain = true
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.6) { [weak self] in
            self?.looksAgain = false
            self?.setNeedsLayout()
        }
    }

    /// Next to what shows, rows are made for a quarter of the time each picture has, so that a finger never waits for
    /// them. At least one, or it would never get done.
    private func spare(_ now: CFTimeInterval) -> () -> Bool {
        let each = min(max(link?.duration ?? 0, 1 / 120), 1 / 60)
        if now - spareSince > 0.7 * each { (spareSince, spared) = (now, false) }
        return { [unowned self] in
            defer { spared = true }
            return !spared || CACurrentMediaTime() < spareSince + each / 4
        }
    }

    /// How high a row is. It's made for that, if it isn't there.
    private func high(of number: Int) -> CGFloat {
        let id = ids[number]
        if let host = hosts[id] { return host.high(wide) }
        let host = add(.row(number))
        hosts[id] = host
        return host.high(wide)
    }

    private func add(_ part: ListPart) -> RowHost {
        let host = make(part)
        host.list = self
        UIView.performWithoutAnimation { content.addSubview(host) }
        return host
    }

    /// For what's over the first row, and under the last one.
    private func makeRoom() {
        let over = over ?? add(.top), under = under ?? add(.end)
        (self.over, self.under) = (over, under)
        scrolling.room(head: over.high(wide), foot: under.high(wide)) { [unowned self] in high(of: $0) }
    }

    /// Put everything where it is now.
    private func show(eased: Bool) {
        let rows = scrolling.leaving + scrolling.rows.made
        var gone = hosts
        var shown: [RowHost] = []
        var moves: [(RowHost, CGRect)] = []
        var all = CGRect.null
        func put(_ host: RowHost, _ top: CGFloat, _ high: CGFloat) {
            let frame = CGRect(x: 0, y: top, width: wide, height: high)
            if host.frame != frame { moves.append((host, frame)) }
            shown.append(host)
            all = all.union(frame)
        }
        // These two go with the first of all rows and the last one, also when that's sliding out.
        if let over {
            let first = rows.first { $0.id == ids.first }
            if let first { put(over, first.top - scrolling.rows.head, scrolling.rows.head) }
            over.isHidden = first == nil
        }
        for row in rows { if let host = gone.removeValue(forKey: row.id) { put(host, row.top, row.high) } }
        if let under {
            let last = rows.last { $0.id == ids.last }
            if let last { put(under, last.end, scrolling.rows.foot) }
            under.isHidden = last == nil
        }
        let around = all.isNull ? .zero : all
        for (id, host) in gone {
            if id == scrolling.kept, scrolling.rows.number(of: id) != nil {
                // Somebody's writing in it.
                put(host, scrolling.limits.lowerBound - 100_000, host.frame.height)
                continue
            }
            hosts[id] = nil
            host.leave(fading: eased && scrolling.rows.number(of: id) == nil && host.placed)
        }

        // Later ones lie over earlier ones, as the line does that goes from one to the next.
        var order = content.subviews
        for (number, host) in shown.enumerated() where order[number] !== host {
            content.insertSubview(host, at: number)
            order = content.subviews
        }

        var easing = eased ? moves.filter { host, frame in host.placed && (shows(host.frame) || shows(frame)) } : []
        var starts: [(RowHost, CGRect)] = []
        if eased, shown.contains(where: { !$0.placed }) {
            // What's new comes along with the row over it, and what's under the last row with that one.
            var behind: CGFloat = 0
            let there = Dictionary(moves.map { (ObjectIdentifier($0.0), $0.1) }) { $1 }
            for host in shown {
                let frame = there[ObjectIdentifier(host)] ?? host.frame
                if host.placed, host !== under {
                    behind = shows(host.frame) || shows(frame) ? host.frame.maxY - frame.maxY : 0
                } else {
                    easing.removeAll { $0.0 === host }
                    if abs(behind) > 0.1 { starts.append((host, frame.offsetBy(dx: 0, dy: behind))) }
                }
            }
            for (host, _) in starts { easing.append((host, there[ObjectIdentifier(host)] ?? host.frame)) }
        }
        UIView.performWithoutAnimation {
            if around != self.around {
                // As large as what's in it, and places in there count as in the list. What lies outside of the view that
                // holds it, UIKit takes for out of sight: VoiceOver wouldn't know of a single message.
                self.around = around
                content.bounds = around
                content.frame = around
            }
            let slow = Set(easing.map { ObjectIdentifier($0.0) })
            for (host, frame) in moves where !slow.contains(ObjectIdentifier(host)) { host.frame = frame }
            for (host, frame) in starts { host.frame = frame }
        }
        if !easing.isEmpty {
            // As what's in the rows does.
            let pace = scrolling.going == .end ? Pace.along : .short
            pace.animate { for (host, frame) in easing { host.frame = frame } }
        }
        for host in shown { host.placed = true }
        limit()
        move()
    }

    private func shows(_ frame: CGRect) -> Bool {
        frame.maxY > scrolling.top && frame.minY < scrolling.top + scrolling.high
    }

    /// How far it can go.
    private func limit() {
        let (rows, limits) = (scrolling.rows, scrolling.limits)
        let end = limits.upperBound + bounds.height
        // While it moves a guess isn't worth a change, unless there's little room left.
        let room = 3 * bounds.height
        let rests = scrolling.going == nil && !grabbed
        if rests || rows.topKnown || contentOffset.y + contentInset.top < room || contentInset.top < -limits.lowerBound - room {
            if abs(contentInset.top + limits.lowerBound) > 0.1 { contentInset.top = -limits.lowerBound }
        }
        if rests || rows.endKnown || contentSize.height + contentInset.bottom - contentOffset.y - bounds.height < room {
            // It can end over where its counting begins.
            if abs(contentInset.bottom - min(0, end)) > 0.1 { contentInset.bottom = min(0, end) }
            if abs(contentSize.height - max(0, end)) > 0.1 || contentSize.width != wide {
                contentSize = CGSize(width: wide, height: max(0, end))
            }
        }
    }

    /// Where it is.
    private func move() {
        let pixel = 1 / max(1, traitCollection.displayScale)
        if abs(contentOffset.y - scrolling.top) > 0.6 * pixel {
            contentOffset = CGPoint(x: 0, y: (scrolling.top / pixel).rounded() * pixel)
        }
    }

    /// Let those know who want to.
    private func tell() {
        let (away, atEnd) = (scrolling.away, scrolling.atEnd || scrolling.following)
        if let place, place.away != away || place.atEnd != atEnd {
            // Not while SwiftUI is still busy with what brought this about.
            DispatchQueue.main.async {
                if place.away != away { place.away = away }
                if place.atEnd != atEnd { place.atEnd = atEnd }
            }
        }
        if !scrolling.nearTop {
            askedAt = nil
        } else if let older, askedAt != ids.first {
            askedAt = ids.first
            DispatchQueue.main.async(execute: older)
        }
    }
}

/// Holds the rows. They lie where the list puts them, whatever covers that part of the screen: beside the clock, what's in
/// one that's less high than the clock's place would be pushed out of it.
private final class AllRows: UIView {
    override var safeAreaInsets: UIEdgeInsets { .zero }
}

/// What the list hears from its scrolling.
private final class Touches: NSObject, UIScrollViewDelegate {
    func scrollViewWillBeginDragging(_ scrollView: UIScrollView) { (scrollView as? RowsView)?.grab() }

    /// A tap on the clock. Going there is up to the list, which has yet to make the rows up there.
    func scrollViewShouldScrollToTop(_ scrollView: UIScrollView) -> Bool {
        (scrollView as? RowsView)?.place?.go(to: .top)
        return false
    }
}

/// So that the display doesn't hold on to a list that's gone.
@MainActor
private final class Ticks: NSObject {
    private weak var list: RowsView?

    init(_ list: RowsView) { self.list = list }

    @objc func tick(_ link: CADisplayLink) {
        if let list { list.tick(link) } else { link.invalidate() }
    }
}

/// One of the list's rows.
class RowHost: UIView {
    fileprivate weak var list: RowsView?
    /// It has a place, rather than having been made only just now.
    fileprivate var placed = false
    /// Something else is in it.
    fileprivate var stale = false
    private let inside: UIView
    private var known: (wide: CGFloat, high: CGFloat)?
    private let born = CACurrentMediaTime()
    private var changedAt: CFTimeInterval = 0
    /// When something else was put in it, and whether that eases in.
    fileprivate var filled: (at: CFTimeInterval, eased: Bool) = (0, false)

    fileprivate init(_ inside: UIView) {
        self.inside = inside
        super.init(frame: .zero)
        addSubview(inside)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not from a file") }

    override func layoutSubviews() {
        super.layoutSubviews()
        if inside.frame != bounds { inside.frame = bounds }
    }

    fileprivate func high(_ wide: CGFloat) -> CGFloat {
        if !stale, let known, known.wide == wide { return known.high }
        stale = false
        let high = whole(inside.systemLayoutSizeFitting(
            CGSize(width: wide, height: 0), withHorizontalFittingPriority: .required, verticalFittingPriority: .fittingSizeLevel
        ).height)
        known = (wide, high)
        return high
    }

    /// To whole pixels: letters between them are blurred.
    private func whole(_ high: CGFloat) -> CGFloat {
        guard high.isFinite else { return 0 }
        let scale = max(1, traitCollection.displayScale)
        return min(max(0, (high * scale - 0.01).rounded(.up) / scale), 100_000)
    }

    /// What's in it says how high that is now.
    fileprivate func told(_ size: CGSize) {
        guard let known, abs(known.wide - size.width) < 0.5, abs(known.high - whole(size.height)) > 0.1 else { return }
        self.known = (known.wide, whole(size.height))
        let now = CACurrentMediaTime()
        // The rows beside it move as what's in it does. One step of a movement of its own isn't eased again.
        list?.rowChanged(eased: now - filled.at < 0.1 ? filled.eased : now - born > 0.3 && now - changedAt > 0.1)
        changedAt = now
    }

    fileprivate func leave(fading: Bool) {
        guard fading else { return removeFromSuperview() }
        isUserInteractionEnabled = false
        UIView.animate(withDuration: 0.2) { self.alpha = 0 } completion: { _ in self.removeFromSuperview() }
    }
}

/// One with SwiftUI in it.
private final class Host<Input: Equatable, Row: View>: RowHost {
    private let held: Held<Input>
    private lazy var melt = Melt()

    init(_ input: Input, _ row: @escaping (Input) -> Row) {
        let held = Held(input)
        self.held = held
        let shell = UIHostingConfiguration { Shell(held: held, row: row) }.margins(.all, 0).minSize(width: 0, height: 0)
        super.init(shell.makeContentView())
        held.told = { [weak self] in self?.told($0) }
        held.inRow.host = self
    }

    /// Whether that's something else than before.
    func take(_ input: Input, _ pace: Pace?, _ turns: (Input, Input) -> Bool) -> Bool {
        guard input != held.input else { return false }
        if pace != nil, turns(held.input, input) { melt.turn(self) }
        filled = (CACurrentMediaTime(), pace != nil)
        withAnimation(pace?.animation) { held.input = input }
        return true
    }
}

/// What a row's content has to do with the list it's in.
@MainActor
final class InRow {
    fileprivate weak var host: RowHost?

    /// How high the part of the list is that shows.
    var window: CGFloat { host?.list?.bounds.height ?? .infinity }

    /// Something comes or goes now over what's being written in it, bit by bit. The rows beside it go along with every bit, so
    /// they don't ease as well.
    func rises() {
        host?.filled = (CACurrentMediaTime(), false)
        host?.list?.rises = CACurrentMediaTime() + 0.5
    }
}

extension EnvironmentValues {
    @Entry var inRow: InRow?
}

@MainActor @Observable
private final class Held<Input> {
    var input: Input
    @ObservationIgnored var told: (CGSize) -> Void = { _ in }
    @ObservationIgnored let inRow = InRow()

    init(_ input: Input) { self.input = input }
}

private struct Shell<Input, Row: View>: View {
    let held: Held<Input>
    let row: (Input) -> Row

    var body: some View {
        AtTheTop {
            row(held.input)
                .environment(\.inRow, held.inRow)
                .frame(maxWidth: .infinity, alignment: .topLeading)
                .onGeometryChange(for: CGSize.self) { $0.size } action: { held.told($0) }
        }
        // Without this, words that are all there is in a row count as large as all that's drawn in it: the line under the newest
        // message goes on far beyond the screen, and so would the place where assistants touch it.
        .accessibilityElement(children: .contain)
        // What's under the keyboard or the end of the screen isn't to move up for that.
        .ignoresSafeArea()
    }
}

/// Takes up all the room there is, with what's in it at the top of that and as high as it likes to be. Asked how much
/// room it needs, it says that.
private struct AtTheTop: Layout {
    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let size = subviews.first?.sizeThatFits(ProposedViewSize(width: proposal.width, height: nil)) ?? .zero
        guard let high = proposal.height, high > 0, high < 100_000 else { return size }
        return CGSize(width: size.width, height: high)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        subviews.first?.place(at: bounds.origin, proposal: ProposedViewSize(width: bounds.width, height: nil))
    }
}
