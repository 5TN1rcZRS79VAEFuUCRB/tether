import SwiftUI

/// The ones a tap away.
let commonReactions = ["👍", "❤️", "😂", "😮", "😢", "🙏"]

/// Drawn as pictures: a menu's row of buttons only takes those.
let reactionPictures: [String: Image] = Dictionary(uniqueKeysWithValues: commonReactions.map { emoji in
    let text = NSAttributedString(string: emoji, attributes: [.font: UIFont.systemFont(ofSize: 26)])
    let picture = UIGraphicsImageRenderer(size: text.size()).image { _ in text.draw(at: .zero) }
    return (emoji, Image(uiImage: picture.withRenderingMode(.alwaysOriginal)))
})

/// Pick a reaction: a few common ones, or any from the emoji keyboard.
struct ReactionPicker: View {
    let mine: String?
    let onPick: (String) -> Void
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        VStack(spacing: 16) {
            HStack {
                ForEach(commonReactions, id: \.self) { emoji in
                    Button(emoji) { pick(emoji) }
                        .font(.largeTitle)
                        .padding(4)
                        .background(emoji == mine ? AnyShapeStyle(.tint.opacity(0.3)) : AnyShapeStyle(.clear), in: .circle)
                        .frame(maxWidth: .infinity)
                }
            }
            EmojiField(onPick: pick)
                .frame(height: 44)
                .padding(.horizontal, 12)
                .background(.quaternary, in: .rect(cornerRadius: 10))
        }
        .padding()
        .presentationDetents([.height(170)])
    }

    private func pick(_ emoji: String) {
        dismiss()
        onPick(emoji)
    }
}

/// A field that opens the emoji keyboard and takes a single emoji.
private struct EmojiField: UIViewRepresentable {
    let onPick: (String) -> Void

    final class Field: UITextField {
        // Without this, iOS ignores textInputMode below.
        override var textInputContextIdentifier: String? { "" }
        override var textInputMode: UITextInputMode? {
            UITextInputMode.activeInputModes.first { $0.primaryLanguage == "emoji" } ?? super.textInputMode
        }
    }

    final class Coordinator: NSObject, UITextFieldDelegate {
        var onPick: (String) -> Void = { _ in }

        func textField(_ field: UITextField, shouldChangeCharactersIn range: NSRange, replacementString text: String) -> Bool {
            if let character = text.first, character.isEmoji { onPick(String(character)) }
            return false
        }
    }

    func makeCoordinator() -> Coordinator { Coordinator() }

    func makeUIView(context: Context) -> Field {
        let field = Field()
        field.placeholder = "Any emoji"
        field.delegate = context.coordinator
        return field
    }

    func updateUIView(_ field: Field, context: Context) {
        context.coordinator.onPick = onPick
    }
}

extension Character {
    var isEmoji: Bool {
        guard let first = unicodeScalars.first else { return false }
        // Digits and # count as emoji too, unless something follows them.
        return first.properties.isEmojiPresentation || (first.properties.isEmoji && unicodeScalars.count > 1)
    }
}

extension String {
    /// One to three emoji and nothing else: shown big.
    var isFewEmoji: Bool {
        let shown = filter { !$0.isWhitespace }
        return (1...3).contains(shown.count) && shown.allSatisfy(\.isEmoji)
    }
}
