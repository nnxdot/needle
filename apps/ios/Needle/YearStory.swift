import SwiftUI
import UIKit

/// The story's state: which page shows, its one clock (the progress bar's), what holds it, the
/// colours between pages, and the bubbles and confetti.
@MainActor
@Observable
final class StoryEngine {
    enum Page: Int, CaseIterable {
        case intro, hours, months, artist, songs, sound, share

        /// How long the page stays; the last stays until closed.
        var duration: Double { [3.6, 4.6, 4.4, 4.6, 4.8, 6.5, 7][rawValue] }
    }

    /// What holds the clock: a held finger and Space show it (the bars fade); a pull and a
    /// grabbed bubble hold it quietly.
    enum Pause: Hashable { case hold, pull, bubble, key }

    /// Colours on their way from one page's to the next (0.9 s).
    struct Blend {
        var from: [Color]
        var to: [Color]
        var at: Date

        func colors(_ date: Date) -> [Color] {
            let k = Curve.ease(date.timeIntervalSince(at) / 0.9)
            guard k < 1 else { return to }
            return zip(from, to).map { $0.mix(with: $1, by: k) }
        }
    }

    let story: StoryData
    let pages: [Page]
    let reduced: Bool
    private(set) var index = 0
    private(set) var pauses: Set<Pause> = []
    private(set) var blend: Blend
    /// Goes up when a bubble is grabbed and when the last card lands (a light tap each).
    private(set) var grabs = 0
    private(set) var landings = 0
    let tilt = Tilt()
    let bubbles = BubbleSim()
    let confetti = Confetti()
    @ObservationIgnored var close: () -> Void = {}
    /// The page's time before the clock last started, and when it started (nil: held).
    @ObservationIgnored private var base: Double = 0
    @ObservationIgnored private var since: Date? = .now
    /// The page going out keeps its last time while it fades.
    @ObservationIgnored private var leaving: (index: Int, time: Double)?
    @ObservationIgnored private var landedIndex: Int?
    @ObservationIgnored private var advance: Task<Void, Never>?
    @ObservationIgnored private var bubbleRelease: Task<Void, Never>?

    init(story: StoryData, reduced: Bool) {
        self.story = story
        self.reduced = reduced
        pages = Page.allCases.filter { page in
            switch page {
            case .artist: story.artist != nil
            case .songs: !story.songs.isEmpty
            case .sound: !story.genres.isEmpty
            default: true
            }
        }
        blend = Blend(from: story.palette(0), to: story.palette(0), at: .distantPast)
    }

    var page: Page { pages[index] }
    var isLast: Bool { index == pages.count - 1 }
    /// The bars and the top row fade out.
    var holding: Bool { pauses.contains(.hold) || pauses.contains(.key) }
    /// Nothing on the page moves (a grabbed bubble still follows the finger).
    var frozen: Bool { pauses.contains(.hold) || pauses.contains(.pull) || pauses.contains(.key) }

    func start() {
        base = 0
        since = .now
        schedule()
    }

    /// The page's own time at `date`.
    func time(_ date: Date) -> Double {
        base + (since.map { max(0, date.timeIntervalSince($0)) } ?? 0)
    }

    /// Page `i`'s time: the page showing runs; the one going out keeps where it was.
    func time(of i: Int, at date: Date) -> Double {
        if i == index { return time(date) }
        if let leaving, leaving.index == i { return leaving.time }
        return 0
    }

    func show(_ i: Int) {
        let i = min(max(i, 0), pages.count - 1)
        let now = Date.now
        leaving = (index, time(now))
        bubbleRelease?.cancel()
        pauses = []
        let from = blend.colors(now)
        withAnimation(.linear(duration: 0.32)) { index = i }
        base = 0
        since = now
        landedIndex = nil
        blend = Blend(from: from, to: story.palette(page.rawValue), at: now)
        if page == .sound { bubbles.reset(story.genres, settled: reduced) }
        if page != .share {
            confetti.stop()
            tilt.stop()
        }
        schedule()
    }

    func next() {
        if isLast { close() } else { show(index + 1) }
    }

    func back() { show(index - 1) }

    func pause(_ reason: Pause) {
        if pauses.isEmpty {
            base = time(.now)
            since = nil
            advance?.cancel()
        }
        pauses.insert(reason)
    }

    func resume(_ reason: Pause) {
        guard pauses.remove(reason) != nil, pauses.isEmpty else { return }
        since = .now
        schedule()
    }

    /// Space: holds, or lets go.
    func toggleKeyPause() {
        if pauses.contains(.key) { resume(.key) } else { pause(.key) }
    }

    func grabbed() {
        bubbleRelease?.cancel()
        pause(.bubble)
        grabs += 1
    }

    /// The story goes on 1.2 s after a bubble is let go.
    func letGo() {
        bubbleRelease?.cancel()
        bubbleRelease = Task { [weak self] in
            try? await Task.sleep(for: .seconds(1.2))
            guard !Task.isCancelled else { return }
            self?.resume(.bubble)
        }
    }

    /// The share card has landed: confetti, the tilt, and a light tap.
    func landed() {
        guard landedIndex != index else { return }
        landedIndex = index
        landings += 1
        guard !reduced else { return }
        confetti.burst(width: BubbleSim.size.width, from: 96)
        tilt.start()
    }

    func stop() {
        advance?.cancel()
        bubbleRelease?.cancel()
        confetti.stop()
        tilt.stop()
        pauses = []
    }

    /// The next page comes when this one's bar is full. Not with VoiceOver: then each page
    /// stays until the next is asked for.
    private func schedule() {
        advance?.cancel()
        guard !isLast, pauses.isEmpty, !UIAccessibility.isVoiceOverRunning else { return }
        let left = max(0, page.duration - time(.now))
        advance = Task { [weak self] in
            try? await Task.sleep(for: .seconds(left))
            guard !Task.isCancelled, let self, self.pauses.isEmpty else { return }
            self.show(self.index + 1)
        }
    }
}

/// The story's room on the screen: the full story, and the drawing's 282 x 602 page inside it
/// at `u` points a unit.
struct StoryLayout {
    var size: CGSize
    var canvas: CGRect
    var u: CGFloat

    init(size: CGSize, insets: EdgeInsets) {
        self.size = size
        let height = max(1, size.height - insets.top - insets.bottom)
        // Never 0: the first layout can come with no size.
        u = max(0.01, min(size.width / 282, height / 602))
        canvas = CGRect(x: (size.width - 282 * u) / 2, y: insets.top + (height - 602 * u) / 2, width: 282 * u, height: 602 * u)
    }

    /// A point on the screen in the drawing's units.
    func unit(_ point: CGPoint) -> CGPoint {
        CGPoint(x: (point.x - canvas.minX) / u, y: (point.y - canvas.minY) / u)
    }
}

/// The year story: it grows out of the History card, plays its seven pages, and shrinks back
/// into the card. Full screen on a phone; a column with arrows beside it in a wide window.
struct YearStoryView: View {
    let images: [String: UIImage]
    /// The card, in the window, to grow out of and close into.
    let origin: CGRect
    let closed: () -> Void

    @Environment(Store.self) private var store
    @Environment(\.horizontalSizeClass) private var sizeClass
    @State private var engine: StoryEngine
    /// 0 at the card, 1 open.
    @State private var reveal: CGFloat = 0
    @State private var pull: CGFloat = 0
    @State private var fade: Double = 1
    @State private var closing = false
    @State private var picture: URL?
    @State private var touch = Touch()

    init(story: StoryData, images: [String: UIImage], origin: CGRect, reduced: Bool, closed: @escaping () -> Void) {
        self.images = images
        self.origin = origin
        self.closed = closed
        _engine = State(initialValue: StoryEngine(story: story, reduced: reduced))
        _fade = State(initialValue: reduced ? 0 : 1)
    }

    private var story: StoryData { engine.story }
    private var reduced: Bool { engine.reduced }

    var body: some View {
        // The outer reader keeps the safe area, for the Dynamic Island and the home bar; the story
        // itself fills the screen.
        GeometryReader { outer in
            let safe = outer.safeAreaInsets
            GeometryReader { geo in
                content(geo, safe: safe)
            }
            .ignoresSafeArea()
        }
        .statusBarHidden()
        .persistentSystemOverlays(.hidden)
        .sensoryFeedback(.impact(weight: .light), trigger: engine.grabs) { _, _ in store.app.haptics }
        .sensoryFeedback(.impact(weight: .light), trigger: engine.landings) { _, _ in store.app.haptics }
        .onAppear(perform: open)
        .onDisappear { engine.stop() }
        .task {
            // After the opening move, so it stays smooth.
            try? await Task.sleep(for: .seconds(0.6))
            picture = await YearActions.picture(story, images: images, store: store)
            #if DEBUG
            print("year story: share picture \(picture?.lastPathComponent ?? "not made")")
            #endif
        }
    }

    private func content(_ geo: GeometryProxy, safe: EdgeInsets) -> some View {
        let window = geo.frame(in: .global)
        let wide = sizeClass == .regular && geo.size.width >= 600
        let box = wide ? Self.column(in: geo.size) : CGRect(origin: .zero, size: geo.size)
        let card = origin.offsetBy(dx: -window.minX - box.minX, dy: -window.minY - box.minY)
        let layout = StoryLayout(size: box.size, insets: wide ? EdgeInsets() : safe)
        return ZStack(alignment: .topLeading) {
            backdrop(wide: wide, height: box.height)
            stage(layout, wide: wide, globalOrigin: CGPoint(x: window.minX + box.minX, y: window.minY + box.minY))
                .frame(width: box.width, height: box.height)
                .clipShape(Reveal(from: card, progress: reveal, startRadius: 18, endRadius: wide ? 28 : 0))
                .clipShape(RoundedRectangle(cornerRadius: min(28, max(0, pull) / 120 * 28), style: .continuous))
                .opacity(fade)
                .scaleEffect(1 - min(max(pull, 0), 400) / 2000)
                .offset(x: box.minX, y: box.minY + pull)
            if wide { arrows(box) }
        }
    }

    /// The column in a wide window: the window's height less 64 (at most 900), 9:19.5.
    static func column(in size: CGSize) -> CGRect {
        var height = max(1, min(size.height - 64, 900))
        var width = height * 9 / 19.5
        let room = max(1, size.width - 2 * (44 + 32))
        if width > room {
            width = room
            height = width * 19.5 / 9
        }
        return CGRect(x: (size.width - width) / 2, y: (size.height - height) / 2, width: width, height: height)
    }

    // MARK: Open and close

    private func open() {
        engine.close = close
        engine.start()
        YearActions.startStoryMusic(story, store: store)
        if reduced {
            reveal = 1
            withAnimation(.easeInOut(duration: 0.2)) { fade = 1 }
        } else {
            withAnimation(.timingCurve(0.32, 0.72, 0, 1, duration: 0.45)) { reveal = 1 }
        }
    }

    private func close() {
        guard !closing else { return }
        closing = true
        engine.stop()
        if reduced {
            withAnimation(.easeInOut(duration: 0.2)) { fade = 0 } completion: { closed() }
        } else {
            withAnimation(.timingCurve(0.32, 0.72, 0, 1, duration: 0.38)) {
                reveal = 0
                pull = 0
                fade = 0.6
            } completion: { closed() }
        }
    }

    // MARK: Behind the story

    @ViewBuilder
    private func backdrop(wide: Bool, height: CGFloat) -> some View {
        if wide {
            // A dark scrim in the page's colours.
            TimelineView(.animation(minimumInterval: 1 / 30, paused: reduced)) { context in
                ZStack {
                    StoryData.ink.opacity(0.9)
                    Aurora(colors: engine.blend.colors(context.date), time: reduced ? nil : context.date.timeIntervalSinceReferenceDate)
                        .opacity(0.3)
                }
            }
            .opacity(Double(reveal) * fade)
            .accessibilityHidden(true)
        } else {
            // The History page dims, and un-dims as the story is pulled down.
            Color.black.opacity(0.6 * Double(reveal) * (1 - Double(min(1, max(0, pull) / height))) * (reduced ? fade : 1))
                .accessibilityHidden(true)
        }
    }

    private func arrows(_ box: CGRect) -> some View {
        ZStack(alignment: .topLeading) {
            arrow("chevron.left", label: "Previous page") { engine.back() }
                .offset(x: box.minX - 44 - 24, y: box.midY - 22)
                .opacity(engine.index == 0 ? 0.35 : 1)
            arrow("chevron.right", label: engine.isLast ? "Close" : "Next page") { engine.next() }
                .offset(x: box.maxX + 24, y: box.midY - 22)
        }
        .opacity(Double(reveal) * fade)
    }

    private func arrow(_ symbol: String, label: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: symbol)
                .font(.system(size: 17, weight: .semibold))
                .foregroundStyle(StoryData.paper)
                .frame(width: 44, height: 44)
                .background(StoryData.paper.opacity(0.14), in: Circle())
                .overlay(Circle().strokeBorder(StoryData.paper.opacity(0.2)))
        }
        .buttonStyle(PressScale())
        .accessibilityLabel(label)
    }

    // MARK: The story

    private func stage(_ layout: StoryLayout, wide: Bool, globalOrigin: CGPoint) -> some View {
        let u = layout.u
        let canvas = layout.canvas
        return ZStack(alignment: .topLeading) {
            StoryData.ink
            TimelineView(.animation(minimumInterval: 1 / 30, paused: reduced && engine.blend.at < .now.addingTimeInterval(-1))) { context in
                Aurora(colors: engine.blend.colors(context.date), time: reduced ? nil : context.date.timeIntervalSinceReferenceDate)
                    .opacity(0.7)
            }
            StoryGrain()
            Vignette()
            ZStack(alignment: .topLeading) {
                StoryPageView(engine: engine, index: engine.index, u: u, images: images)
                    .id(engine.index)
                    .transition(Self.pageTransition(reduced))
            }
            .frame(width: canvas.width, height: canvas.height, alignment: .topLeading)
            .offset(x: canvas.minX, y: canvas.minY)
            // Taps, holds, the pull down, and bubbles: one touch, decided where it starts.
            Color.clear
                .contentShape(.rect)
                .gesture(storyGesture(layout, globalOrigin: globalOrigin))
                .accessibilityHidden(true)
            top(u)
                .frame(width: canvas.width, alignment: .topLeading)
                .offset(x: canvas.minX, y: canvas.minY)
            if engine.page == .share {
                shareButtons(u)
                    .frame(width: canvas.width - 68 * u)
                    .offset(x: canvas.minX + 34 * u, y: canvas.maxY - 26 * u - 48 * u)
                    .transition(Self.pageTransition(reduced))
            }
            // The arrows change pages with only the page's own fade.
            StoryKeys(back: { engine.back() }, next: { engine.next() }, pause: { engine.toggleKeyPause() }, close: close)
                .frame(width: 0, height: 0)
                .accessibilityHidden(true)
        }
        .accessibilityElement(children: .contain)
        .accessibilityAction(.escape, close)
        .accessibilityAction(named: "Next page") { engine.next() }
        .accessibilityAction(named: "Previous page") { engine.back() }
    }

    static func pageTransition(_ reduced: Bool) -> AnyTransition {
        if reduced { return .opacity.animation(.easeInOut(duration: 0.2)) }
        return .asymmetric(
            insertion: .opacity.combined(with: .scale(scale: 1.03)).animation(.timingCurve(0.23, 1, 0.32, 1, duration: 0.32)),
            removal: .opacity.combined(with: .scale(scale: 0.98)).animation(.timingCurve(0.25, 0.1, 0.25, 1, duration: 0.2)))
    }

    // MARK: Top: the bars, the song, and close

    private func top(_ u: CGFloat) -> some View {
        ZStack(alignment: .topLeading) {
            TimelineView(.animation(paused: !engine.pauses.isEmpty)) { context in
                let now = engine.time(context.date)
                HStack(spacing: 4 * u) {
                    ForEach(engine.pages.indices, id: \.self) { i in
                        let filled = i < engine.index ? 1 : i > engine.index ? 0 : min(1, now / engine.pages[i].duration)
                        Capsule()
                            .fill(StoryData.paper.opacity(0.25))
                            .overlay(alignment: .leading) {
                                GeometryReader { geo in
                                    Capsule().fill(StoryData.paper).frame(width: geo.size.width * filled)
                                }
                            }
                            .clipShape(Capsule())
                    }
                }
                .frame(height: 3 * u)
                .padding(.horizontal, 14 * u)
                .padding(.top, 14 * u)
            }
            .accessibilityElement()
            .accessibilityLabel("Page \(engine.index + 1) of \(engine.pages.count)")
            HStack {
                NowPlayingPill(song: pillSong, u: u, reduced: reduced)
                    .layoutPriority(1)
                Spacer(minLength: 8 * u)
                Button(action: close) {
                    ZStack {
                        Capsule().frame(width: 14 * u, height: 2 * u).rotationEffect(.degrees(45))
                        Capsule().frame(width: 14 * u, height: 2 * u).rotationEffect(.degrees(-45))
                    }
                    .foregroundStyle(StoryData.paper)
                    .frame(width: 44, height: 44)
                    .contentShape(Circle())
                }
                .buttonStyle(PressScale())
                .accessibilityLabel("Close")
            }
            .padding(.leading, 12 * u)
            .padding(.trailing, 6 * u)
            .padding(.top, 24 * u + 22 * u - 22)
            .frame(width: 282 * u)
        }
        .opacity(engine.holding ? 0 : 1)
        .animation(.timingCurve(0.23, 1, 0.32, 1, duration: 0.2), value: engine.holding)
    }

    /// The song that plays; with the made-up story and nothing playing, its top songs in turn.
    private var pillSong: NowPlayingPill.Song? {
        if let song = store.playback?.current {
            return .init(key: song.id, title: song.title, artist: song.artist,
                         picture: StoryData.Picture(path: song.cover, seed: song.album + song.artist), images: images)
        }
        guard story.demo, !story.songs.isEmpty else { return nil }
        let turn = [2, 2, 1, 1, 0, 0, 0][engine.page.rawValue]
        let song = story.songs[min(turn, story.songs.count - 1)]
        return .init(key: song.id, title: song.title, artist: song.artist, picture: song.artwork, images: images)
    }

    // MARK: The last page's buttons

    private func shareButtons(_ u: CGFloat) -> some View {
        HStack(spacing: 10 * u) {
            Group {
                if let picture {
                    ShareLink(item: picture, preview: SharePreview("Your \(String(story.year)) in music", image: Image(systemName: "photo"))) {
                        label("Share", u: u, solid: true)
                    }
                } else {
                    label("Share", u: u, solid: true).opacity(0.6)
                }
            }
            Button { YearActions.savePicture(story, images: images, made: picture, store: store) } label: {
                label("Save picture", u: u, solid: false)
            }
        }
        .buttonStyle(PressScale())
    }

    private func label(_ text: String, u: CGFloat, solid: Bool) -> some View {
        Text(text)
            .font(StoryType.text(13, u, weight: .bold))
            .foregroundStyle(solid ? StoryData.ink : StoryData.paper)
            .frame(maxWidth: .infinity)
            .frame(height: max(44, 48 * u))
            .background(solid ? StoryData.paper : StoryData.paper.opacity(0.14), in: Capsule())
            .overlay { if !solid { Capsule().strokeBorder(StoryData.paper.opacity(0.2)) } }
            .contentShape(Capsule())
    }

    // MARK: Touch

    /// One touch on the story: on a bubble it throws the bubble; else a tap (left third back,
    /// the rest on), a hold of 180 ms (pause), or a pull down (close).
    private func storyGesture(_ layout: StoryLayout, globalOrigin: CGPoint) -> some Gesture {
        DragGesture(minimumDistance: 0, coordinateSpace: .global)
            .onChanged { value in
                let local = CGPoint(x: value.location.x - globalOrigin.x, y: value.location.y - globalOrigin.y)
                if touch.start == nil { began(value, at: local, layout) }
                moved(value, at: local, layout)
            }
            .onEnded { value in
                let local = CGPoint(x: value.location.x - globalOrigin.x, y: value.location.y - globalOrigin.y)
                ended(value, at: local, layout)
            }
    }

    private func began(_ value: DragGesture.Value, at local: CGPoint, _ layout: StoryLayout) {
        guard !closing else { return }
        touch.start = value.startLocation
        touch.samples = [(value.location.y, value.time)]
        touch.mode = .story
        touch.held = false
        if engine.page == .sound, let hit = engine.bubbles.hit(layout.unit(local)) {
            touch.mode = .bubble
            engine.bubbles.grab(hit, at: layout.unit(local), time: value.time)
            engine.grabbed()
            return
        }
        touch.hold = Task {
            try? await Task.sleep(for: .milliseconds(180))
            guard !Task.isCancelled, touch.start != nil, touch.mode == .story else { return }
            touch.held = true
            engine.pause(.hold)
        }
    }

    private func moved(_ value: DragGesture.Value, at local: CGPoint, _ layout: StoryLayout) {
        guard !closing, touch.start != nil else { return }
        if touch.mode == .bubble {
            engine.bubbles.move(to: layout.unit(local), time: value.time)
            return
        }
        touch.samples.append((value.location.y, value.time))
        if touch.samples.count > 8 { touch.samples.removeFirst() }
        let dx = value.translation.width, dy = value.translation.height
        if touch.mode == .story, dy > 10, dy > 1.2 * abs(dx) {
            touch.mode = .pull
            touch.hold?.cancel()
            engine.pause(.pull)
        }
        if touch.mode == .pull {
            // Up past the start it gives less and less.
            pull = dy > 0 ? dy : -24 * CGFloat(log1p(Double(-dy / 24)))
        }
    }

    private func ended(_ value: DragGesture.Value, at local: CGPoint, _ layout: StoryLayout) {
        defer { touch = Touch() }
        touch.hold?.cancel()
        guard !closing, touch.start != nil else { return }
        switch touch.mode {
        case .bubble:
            engine.bubbles.release(at: value.time)
            engine.letGo()
        case .pull:
            // Speed over the last 80 ms; 0 if the finger rested more than 50 ms.
            let recent = touch.samples.filter { value.time.timeIntervalSince($0.1) < 0.08 }
            var speed: CGFloat = 0
            if recent.count > 1, let last = touch.samples.last, value.time.timeIntervalSince(last.1) < 0.05,
               let first = recent.first, let end = recent.last {
                speed = (end.0 - first.0) / CGFloat(max(1, end.1.timeIntervalSince(first.1) * 1000))
            }
            if value.translation.height > 0.22 * layout.size.height || speed > 0.5 {
                close()
            } else {
                withAnimation(.timingCurve(0.34, 1.3, 0.64, 1, duration: 0.35)) { pull = 0 }
                engine.resume(.hold)
                engine.resume(.pull)
            }
        case .story:
            if touch.held {
                engine.resume(.hold)
            } else if local.x < layout.size.width / 3 {
                engine.back()
            } else {
                engine.next()
            }
        }
    }
}

/// A touch on the story while it lasts.
@MainActor
final class Touch {
    enum Mode { case story, pull, bubble }
    var start: CGPoint?
    var mode = Mode.story
    var held = false
    var hold: Task<Void, Never>?
    var samples: [(CGFloat, Date)] = []
}

/// The story's outline while it grows from the card (`progress` 0) to its full size (1).
struct Reveal: Shape {
    var from: CGRect
    var progress: CGFloat
    var startRadius: CGFloat
    var endRadius: CGFloat

    var animatableData: CGFloat {
        get { progress }
        set { progress = newValue }
    }

    func path(in rect: CGRect) -> Path {
        let p = progress
        let frame = CGRect(x: from.minX + (rect.minX - from.minX) * p, y: from.minY + (rect.minY - from.minY) * p,
                           width: from.width + (rect.width - from.width) * p, height: from.height + (rect.height - from.height) * p)
        return Path(roundedRect: frame, cornerRadius: startRadius + (endRadius - startRadius) * p, style: .continuous)
    }
}

/// A press that answers at once: 97%.
struct PressScale: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .scaleEffect(configuration.isPressed ? 0.97 : 1)
            .animation(.easeOut(duration: 0.12), value: configuration.isPressed)
    }
}

/// The song that plays, small, at the top left: its cover turns; the pill's width springs when
/// the song changes.
struct NowPlayingPill: View {
    struct Song: Equatable {
        var key: String
        var title: String
        var artist: String
        var picture: StoryData.Picture
        var images: [String: UIImage]

        static func == (a: Song, b: Song) -> Bool { a.key == b.key && a.title == b.title }
    }

    let song: Song?
    let u: CGFloat
    let reduced: Bool

    static func cut(_ text: String, _ most: Int) -> String {
        text.count > most ? String(text.prefix(most - 1)).trimmingCharacters(in: .whitespaces) + "…" : text
    }

    var body: some View {
        if let song {
            HStack(spacing: 7 * u) {
                TimelineView(.animation(minimumInterval: 1 / 30, paused: reduced)) { context in
                    StoryPicture(picture: song.picture, images: song.images)
                        .frame(width: 24 * u, height: 24 * u)
                        .clipShape(Circle())
                        .rotationEffect(.degrees(reduced ? 0 : context.date.timeIntervalSinceReferenceDate.truncatingRemainder(dividingBy: 6) / 6 * 360))
                }
                // Short, as the drawing cuts them: the pill sizes to its words, and shortens them
                // more when the row has less room.
                Text(Self.cut(song.title, 22)).font(StoryType.text(11, u, weight: .semibold)).foregroundStyle(StoryData.paper)
                    .lineLimit(1).layoutPriority(1)
                Text(Self.cut(song.artist, 14)).font(StoryType.text(11, u)).foregroundStyle(StoryData.paper.opacity(0.65))
                    .lineLimit(1)
            }
            .id(song.key)
            .transition(reduced ? .opacity : .opacity.combined(with: .offset(y: 6 * u)))
            .padding(.leading, 3 * u)
            .padding(.trailing, 10 * u)
            .frame(height: 30 * u)
            .background(StoryData.ink.opacity(0.55), in: Capsule())
            .overlay(Capsule().strokeBorder(StoryData.paper.opacity(0.14)))
            .clipShape(Capsule())
            .animation(reduced ? .easeInOut(duration: 0.2) : .spring(duration: 0.4, bounce: 0.3), value: song.key)
            .accessibilityElement(children: .combine)
            .accessibilityLabel("Playing \(song.title) by \(song.artist)")
        }
    }
}
