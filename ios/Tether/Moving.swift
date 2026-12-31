import Accessibility
import ImageIO
import SwiftUI
import UniformTypeIdentifiers

/// Whether a picture moves: a GIF or WebP with more than one frame.
func moves(_ data: Data) -> Bool {
    guard let source = CGImageSourceCreateWithData(data as CFData, nil), let kind = CGImageSourceGetType(source) as String? else { return false }
    return [UTType.gif.identifier, UTType.webP.identifier].contains(kind) && CGImageSourceGetCount(source) > 1
}

/// Whether the person lets them,
var picturesMayMove: Bool {
    if #available(iOS 18, *) { AccessibilitySettings.animatedImagesEnabled } else { !UIAccessibility.isReduceMotionEnabled }
}

/// and what says that this has changed.
var picturesMayMoveChanges: [Notification.Name] {
    if #available(iOS 18, *) { [AccessibilitySettings.animatedImagesEnabledDidChangeNotification] } else { [UIAccessibility.reduceMotionStatusDidChangeNotification] }
}

extension Attachment {
    /// The file, if it's a picture that moves, and pictures may.
    func moving(_ client: TetherClient) async -> Data? {
        guard !made, ["image/gif", "image/webp"].contains(mime), size < inlineLimit, picturesMayMove,
              let data = try? await client.downloadAttachment(attachment: self),
              (try? await offMain { moves(data) }) == true
        else { return nil }
        return data
    }
}

/// A picture that moves, over its first frame.
struct MovingPicture: UIViewRepresentable {
    let data: Data

    func makeUIView(context: Context) -> MovingView { MovingView() }

    func updateUIView(_ view: MovingView, context: Context) {
        if view.data == nil { view.data = data }
    }
}

/// Plays a GIF over and over for as long as it's on the screen.
final class MovingView: UIImageView {
    var data: Data? {
        didSet {
            stop()
            play()
        }
    }

    /// Which time it's playing, so the ones before know they're over.
    private var turn = 0
    private var playing = false

    /// As big as it's told to be.
    override var intrinsicContentSize: CGSize { CGSize(width: UIView.noIntrinsicMetric, height: UIView.noIntrinsicMetric) }

    override func didMoveToWindow() {
        super.didMoveToWindow()
        if window == nil { stop() } else { play() }
    }

    private func stop() {
        turn += 1
        playing = false
    }

    private func play() {
        guard let data, window != nil, !playing else { return }
        playing = true
        let mine = turn
        let forever = [kCGImageAnimationLoopCount: kCFNumberPositiveInfinity as Any] as CFDictionary
        _ = CGAnimateImageDataWithBlock(data as CFData, forever) { [weak self] _, frame, over in
            MainActor.assumeIsolated {
                guard let self, self.turn == mine else {
                    over.pointee = true
                    return
                }
                self.image = UIImage(cgImage: frame)
            }
        }
    }
}
