import SwiftUI

/// Says so while the phone has no connection at all.
struct OfflineBar: View {
    @Environment(AppModel.self) private var model
    @State private var shown = false

    var body: some View {
        // Always something, so the task has a view to run on.
        VStack(spacing: 0) {
            if shown {
                Label("No connection. Messages go once it's back.", systemImage: "wifi.slash")
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                    .padding(8)
                    .frame(maxWidth: .infinity)
                    .background(.bar)
                    .transition(.move(edge: .top).combined(with: .opacity))
            }
        }
        .frame(maxWidth: .infinity)
        .onAppear { shown = !model.online }
        .task(id: model.online) {
            // Switching from Wi-Fi to mobile data takes a moment: that's not news.
            if !model.online, !shown { try? await Task.sleep(for: .seconds(1.5)) }
            guard !Task.isCancelled else { return }
            withAnimation { shown = !model.online }
        }
    }
}
