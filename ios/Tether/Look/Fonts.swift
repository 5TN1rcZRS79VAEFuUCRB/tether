import SwiftUI

/// How heavy letters are. (design/fonts makes them.)
enum Heavy: String {
    case plain = "Regular", leaning = "Italic", medium = "Medium", semibold = "SemiBold"
    case bold = "Bold", boldLeaning = "BoldItalic"
    /// Drawn for large sizes.
    case title = "Title"

    fileprivate var face: String { "BricolageGrotesque-\(rawValue)" }
}

extension Font {
    /// Tether's letters. They grow with the phone's text size, as much as the system's in this style.
    static func look(_ size: CGFloat, _ heavy: Heavy = .plain, like style: TextStyle = .body) -> Font {
        .custom(heavy.face, size: size, relativeTo: style)
    }

    /// These don't grow: in something that's as large as it is.
    static func fixed(_ size: CGFloat, _ heavy: Heavy = .plain) -> Font { .custom(heavy.face, fixedSize: size) }
}

extension UIFont {
    static func look(_ size: CGFloat, _ heavy: Heavy = .plain, like style: TextStyle = .body) -> UIFont {
        UIFontMetrics(forTextStyle: style).scaledFont(for: UIFont(name: heavy.face, size: size) ?? .systemFont(ofSize: size))
    }
}
