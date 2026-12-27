import SwiftUI

// EXPERIMENT (branch list-try, never to be merged): the app's own list (MessageList.swift and Scrolling.swift are copies).

struct Own: View {
    let driver: Driver
    @State private var place = ListPlace()

    enum Input: Equatable { case top, message(Message, oldest: Bool), end(Int) }

    var body: some View {
        let messages = driver.messages
        let grown = driver.typing
        VStack(spacing: 0) {
            Color(white: 0.12).frame(height: 62).background { Probe(id: "head") }.background { Color(white: 0.12).ignoresSafeArea() }
            MessageList(
                place: place, ids: messages.map(\.id), opensAt: driver.leftOff.map { .upper($0) } ?? .end,
                mine: messages.last?.outgoing == true, kept: nil, older: driver.more ? { driver.older() } : nil,
                input: { part -> Input in
                    switch part {
                    case .top: .top
                    case .end: .end(grown)
                    case .row(let number): .message(messages[number], oldest: number == 0)
                    }
                }
            ) { input in
                switch input {
                case .top: Color.clear.frame(height: 12)
                case .message(let message, let oldest): Row(message: message, oldest: oldest)
                case .end(let grown): ChatEnd(typing: grown)
                }
            }
            Color(white: 0.12).frame(height: driver.bar).background { Probe(id: "bar") }
        }
        .onChange(of: driver.goneDown) { place.goToEnd() }
        .task {
            driver.go = { [place] in place.show($0) }
            driver.opened = true
        }
    }
}
