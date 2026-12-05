import AppKit
import SwiftUI
import UniformTypeIdentifiers

/// One year of listening, as the year story tells it (YEAR-STORY.md): the core's `year_story`,
/// in the shapes the views draw. Test builds can show the drawing's made-up year instead
/// (`--year-demo`, and its worst case with `--year-worst`).
struct YearStoryModel: Equatable, Sendable {
    struct Artist: Equatable, Sendable {
        var name: String
        var seconds: Double
        var plays: Int
        var image: String?
    }

    struct Song: Equatable, Sendable {
        var id: String
        var title: String
        var artist: String
        var plays: Int
        var artwork: String?
    }

    struct Genre: Equatable, Sendable {
        var name: String
        var share: Double
    }

    var year: Int
    var seconds: Double
    var plays: Int
    var newSongs: Int
    /// One per day of the year, 0 to 1, against the busiest day.
    var days: [Double]
    var daysWithMusic: Int
    /// 12 entries, seconds.
    var months: [Double]
    var topMonth: Int
    var topArtist: Artist?
    /// Up to 5, most played first.
    var topSongs: [Song]
    /// Up to 6, share of the listening time, most first.
    var genres: [Genre]
    var soundLine: String
    /// The word in `soundLine` drawn in amber.
    var soundAccent: String
    var soundFoot: String
    /// Up to 12 covers of the year's most played albums.
    var covers: [String?]
    /// 7 entries, one per page: three colours each.
    var palettes: [[Color]]
    /// Made up (the drawing's year, for tests): its songs are never played.
    var madeUp = false

    var hours: Int { Self.wholeHours(seconds) }

    /// Hours, rounded; at least 1 when there was any music.
    static func wholeHours(_ seconds: Double) -> Int { max(Int((seconds / 3600).rounded()), seconds > 0 ? 1 : 0) }

    /// "412 hours" or "1 hour".
    static func hoursWord(_ n: Int) -> String { n == 1 ? "1 hour" : "\(n.formatted()) hours" }

    var monthHours: Int {
        let s = months.indices.contains(topMonth) ? months[topMonth] : 0
        return max(Int((s / 3600).rounded()), s > 0 ? 1 : 0)
    }

    /// The cover at `i`, going round the year's covers; a seed when there is no picture.
    func cover(_ i: Int) -> (path: String?, seed: String) {
        guard !covers.isEmpty else { return (nil, "\(year)-\(i)") }
        let k = ((i % covers.count) + covers.count) % covers.count
        return (covers[k], "\(year)-cover-\(k)")
    }

    func palette(_ page: Int) -> [Color] {
        palettes.indices.contains(page) && palettes[page].count == 3 ? palettes[page] : YearLook.defaultPalette
    }
}

/// The story's fixed colours and fonts (YEAR-STORY.md › Looks).
enum YearLook {
    static let amber = Color(red: 226 / 255, green: 180 / 255, blue: 108 / 255)
    static let ink = Color(red: 15 / 255, green: 13 / 255, blue: 12 / 255)
    static let paper = Color(red: 243 / 255, green: 241 / 255, blue: 238 / 255)
    static let defaultPalette = [hex(0xc4512f), hex(0x1f6f6a), hex(0xe2b46c)]

    static func hex(_ v: UInt32) -> Color {
        Color(.sRGB, red: Double(v >> 16 & 0xFF) / 255, green: Double(v >> 8 & 0xFF) / 255, blue: Double(v & 0xFF) / 255)
    }

    /// Bricolage Grotesque 800, for titles and numbers.
    static func display(_ size: CGFloat) -> Font { .custom("Bricolage Grotesque", size: size).weight(.heavy) }

    /// Inter, for text.
    static func text(_ size: CGFloat, _ weight: Font.Weight = .medium) -> Font { .custom("Inter", size: size).weight(weight) }

    /// The drawing's `cubic-bezier(.23,1,.32,1)`.
    static let out = UnitCurve.bezier(startControlPoint: UnitPoint(x: 0.23, y: 1), endControlPoint: UnitPoint(x: 0.32, y: 1))
    /// `cubic-bezier(.32,.72,0,1)`: the story growing out of the card, and back.
    static let drawer = UnitCurve.bezier(startControlPoint: UnitPoint(x: 0.32, y: 0.72), endControlPoint: UnitPoint(x: 0, y: 1))
    static var drawerAnimation: Animation { .timingCurve(0.32, 0.72, 0, 1, duration: 0.45) }
    static var drawerClose: Animation { .timingCurve(0.32, 0.72, 0, 1, duration: 0.38) }
}

// MARK: - Loading

extension YearStoryModel {
    /// The year's story, or nil when the year has no listening.
    static func load(year: Int, store: Store) async -> YearStoryModel? {
        #if DEBUG
        let arguments = CommandLine.arguments
        if arguments.contains("--year-demo") || arguments.contains("--year-worst") {
            var model = arguments.contains("--year-worst") ? worst : demo
            model.year = year
            return model
        }
        #endif
        let y = Int32(year)
        guard let story = await store.load({ try $0.yearStory(year: y) }), story.plays > 0 else { return nil }
        return YearStoryModel(story)
    }

    init(_ s: YearStory) {
        year = Int(s.year)
        seconds = s.seconds
        plays = Int(s.plays)
        newSongs = Int(s.newSongs)
        days = s.days.map(Double.init)
        daysWithMusic = Int(s.daysWithMusic)
        months = s.months
        topMonth = Int(s.topMonth)
        topArtist = s.topArtist.map { Artist(name: $0.name, seconds: $0.seconds, plays: Int($0.plays), image: $0.image) }
        topSongs = s.topSongs.map { Song(id: $0.id, title: $0.title, artist: $0.artist, plays: Int($0.plays), artwork: $0.artwork) }
        genres = s.genres.map { Genre(name: $0.name, share: Double($0.share)) }
        soundLine = s.soundLine
        soundAccent = s.soundAccent
        soundFoot = s.soundFoot
        covers = s.covers.map { Optional($0) }
        palettes = s.palettes.map { $0.colors.map(YearLook.hex) }
    }

    /// The drawing's "Demo data".
    static let demo: YearStoryModel = {
        var days: [Double] = []
        var s: UInt64 = 7
        func r() -> Double { s = (s * 16807) % 2_147_483_647; return Double(s) / 2_147_483_647 }
        for d in 0..<365 {
            var v = 0.0
            if r() < 0.93 { v = 0.25 + 0.75 * r(); if (212..<243).contains(d) { v = min(1, v + 0.35) } }
            days.append(v)
        }
        let monthHours: [Double] = [22, 30, 26, 35, 41, 38, 47, 100, 58, 44, 37, 52].map { $0 * 0.54 }
        let songs = [("Harbor Lights", "Mara Quinn", 96), ("Last Crossing", "Oda Lind", 88), ("Neon Quarry", "The Long Halls", 71),
                     ("Static Bloom", "Vela Park", 64), ("Glasshouse", "Mara Quinn", 59)]
        return YearStoryModel(
            year: 2026, seconds: 412 * 3600, plays: 3218, newSongs: 846, days: days,
            daysWithMusic: days.filter { $0 > 0 }.count,
            months: monthHours.map { $0 * 3600 }, topMonth: 7,
            topArtist: Artist(name: "Mara Quinn", seconds: 41 * 3600, plays: 612, image: nil),
            topSongs: songs.enumerated().map { i, s in Song(id: "demo-\(i)", title: s.0, artist: s.1, plays: s.2, artwork: nil) },
            genres: [("Hardcore", 31), ("Dream pop", 18), ("Jazz", 12), ("Ambient", 9), ("Folk", 6), ("Breakcore", 5)]
                .map { Genre(name: $0.0, share: Double($0.1) / 100) },
            soundLine: "Mostly hardcore, mostly after 11 pm.", soundAccent: "hardcore",
            soundFoot: "Your busiest hour was 1 am.",
            covers: Array(repeating: nil, count: 5),
            palettes: [[0xc4512f, 0x1f6f6a, 0xe2b46c], [0xe2b46c, 0xc4512f, 0x3a1f14], [0x2a8c88, 0x1d3b5a, 0xe2b46c],
                       [0x4f7d6b, 0x22313a, 0xc9a27a], [0xc43d4b, 0x2a1420, 0xe08a3a], [0x3d5a9e, 0xb0466a, 0x141018],
                       [0xe2b46c, 0x1f6f6a, 0xc4512f]].map { (page: [UInt32]) in page.map(YearLook.hex) },
            madeUp: true)
    }()

    /// The drawing's "Worst case".
    static let worst: YearStoryModel = {
        var model = demo
        let name = "Orquesta Sinfónica Nacional de Radio y Televisión Española"
        model.seconds = 3600
        model.plays = 3
        model.newSongs = 0
        model.days = (0..<365).map { $0 == 30 ? 1 : 0 }
        model.daysWithMusic = 1
        model.months = [3600] + Array(repeating: 0, count: 11)
        model.topMonth = 0
        model.topArtist = Artist(name: name, seconds: 3600, plays: 3, image: nil)
        model.topSongs = [Song(id: "worst-0", title: "Piano Concerto No. 2 in C minor, Op. 18: II. Adagio sostenuto",
                               artist: name, plays: 3, artwork: nil)]
        model.genres = [Genre(name: "Classical", share: 1)]
        model.soundLine = "All classical."
        model.soundAccent = "classical"
        model.soundFoot = "You listened on one day."
        model.covers = [nil]
        return model
    }()
}

// MARK: - What the card's menu and the last page do

@MainActor
enum YearStoryActions {
    /// Plays the year's top 50 songs. (The new `year_story` has only the top 5: the old
    /// `year_in_review` still lists the 50.)
    static func playTop50(year: Int, store: Store) {
        let y = Int32(year)
        Task {
            guard let review = await store.ask({ try $0.yearInReview(year: y) }) else { return }
            let ids = review.topSongs.prefix(50).map(\.song.id)
            guard !ids.isEmpty else { store.notify("No songs played in \(String(year)) yet."); return }
            let reason = "One of your top songs of \(String(year))"
            store.run { _ = try $0.playSongs(ids: Array(ids), start: 0, reason: reason) }
        }
    }

    static func makePlaylist(year: Int, store: Store) {
        let y = Int32(year)
        Task {
            if await store.ask({ try $0.saveYearPlaylist(year: y) }) != nil {
                store.notify("Saved \"Top songs of \(String(year))\".")
                store.libraryChanged()
            }
        }
    }

    /// The year's top songs under the story, only when nothing plays.
    static func playUnderStory(_ model: YearStoryModel, store: Store) {
        guard !model.madeUp, !store.isPlaying, !model.topSongs.isEmpty else { return }
        let ids = model.topSongs.map(\.id)
        let reason = "One of your top songs of \(String(model.year))"
        store.run { _ = try $0.playSongs(ids: ids, start: 0, reason: reason) }
    }

    /// The 1080 x 1920 share picture, written to a file in the temporary folder: the core's
    /// (`year_story_picture`), so every app shares the same picture.
    static func picture(_ model: YearStoryModel, store: Store) async -> URL? {
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("Your \(model.year) in music.png")
        if !model.madeUp {
            let (y, path) = (Int32(model.year), url.path)
            if await store.load({ try $0.yearStoryPicture(year: y, path: path) }) != nil { return url }
        }
        // While the core cannot make it (and for the made-up test year): the card the story
        // shows, at the picture's size.
        let images = await YearSharePicture.images(for: model)
        let renderer = ImageRenderer(content: YearSharePicture(model: model, images: images)
            .frame(width: 1080, height: 1920)
            .environment(\.colorScheme, .dark))
        renderer.scale = 1
        guard let image = renderer.nsImage, let tiff = image.tiffRepresentation,
              let png = NSBitmapImageRep(data: tiff)?.representation(using: .png, properties: [:]) else {
            store.fail("Could not make the picture.")
            return nil
        }
        do {
            try png.write(to: url)
            return url
        } catch {
            store.fail("Could not make the picture: \(error.localizedDescription)")
            return nil
        }
    }

    /// Save picture: a file dialog, in Pictures at first.
    static func savePicture(_ model: YearStoryModel, store: Store) {
        Task {
            guard let made = await picture(model, store: store) else { return }
            let panel = NSSavePanel()
            panel.allowedContentTypes = [.png]
            panel.nameFieldStringValue = "Your \(model.year) in music.png"
            panel.directoryURL = FileManager.default.urls(for: .picturesDirectory, in: .userDomainMask).first
            panel.canCreateDirectories = true
            let window = NSApp.keyWindow ?? NSApp.mainWindow
            let done: (NSApplication.ModalResponse) -> Void = { answer in
                guard answer == .OK, let to = panel.url else { return }
                do {
                    if FileManager.default.fileExists(atPath: to.path) { try FileManager.default.removeItem(at: to) }
                    try FileManager.default.copyItem(at: made, to: to)
                    store.notify("Saved the picture.")
                } catch {
                    store.fail("Could not save the picture: \(error.localizedDescription)")
                }
            }
            if let window { panel.beginSheetModal(for: window, completionHandler: done) } else { done(panel.runModal()) }
        }
    }

    /// Share: the system's share menu with the picture, under the button.
    static func share(_ model: YearStoryModel, store: Store, from anchor: NSRect) {
        Task {
            guard let made = await picture(model, store: store),
                  let view = (NSApp.keyWindow ?? NSApp.mainWindow)?.contentView else { return }
            let picker = NSSharingServicePicker(items: [made])
            // `anchor` is in the window's coordinates, from the top (SwiftUI's).
            let rect = NSRect(x: anchor.minX, y: view.isFlipped ? anchor.minY : view.bounds.height - anchor.maxY,
                              width: anchor.width, height: anchor.height)
            picker.show(relativeTo: rect, of: view, preferredEdge: .minY)
        }
    }
}
