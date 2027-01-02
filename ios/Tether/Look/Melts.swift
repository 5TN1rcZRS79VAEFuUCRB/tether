import SwiftUI

extension Animation {
    /// One thing takes another one's place.
    static let turns = Animation.easeOut(duration: 0.2)
}

extension View {
    /// When that changes, what there is to see here turns into what it's like from then on. It does so as a whole: nothing
    /// in it moves, and what's the same before and after stays as it is all the time. Not for a `Group`: that hands it on to
    /// what's in there, and something else from then on would have one of its own.
    /// What's scrolled under a bar or the keyboard at the bottom belongs to it, too.
    func melts(with value: some Equatable, beyond edges: SwiftUI.Edge.Set = [.bottom, .horizontal]) -> some View {
        overlay { Melting(value: value).ignoresSafeArea(edges: edges).allowsHitTesting(false).accessibilityHidden(true) }
    }

    /// Whatever changes in here without saying how does so gently: what comes or goes fades, and the rest makes room for it.
    func eases() -> some View { modifier(Easing()) }
}

private struct Easing: ViewModifier {
    @State private var width = 0.0
    /// A window that's only just coming can be laid out for no width at all first. It isn't to be seen growing from there.
    @State private var settled = false

    func body(content: Content) -> some View {
        // Read only in there, it would still be the old one at the first change.
        let gently = settled
        content
            .transaction { if gently, $0.animation == nil, !$0.disablesAnimations { $0.animation = .turns } }
            // Where all of it lies is up to what's around it: a page gets its place in a second step.
            .geometryGroup()
            .onGeometryChange(for: Double.self) { $0.size.width } action: { width = $0 }
            .task(id: width) {
                settled = false
                try? await Task.sleep(for: .milliseconds(300))
                if !Task.isCancelled { settled = true }
            }
    }
}

private struct Melting<Value: Equatable>: UIViewRepresentable {
    let value: Value

    @MainActor
    final class Last {
        let melt = Melt()
        var value: Value

        init(_ value: Value) { self.value = value }
    }

    func makeCoordinator() -> Last { Last(value) }

    func makeUIView(context: Context) -> UIView {
        let over = UIView()
        over.isUserInteractionEnabled = false
        return over
    }

    func updateUIView(_ over: UIView, context: Context) {
        let last = context.coordinator
        guard last.value != value else { return }
        last.value = value
        last.melt.turn(over)
    }
}

/// Keeps what there was to see over what's there now, until that has faded.
@MainActor
final class Melt {
    private weak var before: UIView?

    /// What's in this view changes, or what's under it if nothing is.
    func turn(_ view: UIView) {
        // As it's on the screen at this moment: what has changed isn't drawn yet. If it's still turning into something
        // else, that's in the picture, too.
        guard let window = view.window, view.bounds.width > 0, view.bounds.height > 0, !covered(view), let picture = window.resizableSnapshotView(
            from: view.convert(view.bounds, to: nil), afterScreenUpdates: false, withCapInsets: .zero
        ) else { return }
        before?.removeFromSuperview()
        before = picture
        picture.isUserInteractionEnabled = false
        UIView.performWithoutAnimation {
            picture.frame = CGRect(origin: .zero, size: view.bounds.size)
            view.addSubview(picture)
        }
        UIView.animate(withDuration: 0.2, delay: 0, options: .curveEaseOut) { picture.alpha = 0 } completion: { _ in
            picture.removeFromSuperview()
        }
    }

    /// There's a window over it: that would be in the picture, and go on showing where it was while it slides away.
    private func covered(_ view: UIView) -> Bool {
        guard let open = view.window?.rootViewController?.presentedViewController else { return false }
        return open.presentationController is UISheetPresentationController && !view.isDescendant(of: open.view)
    }
}
