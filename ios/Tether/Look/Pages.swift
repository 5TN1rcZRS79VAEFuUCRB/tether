import SwiftUI

// Pages have heads of their own in place of the system's bars, which are glass on newer phones and look like that
// everywhere.

extension View {
    /// A page with a head of its own, on a stack of them: a swipe from the edge still goes back.
    func ownHead() -> some View {
        modifier(OwnHead())
    }

    /// In a list, with nothing of the system's around it.
    func plainRow(_ insets: EdgeInsets = .init(top: 0, leading: 8, bottom: 0, trailing: 8)) -> some View {
        listRowInsets(insets).listRowSeparator(.hidden).listRowBackground(Color.clear)
    }
}

private struct OwnHead: ViewModifier {
    /// How high what stands on the keyboard is kept while this page goes back.
    @State private var kept: CGFloat?

    func body(content: Content) -> some View {
        content
            .safeAreaPadding(.bottom, kept ?? 0)
            .ignoresSafeArea(.keyboard, edges: kept == nil ? [] : .bottom)
            .toolbar(.hidden, for: .navigationBar)
            .background(SwipeBack { kept = $0 }.accessibilityHidden(true))
    }
}

/// Without the system's bar iOS leaves out the swipe back. This asks for it again.
private struct SwipeBack: UIViewControllerRepresentable {
    /// The page goes back, and the keyboard is this high on it. Or it stays after all.
    let onKeep: (CGFloat?) -> Void

    func makeUIViewController(context: Context) -> Asker { Asker(onKeep) }
    func updateUIViewController(_ asker: Asker, context: Context) {}

    final class Asker: UIViewController {
        private let onKeep: (CGFloat?) -> Void
        private var keeps = false
        /// The page that a way back leads to.
        private weak var under: UIViewController?

        /// The page this is on.
        private var page: UIViewController? {
            sequence(first: self as UIViewController) { $0.parent }.first { $0.parent is UINavigationController }
        }

        init(_ onKeep: @escaping (CGFloat?) -> Void) {
            self.onKeep = onKeep
            super.init(nibName: nil, bundle: nil)
        }

        required init?(coder: NSCoder) { nil }

        override func viewWillAppear(_ animated: Bool) {
            super.viewWillAppear(animated)
            guard let stack = navigationController else { return }
            var swipes = [stack.interactivePopGestureRecognizer]
            // Newer ones also go back from anywhere on the page.
            if #available(iOS 26, *) { swipes.append(stack.interactiveContentPopGestureRecognizer) }
            for swipe in swipes {
                swipe?.delegate = Gate.shared
                swipe?.isEnabled = true
            }
        }

        override func viewDidAppear(_ animated: Bool) {
            super.viewDidAppear(animated)
            if let page, let pages = navigationController?.viewControllers, let here = pages.firstIndex(of: page), here > 0 {
                under = pages[here - 1]
            }
            // Asked for once, it keeps up with the keyboard.
            _ = page?.view.keyboardLayoutGuide
            if keeps {
                keeps = false
                onKeep(nil)
            }
        }

        /// The keyboard goes along with a page that goes back. SwiftUI counts it as gone at once, and what stands on it
        /// would sink behind it on the way.
        override func viewWillDisappear(_ animated: Bool) {
            super.viewWillDisappear(animated)
            // Not if it's only covered by a further page.
            guard let page, let under, page.transitionCoordinator?.viewController(forKey: .to) === under else { return }
            let high = page.view.bounds.maxY - page.view.keyboardLayoutGuide.layoutFrame.minY - page.view.safeAreaInsets.bottom
            guard high > 0 else { return }
            keeps = true
            onKeep(high)
        }
    }

    final class Gate: NSObject, UIGestureRecognizerDelegate {
        static let shared = Gate()

        /// Not on the first page, and not while a page is still on its way: the app would freeze.
        func gestureRecognizerShouldBegin(_ swipe: UIGestureRecognizer) -> Bool {
            guard let view = swipe.view, let stack = view.next as? UINavigationController else { return false }
            guard stack.viewControllers.count > 1, stack.transitionCoordinator == nil else { return false }
            if swipe is UIScreenEdgePanGestureRecognizer { return true }
            // Further in, what's there may go that way itself: photos sent together that are turned back like pages, or a
            // voice message's slider.
            var under = view.hitTest(swipe.location(in: view), with: nil)
            while let here = under, here !== view {
                if here is UISlider { return false }
                if let scroll = here as? UIScrollView, scroll.contentOffset.x + scroll.adjustedContentInset.left > 1 { return false }
                under = here.superview
            }
            return true
        }
    }
}
