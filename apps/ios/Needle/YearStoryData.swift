import Photos
import SwiftUI
import UIKit

/// One year of listening, as the year story draws it (YEAR-STORY.md). Made from the core's
/// `year_story`; the demo and worst-case years are the drawing's (design/year-story.html).
struct StoryData: Equatable {
    /// A picture: a file the library has, or the made-up cover of `seed` when there is none.
    struct Picture: Equatable, Hashable {
        var path: String?
        var seed: String
    }
    struct Artist: Equatable {
        var name: String
        var seconds: Double
        var plays: Int
        var image: Picture
    }
    struct Song: Equatable {
        var id: String
        var title: String
        var artist: String
        var plays: Int
        var artwork: Picture
    }
    struct Genre: Equatable {
        var name: String
        /// Share of the year's listening time, 0...1.
        var share: Double
    }

    var year: Int
    var seconds: Double
    var plays: Int
    var newSongs: Int
    /// One value a day the story counts (1 January to 30 November: 334 or 335), 0...1 of the
    /// busiest day.
    var days: [Double]
    var daysWithMusic: Int
    /// One a month the story counts (January to November), in seconds.
    var months: [Double]
    /// 0 is January.
    var topMonth: Int
    var artist: Artist?
    var songs: [Song]
    /// The year's 50 most played songs, for Play top 50 and the music under the story.
    var topSongIds: [String] = []
    var genres: [Genre]
    var soundLine: String
    var soundAccent: String
    var soundFoot: String
    var covers: [Picture]
    /// Seven sets of three colours, one set a page.
    var palettes: [[Color]]
    /// Made-up data (the drawing's): the pill shows the top songs in turn when nothing plays.
    var demo = false

    var hours: Int { seconds > 0 ? max(1, Int((seconds / 3600).rounded())) : 0 }
    /// "412 hours", "1 hour".
    var hoursLine: String { Self.hours(hours) }
    static func hours(_ n: Int) -> String { n == 1 ? "1 hour" : "\(n.formatted()) hours" }
    /// The days the story counts ("Music on 300 of 334 days").
    var daysCounted: Int { days.count }

    /// Every picture the story and the share picture draw.
    var pictures: [(Picture, Int)] {
        var all = covers.map { ($0, 240) }
        all += songs.map { ($0.artwork, 160) }
        if let artist { all.append((artist.image, 500)) }
        return all
    }

    /// The colours of page `index` (the core gives seven; the last ones repeat if fewer).
    func palette(_ index: Int) -> [Color] {
        guard !palettes.isEmpty else { return Self.demoPalettes[index % 7] }
        return palettes[min(index, palettes.count - 1)]
    }
}

// MARK: - Loading

extension StoryData {
    /// The year's story, from the core's `year_story`. Test builds: `-year-demo` shows the
    /// drawing's demo year instead, and `-year-worst` its worst case.
    static func load(year: Int32, store: Store) async -> StoryData? {
        #if DEBUG
        let args = CommandLine.arguments
        if args.contains("-year-demo") || args.contains("-year-worst") {
            var story = args.contains("-year-worst") ? worst : demo
            story.year = Int(year)
            return story
        }
        #endif
        guard let story = await store.load({ try $0.yearStory(year: year) }) else { return nil }
        return StoryData(story)
    }

    init(_ s: YearStory) {
        let songs = s.topSongs.map { song in
            Song(id: song.id, title: song.title, artist: song.artist, plays: Int(song.plays),
                 artwork: Picture(path: song.artwork, seed: song.title + song.artist))
        }
        self.init(
            year: Int(s.year), seconds: s.seconds, plays: Int(s.plays), newSongs: Int(s.newSongs),
            days: s.days.map { Double($0) }, daysWithMusic: Int(s.daysWithMusic), months: s.months, topMonth: Int(s.topMonth),
            artist: s.topArtist.map { Artist(name: $0.name, seconds: $0.seconds, plays: Int($0.plays), image: Picture(path: $0.image, seed: $0.name)) },
            songs: songs, topSongIds: s.topSongIds, genres: s.genres.map { Genre(name: $0.name, share: Double($0.share)) },
            soundLine: s.soundLine, soundAccent: s.soundAccent, soundFoot: s.soundFoot,
            covers: s.covers.isEmpty ? songs.map(\.artwork) : s.covers.map { Picture(path: $0, seed: $0) },
            palettes: s.palettes.map { $0.colors.map(Self.hex) }.filter { $0.count == 3 })
    }

    /// The covers and photos, read before the story opens, so nothing pops in while it plays
    /// and the share picture has them.
    static func images(for story: StoryData) async -> [String: UIImage] {
        var found: [String: UIImage] = [:]
        for (picture, size) in story.pictures {
            guard let path = picture.path, found[path] == nil else { continue }
            if let image = await Covers.load(path, size: size, square: true) { found[path] = image }
        }
        return found
    }
}

// MARK: - The drawing's data

extension StoryData {
    static let ink = Color(red: 0x0f / 255, green: 0x0d / 255, blue: 0x0c / 255)
    static let paper = Color(red: 0xf3 / 255, green: 0xf1 / 255, blue: 0xee / 255)
    static let amber = Color(red: 0xe2 / 255, green: 0xb4 / 255, blue: 0x6c / 255)

    static func hex(_ value: UInt32) -> Color {
        Color(red: Double((value >> 16) & 0xff) / 255, green: Double((value >> 8) & 0xff) / 255, blue: Double(value & 0xff) / 255)
    }

    static let demoPalettes: [[Color]] = [
        [0xc4512f, 0x1f6f6a, 0xe2b46c], [0xe2b46c, 0xc4512f, 0x3a1f14], [0x2a8c88, 0x1d3b5a, 0xe2b46c],
        [0x4f7d6b, 0x22313a, 0xc9a27a], [0xc43d4b, 0x2a1420, 0xe08a3a], [0x3d5a9e, 0xb0466a, 0x141018],
        [0xe2b46c, 0x1f6f6a, 0xc4512f],
    ].map { $0.map(hex) }

    private static let seeds = ["harbor", "crossing", "quarry", "bloom", "glass"]

    static var demo: StoryData {
        let monthShares: [Double] = [22, 30, 26, 35, 41, 38, 47, 100, 58, 44, 37]
        let songs: [(String, String, Int)] = [("Harbor Lights", "Mara Quinn", 96), ("Last Crossing", "Oda Lind", 88),
                                              ("Neon Quarry", "The Long Halls", 71), ("Static Bloom", "Vela Park", 64),
                                              ("Glasshouse", "Mara Quinn", 59)]
        let genres: [(String, Double)] = [("Hardcore", 31), ("Dream pop", 18), ("Jazz", 12), ("Ambient", 9), ("Folk", 6), ("Breakcore", 5)]
        let days = demoDays()
        return StoryData(
            year: 2026, seconds: 412 * 3600, plays: 3218, newSongs: 846, days: days, daysWithMusic: days.filter { $0 > 0 }.count,
            months: monthShares.map { $0 / 100 * 54 * 3600 }, topMonth: 7,
            artist: Artist(name: "Mara Quinn", seconds: 41 * 3600, plays: 612, image: Picture(path: nil, seed: "Mara Quinn artist")),
            songs: songs.enumerated().map { i, s in Song(id: "demo-\(i)", title: s.0, artist: s.1, plays: s.2, artwork: Picture(path: nil, seed: seeds[i])) },
            genres: genres.map { Genre(name: $0.0, share: $0.1 / 100) },
            soundLine: "Mostly hardcore, mostly after 11 pm.", soundAccent: "hardcore", soundFoot: "Your busiest hour was 1 am.",
            covers: seeds.map { Picture(path: nil, seed: $0) }, palettes: demoPalettes, demo: true)
    }

    /// The drawing's worst case: a 60-letter artist, a 70-letter song, 1 hour, 1 song, 1 genre,
    /// no new songs, one day of music.
    static var worst: StoryData {
        let name = "Orquesta Sinfónica Nacional de Radio y Televisión Española"
        var days = [Double](repeating: 0, count: 334)
        days[30] = 1
        var months = [Double](repeating: 0, count: 11)
        months[0] = 3600
        return StoryData(
            year: 2026, seconds: 3600, plays: 3, newSongs: 0, days: days, daysWithMusic: 1, months: months, topMonth: 0,
            artist: Artist(name: name, seconds: 3600, plays: 3, image: Picture(path: nil, seed: name)),
            songs: [Song(id: "worst-0", title: "Piano Concerto No. 2 in C minor, Op. 18: II. Adagio sostenuto", artist: name, plays: 3,
                         artwork: Picture(path: nil, seed: "worst"))],
            genres: [Genre(name: "Classical", share: 1)],
            soundLine: "All classical.", soundAccent: "classical", soundFoot: "You listened on one day.",
            covers: [Picture(path: nil, seed: "worst")], palettes: demoPalettes, demo: true)
    }

    /// The drawing's made-up days to 30 November: music on most days, more in August.
    private static func demoDays() -> [Double] {
        var s: Int64 = 7
        func r() -> Double {
            s = (s * 16807) % 2147483647
            return Double(s) / 2147483647
        }
        return (0..<334).map { d in
            guard r() < 0.93 else { return 0 }
            var v = 0.25 + 0.75 * r()
            if d >= 212 && d < 243 { v = min(1, v + 0.35) }
            return v
        }
    }
}

// MARK: - The actions (the card's menu and the last page)

@MainActor
enum YearActions {
    /// The year's 50 most played songs, from the start.
    static func playTop(_ story: StoryData, store: Store) {
        let ids = story.topSongIds
        store.playIDs { _ in ids }
    }

    /// The story's music: the year's top songs, only when nothing plays now.
    static func startStoryMusic(_ story: StoryData, store: Store) {
        let ids = story.topSongIds
        guard !store.isPlaying, !ids.isEmpty else { return }
        store.playIDs { _ in ids }
    }

    static func makePlaylist(_ year: Int32, store: Store) {
        Task {
            if await store.ask({ try $0.saveYearPlaylist(year: year) }) != nil {
                store.message = "Saved “Top songs of \(String(year))”"
                store.libraryChanged()
            }
        }
    }

    /// The 1080 x 1920 share picture as a PNG file: the core's (`year_story_picture`), so every
    /// app shares the same one; drawn here from the last page's card when the core has none.
    static func picture(_ story: StoryData, images: [String: UIImage], store: Store) async -> URL? {
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("Needle \(story.year) in music.png")
        if !story.demo, let written = await store.load({ try $0.yearStoryPicture(year: Int32(story.year), path: url.path) }) {
            return URL(fileURLWithPath: written)
        }
        return render(story, images: images, to: url)
    }

    private static func render(_ story: StoryData, images: [String: UIImage], to url: URL) -> URL? {
        let renderer = ImageRenderer(content: SharePicture(story: story, images: images)
            .frame(width: 270, height: 480)
            .environment(\.colorScheme, .dark))
        renderer.scale = 4
        guard let data = renderer.uiImage?.pngData() else { return nil }
        do {
            try data.write(to: url, options: .atomic)
            return url
        } catch {
            return nil
        }
    }

    /// The system share sheet with the year's picture, over the story.
    static func share(_ story: StoryData, images: [String: UIImage], made: URL?, store: Store) {
        Task {
            var file = made
            if file == nil { file = await picture(story, images: images, store: store) }
            guard let url = file else { store.message = "Could not make the picture"; return }
            let scenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
            let scene = scenes.first { $0.activationState == .foregroundActive } ?? scenes.first
            guard var top = scene?.keyWindow?.rootViewController else { return }
            while let next = top.presentedViewController { top = next }
            let sheet = UIActivityViewController(activityItems: [url], applicationActivities: nil)
            if let popover = sheet.popoverPresentationController {
                popover.sourceView = top.view
                popover.sourceRect = CGRect(x: top.view.bounds.midX, y: top.view.bounds.maxY - 90, width: 1, height: 1)
            }
            top.present(sheet, animated: true)
        }
    }

    /// Saves the year's picture to Photos (asking first, the first time).
    static func savePicture(_ story: StoryData, images: [String: UIImage], made: URL?, store: Store) {
        Task {
            var file = made
            if file == nil { file = await picture(story, images: images, store: store) }
            guard let url = file else { store.message = "Could not make the picture"; return }
            let status = await PHPhotoLibrary.requestAuthorization(for: .addOnly)
            guard status == .authorized || status == .limited else {
                store.message = "Needle may not add pictures. Allow it in Settings › Needle › Photos."
                return
            }
            do {
                try await PHPhotoLibrary.shared().performChanges {
                    _ = PHAssetCreationRequest.creationRequestForAssetFromImage(atFileURL: url)
                }
                store.message = "Saved to Photos"
            } catch {
                store.message = "Could not save the picture"
            }
        }
    }
}
