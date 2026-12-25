import SwiftUI

/// A button that's only an icon, which a finger can also land beside. On its
/// own just what's drawn reacts: between the lines of a ⌄ a tap goes through
/// to whatever is under the button.
struct RoomyIcon: LabelStyle {
    /// How far beside the icon still counts.
    let room: CGFloat

    func makeBody(configuration: Configuration) -> some View {
        Label(configuration)
            .labelStyle(.iconOnly)
            .contentShape(Rectangle().inset(by: -room))
    }
}

extension LabelStyle where Self == RoomyIcon {
    static func roomyIcon(_ room: CGFloat) -> RoomyIcon { RoomyIcon(room: room) }
}
