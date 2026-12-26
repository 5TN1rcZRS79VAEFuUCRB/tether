import SwiftUI

// Pages have heads of their own in place of the system's bars, which are glass on newer phones and look like that
// everywhere.

extension View {
    /// A page with a head of its own, on a stack of them: a swipe from the edge still goes back.
    func ownHead() -> some View {
        toolbar(.hidden, for: .navigationBar).background(SwipeBack().accessibilityHidden(true))
    }

    /// In a list, with nothing of the system's around it.
    func plainRow(_ insets: EdgeInsets = .init(top: 0, leading: 8, bottom: 0, trailing: 8)) -> some View {
        listRowInsets(insets).listRowSeparator(.hidden).listRowBackground(Color.clear)
    }
}

/// Without the system's bar iOS leaves out the swipe back. This asks for it again.
private struct SwipeBack: UIViewControllerRepresentable {
    func makeUIViewController(context: Context) -> Asker { Asker() }
    func updateUIViewController(_ asker: Asker, context: Context) {}

    final class Asker: UIViewController {
        override func viewWillAppear(_ animated: Bool) {
            super.viewWillAppear(animated)
            guard let swipe = navigationController?.interactivePopGestureRecognizer else { return }
            swipe.delegate = Gate.shared
            swipe.isEnabled = true
        }
    }

    final class Gate: NSObject, UIGestureRecognizerDelegate {
        static let shared = Gate()

        /// Not on the first page, and not while a page is still on its way: the app would freeze.
        func gestureRecognizerShouldBegin(_ swipe: UIGestureRecognizer) -> Bool {
            guard let stack = swipe.view?.next as? UINavigationController else { return false }
            return stack.viewControllers.count > 1 && stack.transitionCoordinator == nil
        }
    }
}
