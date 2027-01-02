import SwiftUI

/// The ones a tap away.
let commonReactions = ["👍", "❤️", "😂", "😮", "😢", "🙏"]

/// Drawn as pictures: a menu's row of buttons only takes those.
let reactionPictures: [String: Image] = Dictionary(uniqueKeysWithValues: commonReactions.map { emoji in
    let text = NSAttributedString(string: emoji, attributes: [.font: UIFont.systemFont(ofSize: 26)])
    let picture = UIGraphicsImageRenderer(size: text.size()).image { _ in text.draw(at: .zero) }
    return (emoji, Image(uiImage: picture.withRenderingMode(.alwaysOriginal)))
})

/// Pick a reaction: one of the emojis you made, a few common ones, or any from the emoji keyboard.
struct ReactionPicker: View {
    let mine: String?
    let onPick: (String) -> Void
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @Environment(\.mine) private var hue

    var body: some View {
        let own = model.emojis.own
        // All of it shows. But what's in here stays where it is when the keyboard comes: the window makes way for that, and there's no
        // room at all until it has.
        ScrollView {
            VStack(spacing: 14) {
                if !own.isEmpty { yours(own) }
                HStack(spacing: 0) {
                    ForEach(commonReactions, id: \.self) { emoji in
                        Button(emoji) { pick(emoji) }
                            .font(.system(size: 30))
                            .buttonStyle(.dims)
                            .frame(width: 48, height: 48)
                            .background(emoji.isSame(emoji: mine) ? hue.mine : .clear, in: .rect(cornerRadius: 12))
                            .frame(maxWidth: .infinity)
                    }
                }
                EmojiField(onPick: pick)
                    .frame(height: 46)
                    .padding(.horizontal, 14)
                    .background(.higher, in: .rect(cornerRadius: 11))
            }
            .padding(.horizontal, 16)
            .padding(.top, 22)
        }
        .scrollBounceBehavior(.basedOnSize)
        .background(.up)
        .window(.window, [.height(own.isEmpty ? 170 : 238)])
    }

    /// They scroll from one edge to the other.
    private func yours(_ own: [CustomEmoji]) -> some View {
        ScrollView(.horizontal) {
            LazyHStack(spacing: 1) {
                ForEach(own) { one in
                    Button { pick(one.id) } label: {
                        Emoji(model.emojis.look(one.id), 42)
                            .frame(width: 54, height: 54)
                            .background(one.id == mine ? hue.mine : .clear, in: .rect(cornerRadius: 12))
                            .contentShape(.rect)
                    }
                    .buttonStyle(.dims)
                    .accessibilityLabel(one.spoken)
                }
            }
            .padding(.horizontal, 10)
        }
        .scrollIndicators(.hidden)
        .frame(height: 54)
        .padding(.horizontal, -16)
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
        field.attributedPlaceholder = NSAttributedString(string: "Any emoji", attributes: [.foregroundColor: Tone.dim])
        field.font = .look(16)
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
