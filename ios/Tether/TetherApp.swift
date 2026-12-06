import SwiftUI

@main
struct TetherApp: App {
    @State private var model = AppModel()
    @Environment(\.scenePhase) private var phase

    var body: some Scene {
        WindowGroup {
            RootView()
                .environment(model)
                .task { await model.start() }
                .onChange(of: phase, initial: true) { model.phaseChanged(phase) }
        }
    }
}

struct RootView: View {
    @Environment(AppModel.self) private var model

    var body: some View {
        if let client = model.client {
            ConversationsView(client: client)
        } else if let problem = model.problem {
            ContentUnavailableView(
                "Tether couldn't open your account on this iPhone.",
                systemImage: "exclamationmark.triangle",
                description: Text(problem)
            )
        } else if model.starting {
            ProgressView()
        } else {
            OnboardingView()
        }
    }
}
