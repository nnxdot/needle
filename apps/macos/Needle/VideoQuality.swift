import SwiftUI

/// Video quality (DESIGN part 19, QUALITY-APPS.md): the core keeps the two settings (the choice,
/// Auto or a height; "Low data mode") and picks the picture; a change comes as a new picture link
/// (`VideoShow`). Its reads do not wait.
@MainActor @Observable
final class VideoQualityModel {
    static let shared = VideoQualityModel()
    private(set) var now: VideoQuality?

    func read() {
        let next = Store.shared.core.videoQuality()
        if next != now { now = next }
    }

    func choose(_ height: UInt32) {
        Task {
            _ = await Store.shared.ask { try $0.setVideoQuality(height: height) }
            read()
        }
    }

    func setLowData(_ on: Bool) {
        Task {
            _ = await Store.shared.ask { try $0.setLowDataMode(on: on) }
            read()
        }
    }

    /// The row's value: "Auto · 720p", "Auto" while the height is not known, "Auto · 480p · Low
    /// data" when Low data mode limits it, or the chosen height, "1080p".
    static func value(_ q: VideoQuality) -> String {
        guard q.choice == 0 else { return "\(q.choice)p" }
        if q.lowDataLimits { return "Auto · \(q.playingHeight > 0 ? q.playingHeight : 480)p · Low data" }
        return q.playingHeight > 0 ? "Auto · \(q.playingHeight)p" : "Auto"
    }
}

/// The big player's More: "Video quality" with its value, only while a video's picture shows and
/// the video offers two heights or more. A click opens the choices (the Mac's own menu): "Auto",
/// then each height, the chosen one checked; under a divider the switch "Low data mode" (a
/// checked item). One click chooses and closes the menu (a Mac menu closes at every click).
struct VideoQualityRow: View {
    private var store: Store { .shared }

    var body: some View {
        let model = VideoQualityModel.shared
        Group {
            if VideoShow.shared.stageOn, let q = model.now, q.heights.count >= 2 {
                Menu {
                    Picker("Video quality", selection: Binding(get: { q.choice }, set: { model.choose($0) })) {
                        Text("Auto").tag(UInt32(0))
                        ForEach(q.heights, id: \.self) { h in Text("\(h)p").tag(h) }
                    }
                    .pickerStyle(.inline)
                    .labelsHidden()
                    Divider()
                    Toggle("Low data mode", isOn: Binding(get: { q.lowData }, set: { model.setLowData($0) }))
                } label: {
                    HStack(spacing: 14) {
                        Image(systemName: "sparkles.tv").font(.system(size: 15)).opacity(0.7).frame(width: 24)
                        Text("Video quality").font(.needle(.body)).lineLimit(1)
                        Spacer(minLength: 8)
                        Text(VideoQualityModel.value(q)).font(.needle(.callout)).foregroundStyle(.white.opacity(0.6)).monospacedDigit()
                    }
                    .frame(height: 36)
                    .contentShape(Rectangle())
                    .hoverHighlight(outset: 8)
                }
                .menuStyle(.button)
                .buttonStyle(.plain)
                .menuIndicator(.hidden)
                .help("Video quality")
                .accessibilityValue(VideoQualityModel.value(q))
            }
        }
        .task {
            // Read while More shows (the height playing can change with Auto).
            while !Task.isCancelled {
                model.read()
                try? await Task.sleep(for: .seconds(2))
            }
        }
    }
}

/// Settings › Playback: "Low data mode", the same setting as the switch in the player's More.
struct LowDataRow: View {
    var body: some View {
        let model = VideoQualityModel.shared
        SettingRow(title: "Low data mode", detail: "Smaller video pictures, to use less data.", icon: "arrow.down.circle") {
            RowToggle(isOn: Binding(get: { model.now?.lowData ?? false }, set: { model.setLowData($0) }))
                .toggleStyle(.switch).labelsHidden()
        }
        .task { model.read() }
    }
}
