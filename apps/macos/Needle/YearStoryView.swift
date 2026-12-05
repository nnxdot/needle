import AppKit
import SwiftUI

/// The year story that shows over the window: which year, where it grew from, and its one
/// clock (YEAR-STORY.md › Gestures and the clock). The progress bar's time drives each page:
/// when it is full, the next page shows; every page's motion is drawn from the same time, so
/// a pause holds all of it.
@MainActor @Observable
final class YearStoryShow {
    static let shared = YearStoryShow()

    /// Each page's time on screen; the last page stays.
    static let durations: [Double] = [3.6, 4.6, 4.4, 4.6, 4.8, 6.5, 7.0]
    static let pages = 7
    /// Which top song the pill shows on each page while nothing plays.
    static let songAt = [2, 2, 1, 1, 0, 0, 0]

    private(set) var model: YearStoryModel?
    /// Over the window: from the start of the grow to the end of the shrink.
    private(set) var mounted = false
    /// Grown into the column (animated).
    private(set) var expanded = false
    /// The card it grew out of, in the window's coordinates; nil: it grows from the middle.
    private(set) var origin: CGRect?
    /// The year of the card it grew out of (that card hides while the story shows).
    private(set) var originYear: Int?
    private(set) var page = 0
    /// Paused by a hold or Space: the bars and the top row fade out.
    private(set) var holding = false
    /// The story pulled down (points), before it closes or springs back.
    var pull: CGFloat = 0
    /// The arrow keys were used: the arrow buttons show.
    var keyboardUsed = false

    @ObservationIgnored private var pageStart = Date()
    @ObservationIgnored private var storyStart = Date()
    @ObservationIgnored private var pausedAt: Date?
    @ObservationIgnored private var advance: Task<Void, Never>?
    @ObservationIgnored private var quietResume: Task<Void, Never>?
    @ObservationIgnored private var paletteFrom = YearLook.defaultPalette
    @ObservationIgnored private var paletteChanged = Date.distantPast
    /// The genre bubbles, for page 6 (made when it shows).
    @ObservationIgnored var bubbles: BubbleSim?

    var paused: Bool { pausedAt != nil }

    /// Seconds into the page shown, held while paused.
    func pageTime(_ now: Date) -> Double { (pausedAt ?? now).timeIntervalSince(pageStart) }

    /// Seconds since the story opened, held while paused (the aurora's time).
    func storyTime(_ now: Date) -> Double { (pausedAt ?? now).timeIntervalSince(storyStart) }

    /// The page's colours, fading from the last page's over 0.9 s.
    func palette(_ now: Date) -> [Color] {
        guard let model else { return YearLook.defaultPalette }
        let to = model.palette(page)
        let k = storyRamp((pausedAt ?? now).timeIntervalSince(paletteChanged), 0, 0.9, .easeInOut)
        guard k < 1 else { return to }
        return zip(paletteFrom, to).map { $0.mix(with: $1, by: k) }
    }

    // MARK: Opening and closing

    /// The cards on screen, by year (window coordinates), so a menu or the palette opens the
    /// story out of the card when one shows.
    @ObservationIgnored var cards: [Int: CGRect] = [:]

    /// Opens the story of `year`, grown out of its card when one is on screen.
    func open(year: Int, from frame: CGRect? = nil) {
        guard !mounted else { return }
        let frame = frame ?? cards[year]
        let store = Store.shared
        // The keys go to the story, not to a field under it.
        if let window = NSApp.keyWindow, window.firstResponder is NSText { window.makeFirstResponder(nil) }
        Task {
            guard let loaded = await YearStoryModel.load(year: year, store: store) else {
                store.notify("No listening in \(String(year)) yet.")
                return
            }
            model = loaded
            origin = frame
            originYear = frame == nil ? nil : year
            pull = 0
            keyboardUsed = false
            storyStart = Date()
            paletteFrom = loaded.palette(0)
            mounted = true
            show(0)
            YearStoryActions.playUnderStory(loaded, store: store)
        }
    }

    /// Grows into the column: called by the overlay once it is on screen at the card.
    func grow() {
        withAnimation(Store.shared.motion ? YearLook.drawerAnimation : .easeOut(duration: 0.2)) { expanded = true }
    }

    /// Shrinks back into the card (or fades), then leaves the window.
    func close() {
        guard mounted, expanded else { return }
        advance?.cancel()
        quietResume?.cancel()
        pausedAt = nil
        holding = false
        let motion = Store.shared.motion
        withAnimation(motion ? YearLook.drawerClose : .easeOut(duration: 0.2)) {
            expanded = false
            pull = 0
        }
        Task {
            try? await Task.sleep(for: .seconds(motion ? 0.4 : 0.22))
            guard !expanded else { return }
            mounted = false
            model = nil
            origin = nil
            originYear = nil
            bubbles = nil
        }
    }

    // MARK: Pages

    func show(_ i: Int) {
        guard let model else { return }
        let i = min(max(i, 0), Self.pages - 1)
        let now = Date()
        paletteFrom = palette(now)
        resume()
        paletteChanged = now
        if i == 5 { bubbles = BubbleSim(model: model, still: !Store.shared.motion) }
        // The pages' own transitions carry their curves (see `StoryColumn`).
        withAnimation(.linear(duration: 0.32)) { page = i }
        pageStart = now
        schedule()
    }

    func next() { page == Self.pages - 1 ? close() : show(page + 1) }
    func back() { show(page - 1) }

    /// Holds everything but the music. `quiet`: the bars stay (a bubble grabbed, a pull).
    func pause(quiet: Bool) {
        quietResume?.cancel()
        if pausedAt == nil {
            pausedAt = Date()
            advance?.cancel()
        }
        if !quiet, !holding { withAnimation(.timingCurve(0.23, 1, 0.32, 1, duration: 0.2)) { holding = true } }
    }

    func resume() {
        quietResume?.cancel()
        if let at = pausedAt {
            let held = Date().timeIntervalSince(at)
            pageStart += held
            storyStart += held
            paletteChanged += held
            pausedAt = nil
            schedule()
        }
        if holding { withAnimation(.timingCurve(0.23, 1, 0.32, 1, duration: 0.2)) { holding = false } }
    }

    /// Goes on 1.2 s after a bubble is let go.
    func resumeSoon() {
        quietResume?.cancel()
        quietResume = Task {
            try? await Task.sleep(for: .seconds(1.2))
            if !Task.isCancelled { resume() }
        }
    }

    private func schedule() {
        advance?.cancel()
        guard page < Self.pages - 1, pausedAt == nil else { return }
        let left = Self.durations[page] - pageTime(Date())
        let at = page
        advance = Task {
            try? await Task.sleep(for: .seconds(max(left, 0)))
            if !Task.isCancelled, page == at, mounted { next() }
        }
    }

    /// The story's keys: ← and → change pages, Space pauses, Esc closes. True when used.
    func key(_ code: UInt16) -> Bool {
        guard mounted, expanded else { return false }
        switch code {
        case 123: keyboardUsed = true; back()
        case 124: keyboardUsed = true; next()
        case 49: paused ? resume() : pause(quiet: false)
        case 53: close()
        default: return false
        }
        return true
    }
}

// MARK: - Over the window

/// The story over the window: a dark scrim in the page's colours, and the story as a column
/// (the window's height less 64, at most 900, 9:19.5) with arrow buttons beside it. It grows out
/// of the History card and shrinks back into it.
struct YearStoryOverlay: View {
    private var store: Store { .shared }
    private var show: YearStoryShow { .shared }
    @State private var near = false
    @FocusState private var arrowFocus: Bool

    var body: some View {
        GeometryReader { geo in
            let area = geo.frame(in: .global)
            let h = max(min(geo.size.height - 64, 900), 200)
            let column = CGRect(x: (geo.size.width - h * 9 / 19.5) / 2, y: (geo.size.height - h) / 2, width: h * 9 / 19.5, height: h)
            let card = show.origin.map { $0.offsetBy(dx: -area.minX, dy: -area.minY) }
            let motion = store.motion
            let expanded = show.expanded
            let rect = expanded || card == nil || !motion ? column : card!
            let pulled = max(show.pull, 0)
            let fall = min(1, pulled / max(column.height, 1))
            if let model = show.model {
                TimelineView(.animation(paused: !show.mounted)) { context in
                    let palette = show.palette(context.date)
                    let still = !motion
                    ZStack {
                        // The scrim: the page's colours, dark; a click on it closes the story.
                        ZStack {
                            YearLook.ink.opacity(0.9)
                            Aurora(colors: palette, time: still ? nil : show.storyTime(context.date)).opacity(0.32)
                        }
                        .opacity(expanded ? 1 - 0.6 * fall : 0)
                        .contentShape(Rectangle())
                        .onTapGesture { show.close() }
                        .accessibilityHidden(true)

                        shell(model: model, rect: rect, card: card, column: column, palette: palette, date: context.date, still: still)

                        arrows(column: column)
                    }
                }
                .onContinuousHover { phase in
                    if case .active(let point) = phase {
                        let near = column.insetBy(dx: -110, dy: 0).contains(point)
                        if near != self.near { self.near = near }
                    } else if near { near = false }
                }
            }
        }
        .ignoresSafeArea()
        .onAppear { show.grow() }
        .accessibilityAddTraits(.isModal)
    }

    /// The story itself, at `rect`: the card's look at first, the story's once grown.
    private func shell(model: YearStoryModel, rect: CGRect, card: CGRect?, column: CGRect, palette: [Color], date: Date, still: Bool) -> some View {
        let expanded = show.expanded
        let pull = show.pull
        let down = pull > 0 ? pull : -24 * log1p(-pull / 24)
        let corner = expanded ? 24 + 4 * min(1, max(pull, 0) / 120) : (card.map { $0.height < 100 } == true ? YearSmallCardFace.corner : 20)
        return ZStack {
            YearLook.ink
            Aurora(colors: palette, time: still ? nil : show.storyTime(date)).opacity(0.7)
            Grain(amount: 0.17)
            // The vignette: darker at the foot and the top, so the words stay easy to read.
            ZStack {
                RadialGradient(colors: [YearLook.hex(0x0a0807).opacity(0.9), .clear], center: UnitPoint(x: 0.5, y: 1.15), startRadius: 0, endRadius: column.height * 0.55)
                RadialGradient(colors: [YearLook.hex(0x0a0807).opacity(0.6), .clear], center: UnitPoint(x: 0.5, y: -0.05), startRadius: 0, endRadius: column.height * 0.4)
            }
            .allowsHitTesting(false)
            // The card's face, fading as it grows (and back as it shrinks).
            if let card {
                Group {
                    if card.height < 100 {
                        YearSmallCardFace(model: model)
                    } else {
                        YearCardFace(model: model, hover: false, spot: nil, beam: nil, sheen: nil, auroraTime: nil)
                    }
                }
                    .frame(width: card.width, height: card.height)
                    .opacity(expanded ? 0 : 1)
                    .animation(expanded ? .easeOut(duration: 0.15) : .easeIn(duration: 0.2).delay(0.16), value: expanded)
                    .allowsHitTesting(false)
            }
            StoryColumn(model: model, size: column.size, date: date, still: still)
                .frame(width: column.width, height: column.height)
                .scaleEffect(expanded || still ? 1 : 0.96)
                .opacity(expanded ? 1 : 0)
                .animation(expanded ? .easeOut(duration: 0.25).delay(still ? 0 : 0.12) : .easeOut(duration: 0.12), value: expanded)
        }
        .frame(width: rect.width, height: rect.height)
        .clipShape(RoundedRectangle(cornerRadius: corner, style: .continuous))
        .shadow(color: .black.opacity(expanded ? 0.5 : 0), radius: 40, y: 20)
        .scaleEffect(1 - min(max(pull, 0), 400) / 2000)
        .offset(y: down)
        .position(x: rect.midX, y: rect.midY)
        .opacity(still && !expanded ? 0 : 1)
    }

    /// The 44 pt arrow buttons beside the column, shown on hover and with the keyboard.
    private func arrows(column: CGRect) -> some View {
        let shown = show.expanded && (near || show.keyboardUsed || arrowFocus) && show.pull == 0
        return ZStack {
            arrow("chevron.left", label: "Previous page", x: column.minX - 20 - 22, y: column.midY) { show.back() }
                .opacity(show.page == 0 ? 0.4 : 1)
            arrow("chevron.right", label: show.page == YearStoryShow.pages - 1 ? "Close" : "Next page",
                  x: column.maxX + 20 + 22, y: column.midY) { show.next() }
        }
        .opacity(shown ? 1 : 0)
        .animation(.timingCurve(0.23, 1, 0.32, 1, duration: 0.2), value: shown)
        .allowsHitTesting(shown)
    }

    private func arrow(_ icon: String, label: String, x: CGFloat, y: CGFloat, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: icon)
                .font(.system(size: 16, weight: .semibold))
                .foregroundStyle(YearLook.paper)
                .frame(width: 44, height: 44)
                .background(YearLook.paper.opacity(0.14), in: Circle())
                .overlay(Circle().strokeBorder(YearLook.paper.opacity(0.2), lineWidth: 1))
                .contentShape(Circle())
        }
        .buttonStyle(StoryPress())
        .focused($arrowFocus)
        .accessibilityLabel(label)
        .position(x: x, y: y)
    }
}

// MARK: - The column

/// The story's pages, its bars and top row, and what a click, a hold, and a pull do.
/// Laid out at the drawing's size (282 points wide) times `scale`.
private struct StoryColumn: View {
    private var store: Store { .shared }
    private var show: YearStoryShow { .shared }
    let model: YearStoryModel
    let size: CGSize
    let date: Date
    let still: Bool
    @State private var touch = Touch()

    /// The drawing's phone screen is 282 points wide.
    static let designWidth: CGFloat = 282

    var body: some View {
        let s = size.width / Self.designWidth
        let t = show.pageTime(date)
        ZStack(alignment: .topLeading) {
            StoryPage(index: show.page, model: model, t: t, scale: s, size: size, still: still, date: date)
                .frame(width: size.width, height: size.height)
                .id(show.page)
                .transition(still
                    ? AnyTransition.opacity.animation(.easeOut(duration: 0.2))
                    : AnyTransition.asymmetric(
                        insertion: .scale(scale: 1.03).combined(with: .opacity).animation(.timingCurve(0.23, 1, 0.32, 1, duration: 0.32)),
                        removal: .scale(scale: 0.98).combined(with: .opacity).animation(.easeOut(duration: 0.2))))
            bars(s: s, t: t)
            topRow(s: s)
        }
        .frame(width: size.width, height: size.height, alignment: .topLeading)
        .contentShape(Rectangle())
        .gesture(DragGesture(minimumDistance: 0).onChanged { changed($0, s: s) }.onEnded { ended($0, s: s) })
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Your \(String(model.year)) in music, page \(show.page + 1) of \(YearStoryShow.pages)")
        .accessibilityAction(named: "Next page") { show.next() }
        .accessibilityAction(named: "Previous page") { show.back() }
    }

    // MARK: The bars and the top row

    private func bars(s: CGFloat, t: Double) -> some View {
        HStack(spacing: 4 * s) {
            ForEach(0..<YearStoryShow.pages, id: \.self) { j in
                let fill = j < show.page ? 1 : j > show.page ? 0 : min(1, max(0, t / YearStoryShow.durations[j]))
                Capsule()
                    .fill(YearLook.paper.opacity(0.25))
                    .overlay(alignment: .leading) {
                        GeometryReader { g in Capsule().fill(YearLook.paper).frame(width: g.size.width * fill) }
                    }
                    .clipShape(Capsule())
                    .frame(height: max(3 * s, 2.5))
            }
        }
        .padding(.horizontal, 14 * s)
        .padding(.top, 14 * s)
        .opacity(show.holding ? 0 : 1)
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }

    private func topRow(s: CGFloat) -> some View {
        HStack {
            NowPlayingPill(model: model, page: show.page, scale: s, still: still, date: date)
            Spacer(minLength: 8)
            Button { show.close() } label: {
                ZStack {
                    ForEach([45.0, -45.0], id: \.self) { angle in
                        Capsule().fill(YearLook.paper).frame(width: 14 * s, height: 2 * s).rotationEffect(.degrees(angle))
                    }
                }
                .frame(width: 44 * s, height: 44 * s)
                .contentShape(Circle())
            }
            .buttonStyle(StoryPress())
            .accessibilityLabel("Close")
        }
        .frame(height: 44 * s)
        .padding(.leading, 12 * s)
        .padding(.trailing, 6 * s)
        .padding(.top, 24 * s)
        .opacity(show.holding ? 0 : 1)
    }

    // MARK: Clicks, holds, pulls, and bubbles

    /// One press on the story, from mouse down to mouse up.
    private final class Touch {
        var down = false
        var held = false
        var pulled = false
        var grabbed = false
        var samples: [(point: CGPoint, time: Date)] = []
        var hold: Task<Void, Never>?
    }

    private func changed(_ value: DragGesture.Value, s: CGFloat) {
        let now = Date()
        if !touch.down {
            touch.down = true
            touch.held = false
            touch.pulled = false
            touch.grabbed = false
            touch.samples = []
            let start = value.startLocation
            if show.page == 5, let bubbles = show.bubbles,
               bubbles.grab(CGPoint(x: start.x / s, y: start.y / s), at: now) {
                touch.grabbed = true
                show.pause(quiet: true)
            } else {
                touch.hold = Task { @MainActor in
                    try? await Task.sleep(for: .milliseconds(180))
                    guard !Task.isCancelled, touch.down, !touch.pulled else { return }
                    touch.held = true
                    show.pause(quiet: false)
                }
            }
        }
        touch.samples.append((value.location, now))
        if touch.samples.count > 8 { touch.samples.removeFirst() }
        if touch.grabbed {
            show.bubbles?.drag(to: CGPoint(x: value.location.x / s, y: value.location.y / s), at: now)
            return
        }
        let dx = value.translation.width, dy = value.translation.height
        if !touch.pulled, !touch.held, dy > 10, dy > 1.2 * abs(dx) {
            touch.pulled = true
            touch.hold?.cancel()
            show.pause(quiet: true)
        }
        if touch.pulled { show.pull = dy }
    }

    private func ended(_ value: DragGesture.Value, s: CGFloat) {
        touch.hold?.cancel()
        touch.down = false
        let now = Date()
        // The speed over the last 80 ms, none if the pointer rested over 50 ms (points per ms).
        let recent = touch.samples.filter { now.timeIntervalSince($0.time) < 0.08 }
        var speed = CGVector.zero
        if recent.count > 1, let last = touch.samples.last, now.timeIntervalSince(last.time) < 0.05 {
            let a = recent[0], b = recent[recent.count - 1]
            let ms = max(1, b.time.timeIntervalSince(a.time) * 1000)
            speed = CGVector(dx: (b.point.x - a.point.x) / ms, dy: (b.point.y - a.point.y) / ms)
        }
        if touch.grabbed {
            show.bubbles?.release(CGVector(dx: speed.dx / s, dy: speed.dy / s), at: now)
            show.resumeSoon()
            return
        }
        if touch.pulled {
            if value.translation.height > 0.22 * size.height || speed.dy > 0.5 {
                show.close()
            } else {
                withAnimation(store.motion ? .timingCurve(0.34, 1.3, 0.64, 1, duration: 0.35) : nil) { show.pull = 0 }
                show.resume()
            }
            return
        }
        if touch.held {
            show.resume()
            return
        }
        // A click: the left third goes back, the rest goes on (on the last page: closes). The
        // top row and the last page's buttons are never story clicks.
        let p = value.location
        guard hypot(value.translation.width, value.translation.height) < 8, p.y > 68 * s,
              !(show.page == YearStoryShow.pages - 1 && p.y > size.height - 84 * s) else { return }
        if p.x < size.width / 3 { show.back() } else { show.next() }
    }
}

/// The song that plays, in a pill: its cover turns, and the pill's width springs when the song
/// changes. While nothing plays, the year's top songs in turn.
private struct NowPlayingPill: View {
    private var store: Store { .shared }
    let model: YearStoryModel
    let page: Int
    let scale: CGFloat
    let still: Bool
    let date: Date

    var body: some View {
        let s = scale
        let song = shown
        let key = "\(song.title)|\(song.artist)"
        HStack(spacing: 7 * s) {
            Artwork(path: song.artwork, seed: song.title + song.artist, size: 96)
                .frame(width: 24 * s, height: 24 * s)
                .clipShape(Circle())
                .rotationEffect(.degrees(still ? 0 : (YearStoryShow.shared.storyTime(date) / 6).truncatingRemainder(dividingBy: 1) * 360))
            HStack(spacing: 4 * s) {
                Text(Self.cut(song.title, 22)).font(YearLook.text(11 * s, .semibold)).foregroundStyle(YearLook.paper)
                Text(Self.cut(song.artist, 14)).font(YearLook.text(11 * s)).foregroundStyle(YearLook.paper.opacity(0.65))
            }
            .lineLimit(1)
            .fixedSize()
            .id(key)
            .transition(still ? AnyTransition.opacity : AnyTransition.asymmetric(insertion: .opacity.combined(with: .offset(y: 6 * s)), removal: .opacity))
        }
        .padding(.leading, 3 * s)
        .padding(.trailing, 10 * s)
        .frame(height: 30 * s)
        .background(YearLook.ink.opacity(0.55), in: Capsule())
        .overlay(Capsule().strokeBorder(YearLook.paper.opacity(0.14), lineWidth: 1))
        .clipShape(Capsule())
        .animation(still ? .easeOut(duration: 0.2) : .timingCurve(0.34, 1.3, 0.64, 1, duration: 0.4), value: key)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("Playing \(song.title) by \(song.artist)")
    }

    private var shown: (title: String, artist: String, artwork: String?) {
        if let current = store.current, store.playback?.hasSong == true { return (current.title, current.artist, current.artwork) }
        guard !model.topSongs.isEmpty else { return ("", "", nil) }
        let song = model.topSongs[min(YearStoryShow.songAt[page], model.topSongs.count - 1)]
        return (song.title, song.artist, song.artwork)
    }

    static func cut(_ text: String, _ most: Int) -> String {
        text.count > most ? String(text.prefix(most - 1)) + "…" : text
    }
}
