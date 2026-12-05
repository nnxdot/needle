import SwiftUI
import UIKit

extension StoryData {
    /// A year with music, and its pictures, for the card; nil when nothing played that year.
    static func card(year: Int32, store: Store) async -> (story: StoryData, images: [String: UIImage])? {
        guard let story = await load(year: year, store: store), story.plays > 0 else { return nil }
        return (story, await images(for: story))
    }
}

/// "Your 2026 in music" at the top of History (and on Home in December and January): a 2x2
/// cover mosaic, the title, the hours, and a round play button. It rests: no looping motion.
/// A tap opens the story, which grows out of the card; a long press has the year's actions.
struct YearStoryCard: View {
    let story: StoryData
    let images: [String: UIImage]
    /// Opens the story as soon as the card shows (the `year` route, for links and tests).
    var opensAtOnce = false

    @Environment(Store.self) private var store
    @Environment(\.accessibilityReduceMotion) private var systemReduceMotion
    @State private var years: [Int32] = []
    @State private var frame: CGRect = .zero
    @State private var shown: (story: StoryData, images: [String: UIImage])?
    @State private var presented = false
    @State private var openedAtOnce = false

    private var year: Int32 { Int32(story.year) }

    var body: some View {
        Button { show(story, images) } label: { face }
            .buttonStyle(CardPress())
            .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { frame = $0 }
            .contextMenu { menu }
            .accessibilityLabel("Your \(String(story.year)) in music, \(story.hoursLine)")
            .accessibilityHint("Plays your year as a story")
            .task(id: store.libraryVersion) {
                years = await store.load { try $0.listeningYears() } ?? []
            }
            .task {
                guard opensAtOnce, !openedAtOnce else { return }
                openedAtOnce = true
                try? await Task.sleep(for: .seconds(0.6))
                show(story, images)
            }
            .fullScreenCover(isPresented: $presented) {
                if let shown {
                    YearStoryView(story: shown.story, images: shown.images, origin: frame,
                                  reduced: systemReduceMotion || store.app.reduceMotion) { hide() }
                        .presentationBackground(.clear)
                }
            }
    }

    // MARK: The card

    private var face: some View {
        HStack(spacing: 14) {
            mosaic
            VStack(alignment: .leading, spacing: 3) {
                Text("Your \(String(story.year)) in music")
                    .font(.custom("Bricolage Grotesque", size: 18, relativeTo: .headline).weight(.heavy))
                    .tracking(-0.18)
                    .foregroundStyle(StoryData.paper)
                Text(story.hoursLine)
                    .font(.custom("Inter", size: 12, relativeTo: .caption).weight(.medium))
                    .foregroundStyle(StoryData.paper.opacity(0.7))
            }
            .lineLimit(2)
            .minimumScaleFactor(0.8)
            Spacer(minLength: 8)
            Image(systemName: "play.fill")
                .font(.system(size: 14, weight: .bold))
                .foregroundStyle(StoryData.ink)
                .offset(x: 1.5)
                .frame(width: 36, height: 36)
                .background(StoryData.paper, in: Circle())
                .accessibilityHidden(true)
        }
        .padding(.leading, 12)
        .padding(.trailing, 14)
        .frame(maxWidth: .infinity, minHeight: 88, alignment: .leading)
        .background {
            ZStack {
                StoryData.ink
                Aurora(colors: story.palette(0), time: nil).opacity(0.5)
                StoryGrain()
            }
        }
        .clipShape(RoundedRectangle(cornerRadius: 18, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 18, style: .continuous).strokeBorder(StoryData.amber.opacity(0.22)))
        .contentShape(RoundedRectangle(cornerRadius: 18, style: .continuous))
    }

    private var mosaic: some View {
        let covers = story.covers.isEmpty ? story.songs.map(\.artwork) : story.covers
        return Grid(horizontalSpacing: 2, verticalSpacing: 2) {
            ForEach(0..<2) { row in
                GridRow {
                    ForEach(0..<2) { column in
                        let i = row * 2 + column
                        StoryPicture(picture: covers.isEmpty ? .init(path: nil, seed: "needle \(i)") : covers[i % covers.count], images: images)
                            .frame(width: 31, height: 31)
                    }
                }
            }
        }
        .frame(width: 64, height: 64)
        .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
        .accessibilityHidden(true)
    }

    // MARK: The long press

    @ViewBuilder
    private var menu: some View {
        Button { YearActions.playTop(year, store: store) } label: { Label("Play top 50", systemImage: "play.fill") }
        Button { YearActions.makePlaylist(year, store: store) } label: { Label("Make a playlist", systemImage: "music.note.list") }
        Button { YearActions.savePicture(story, images: images, made: nil, store: store) } label: {
            Label("Save picture", systemImage: "square.and.arrow.down")
        }
        let others = years.filter { $0 != year }
        if !others.isEmpty {
            Menu {
                ForEach(others, id: \.self) { other in
                    Button(String(other)) { openYear(other) }
                }
            } label: {
                Label("Other years", systemImage: "calendar")
            }
        }
    }

    // MARK: Opening

    private func openYear(_ other: Int32) {
        Task {
            guard let loaded = await StoryData.load(year: other, store: store) else { return }
            let pictures = await StoryData.images(for: loaded)
            // The menu closes first.
            try? await Task.sleep(for: .seconds(0.35))
            show(loaded, pictures)
        }
    }

    /// The story comes up with no system move: it grows out of the card itself.
    private func show(_ story: StoryData, _ images: [String: UIImage]) {
        guard !presented else { return }
        shown = (story, images)
        var transaction = Transaction()
        transaction.disablesAnimations = true
        withTransaction(transaction) { presented = true }
    }

    private func hide() {
        var transaction = Transaction()
        transaction.disablesAnimations = true
        withTransaction(transaction) { presented = false }
        shown = nil
    }
}

/// The card answers a press at once: 98%.
private struct CardPress: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .scaleEffect(configuration.isPressed ? 0.98 : 1)
            .animation(.easeOut(duration: 0.12), value: configuration.isPressed)
    }
}
