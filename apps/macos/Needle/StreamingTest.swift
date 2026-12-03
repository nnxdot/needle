#if DEBUG
import AppKit
import SwiftUI

/// Test builds only: `--test-plugin-link <url>` adds the made-up catalogue plugin from a local
/// fake server (apps/ios/TestServer/server.py, 127.0.0.1 only), turns it on, adds one of its
/// songs to the library (so the library's pages show), then `--test-tour "search:harbour|album:nf
/// |artist:vlc|play"` shows each step for 8 s and writes the main window's number to
/// `--test-shots <folder>/step-N.txt`, for a picture of that window alone. No click, no key.
@MainActor
enum StreamingTest {
    static func startIfAsked() {
        let args = CommandLine.arguments
        func value(_ key: String) -> String? {
            args.firstIndex(of: key).flatMap { args.indices.contains($0 + 1) ? args[$0 + 1] : nil }
        }
        guard let link = value("--test-plugin-link") else { return }
        let tour = (value("--test-tour") ?? "").split(separator: "|").map(String.init)
        let shots = value("--test-shots")
        let store = Store.shared
        if let id = value("--test-plugin-id") { activePlugin = id }
        Task {
            let core = store.core
            if !store.plugins.contains(where: { $0.id == activePlugin }) {
                if let offer = await store.load({ try $0.lookAtPluginLink(link: link) }) {
                    _ = await store.load { try $0.installPluginOffer(token: offer.token) }
                }
            }
            core.setPluginEnabled(id: activePlugin, on: true)
            // A look at the screens (`--test-look`): each step, then the main window's number
            // (and the mini player's) in `step-N.txt` for a picture of that window alone, 4 s
            // after it; `wait:<s>` only waits. `--test-float` keeps the window above the others
            // without taking the focus.
            if args.contains("--test-look") {
                await store.reloadPluginsUntilChanged()
                for _ in 0..<40 where !Streaming.shared.sources.contains(where: { $0.id == activePlugin }) {
                    try? await Task.sleep(for: .milliseconds(250))
                    await Streaming.shared.readSources()
                }
                for (i, step) in tour.enumerated() {
                    // Every window of the test copy (the sign-in window and Settings too).
                    if args.contains("--test-float") { for w in NSApp.windows where w.isVisible { w.level = .floating } }
                    if step.hasPrefix("wait:") {
                        try? await Task.sleep(for: .seconds(Double(step.dropFirst(5)) ?? 1))
                        continue
                    }
                    // A step ending in "!" is pictured at once (0.4 s): what shows before a
                    // video's first live frame.
                    let quick = step.hasSuffix("!")
                    await run(quick ? String(step.dropLast()) : step)
                    try? await Task.sleep(for: .seconds(quick ? 0.4 : 4))
                    let show = VideoShow.shared
                    core.logInfo(message: "Streaming test: \(i + 1) \(step) shown; route \(store.route); big \(store.big); full \(store.immersive); video look \(show.stageOn); live \(show.live); pair \(show.hasPair); format \(store.playingFormat ?? "-"); lyrics \(store.lyrics.map { "\($0.lines.count) lines" } ?? "none"); still \(show.playback?.otherVersion?.still ?? "-"); under \(show.underName)")
                    // Every window of this test copy on the screen: the main one, the mini player,
                    // the sign-in window, Settings, a sheet.
                    let numbers = NSApp.windows.filter { $0.isVisible && $0.frame.width > 80 }.map { w -> String in
                        let id = w.identifier?.rawValue ?? ""
                        let kind = id.hasPrefix("main") ? "main" : id.hasPrefix("mini") ? "mini" : id == "sign-in" ? "signin"
                            : w.isSheet ? "sheet" : id.contains("Settings") || w.title.contains("Settings") || id.contains("settings") ? "settings" : "w\(w.windowNumber)"
                        return "\(kind) \(w.windowNumber)"
                    }
                    if let shots { try? numbers.joined(separator: "\n").write(toFile: "\(shots)/step-\(i + 1).txt", atomically: true, encoding: .utf8) }
                    try? await Task.sleep(for: .seconds(2))
                }
                if let shots { try? "done".write(toFile: "\(shots)/done.txt", atomically: true, encoding: .utf8) }
                return
            }
            // The owner's case (`--test-empty-library`): an empty library, and the app left to
            // find the source by itself, as the switch in Settings does (`Services.swift`).
            if args.contains("--test-empty-library") {
                Task { await store.reloadPluginsUntilChanged() }
                core.logInfo(message: "Streaming test: plugin on; sources now \(Streaming.shared.sources.map(\.id))")
                for (i, step) in tour.enumerated() {
                    await run(step)
                    try? await Task.sleep(for: .seconds(8))
                    core.logInfo(message: "Streaming test: \(step) shown; sources \(Streaming.shared.sources.map(\.id)); searching \(Streaming.shared.searching.map(\.id)); home shelves \(Streaming.shared.home.count); route \(store.route)")
                    if let shots { try? "\(i)".write(toFile: "\(shots)/step-\(i + 1).txt", atomically: true, encoding: .utf8) }
                }
                if let shots { try? "done".write(toFile: "\(shots)/done.txt", atomically: true, encoding: .utf8) }
                return
            }
            try? await Task.sleep(for: .seconds(2))
            store.reloadPlugins()
            Streaming.shared.refresh()
            try? await Task.sleep(for: .seconds(1))
            if let group = await Streaming.shared.searchOne("fog", source: plugin), let first = group.songs.first {
                _ = await store.load { try $0.catalogueAddToLibrary(songs: [first]) }
                store.libraryChanged()
            }
            // A second album, whole, so the Songs page has more than one cover.
            if let low = await store.load({ try $0.catalogueAlbum(source: plugin, id: "lt") })?.songs, !low.isEmpty {
                _ = await store.load { try $0.catalogueAddToLibrary(songs: low) }
                store.libraryChanged()
            }
            try? await Task.sleep(for: .seconds(2))
            for (i, step) in tour.enumerated() {
                await run(step)
                try? await Task.sleep(for: .seconds(8))
                if let shots, let window = NSApp.windows.first(where: { $0.identifier?.rawValue.hasPrefix("main") == true }) {
                    try? "\(window.windowNumber)".write(toFile: "\(shots)/step-\(i + 1).txt", atomically: true, encoding: .utf8)
                }
                core.logInfo(message: "Streaming test: \(step) shown")
                try? await Task.sleep(for: .seconds(3))
            }
            // The check of PHONES.md point 5: signed out, Apple Music is asked nothing.
            let apple = Streaming.shared.apple
            let check = "signed in \(apple.signedIn); token service asked \(apple.pass.asks) times; Search asks \(Streaming.shared.searching.map(\.id)); Home asks \(Streaming.shared.home.map(\.source.id))"
            core.logInfo(message: "Streaming test: " + check)
            if let shots {
                try? check.write(toFile: "\(shots)/check.txt", atomically: true, encoding: .utf8)
                try? "done".write(toFile: "\(shots)/done.txt", atomically: true, encoding: .utf8)
            }
        }
    }

    nonisolated private static let plugin = "harbour-tunes"
}

extension VideoShow {
    /// What stands before the live frame, in words (test log).
    var underName: String {
        switch under {
        case .frame: "last frame"
        case .still(let link): "still " + link
        case .none: "nothing"
        }
    }
}

@MainActor
extension StreamingTest {
    /// The plugin the test turns on and asks (`--test-plugin-id`, else the made-up one).
    private static var activePlugin = plugin

    private static func run(_ step: String) async {
        let parts = step.split(separator: ":", maxSplits: 1).map(String.init)
        let store = Store.shared
        let source = SongSource(id: plugin, name: "Harbour Tunes", mark: nil, kind: "catalogue")
        let arg = parts.count > 1 ? parts[1] : ""
        switch parts.first ?? "" {
        case "search":
            store.showBig(false)
            store.navigate(.search)
            store.search = arg
        case "searchbottom":
            // Search, then its scroll at the very end: is the last row above the floating bar?
            store.showBig(false)
            store.navigate(.search)
            store.search = arg
            try? await Task.sleep(for: .seconds(4))
            scrollToEnd()
        case "home":
            store.showBig(false)
            store.navigate(.home)
        case "video":
            // The "Video" chip, pressed.
            VideoShow.shared.press(toVideo: true)
        case "song":
            VideoShow.shared.press(toVideo: false)
        case "big":
            store.showBig(true)
        case "close":
            // The big player's close arrow (its own call).
            store.showBig(false)
        case "full":
            store.big = true
            store.setImmersive(true)
        case "unfull":
            store.setImmersive(false)
        case "pane":
            store.bigPane = ["lyrics": .lyrics, "queue": .queue, "stems": .stems][arg]
        case "more":
            store.bigMore = .top
        case "nomore":
            store.bigMore = nil
        case "mini":
            GlobalKeys.openMini?()
        case "nomini":
            NSApp.windows.first { $0.identifier?.rawValue.hasPrefix("mini") == true }?.close()
        case "size":
            let parts = arg.split(separator: "x").compactMap { Double($0) }
            if parts.count == 2, let window = NSApp.windows.first(where: { $0.identifier?.rawValue.hasPrefix("main") == true }) {
                window.setContentSize(NSSize(width: parts[0], height: parts[1]))
            }
        case "playlist":
            store.showBig(false)
            store.navigate(.sourcePlaylist(SourceRef(source, id: arg), title: "Harbour Mix"))
        case "playfirst":
            // A live source (`--test-plugin-id`): its first song for these words, played.
            store.showBig(false)
            if let group = await Streaming.shared.searchOne(arg, source: activePlugin), let first = group.songs.first {
                Streaming.shared.play([first], from: 0)
                Store.shared.core.logInfo(message: "Streaming test: playing \(first.title) by \(first.artist); artists \(first.artists.map { "\($0.name)=\($0.id)" })")
            }
        case "artistlink":
            // The big player's artist link number `arg` (each artist its own link).
            let names = store.playingArtists
            if let i = Int(arg), i < names.count {
                store.showBig(false)
                store.navigate(.artist(names[i]))
                Store.shared.core.logInfo(message: "Streaming test: artist link \(names[i]) went to \(store.route)")
            }
        case "addlib":
            // "Add to Library" for the playing source song.
            if let id = store.playback?.current, let song = Streaming.shared.catalogueSong(id) {
                _ = await store.load { try $0.catalogueAddToLibrary(songs: [song]) }
                store.libraryChanged()
            }
        case "settings":
            // `settings:Plugins` opens that page of Settings.
            if !arg.isEmpty { UserDefaults.standard.set(arg, forKey: "settings-tab") }
            NSApp.sendAction(Selector(("showSettingsWindow:")), to: nil, from: nil)
        case "signin":
            // The source's "Sign In…" (Settings › Plugins and Home call the same).
            await Streaming.shared.readSources()
            if let source = Streaming.shared.sources.first(where: { $0.id == activePlugin }) { WebSignIns.shared.start(source) }
            // A test copy is never the app in front: its window comes to the front without the focus.
            NSApp.windows.first { $0.identifier?.rawValue == "sign-in" }?.orderFrontRegardless()
            let s = WebSignIns.shared.state(activePlugin)
            Store.shared.core.logInfo(message: "Streaming test: sign-in started; window \(s.windowOpen); line \(s.line ?? "-")")
        case "accountpart":
            // Settings › Plugins' account part for the plugin, alone in a small window (a test
            // copy that is not in front cannot open Settings): the same view as there.
            let id = activePlugin
            NSApp.windows.first { $0.identifier?.rawValue == "test-account" }?.close()
            let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 560, height: 200), styleMask: [.titled, .closable], backing: .buffered, defer: false)
            window.identifier = NSUserInterfaceItemIdentifier("test-account")
            window.title = "Settings › Plugins (the account part)"
            window.isReleasedWhenClosed = false
            window.contentView = NSHostingView(rootView: Form { Section { SourceAccountPart(pluginID: id) } }.formStyle(.grouped).frame(width: 560, height: 200))
            window.center()
            window.orderFront(nil)
        case "addfolder":
            // A made-up music folder into the test copy's library.
            _ = await store.ask { try $0.addFolder(path: arg) }
            try? await Task.sleep(for: .seconds(2))
            store.libraryChanged()
        case "folders":
            store.showBig(false)
            store.navigate(.folders)
        case "folder":
            store.showBig(false)
            store.navigate(.folder(arg))
        case "folderdialog":
            // "New Playlist from This Folder…" (the folder's menu item).
            FolderWork.shared.newPlaylist(from: arg)
        case "foldermake":
            // The dialog's Make playlist (`<folder>=<name>`), as the dialog does it.
            let pair = arg.split(separator: "=", maxSplits: 1).map(String.init)
            if pair.count == 2, let id = await FolderWork.shared.make(from: pair[0], name: pair[1], follow: false) {
                store.reloadPlaylists()
                store.navigate(.playlist(id))
            }
        case "folderadd":
            // "Add to Playlist" › a playlist (`<folder>=<playlist name>`).
            let pair = arg.split(separator: "=", maxSplits: 1).map(String.init)
            if pair.count == 2, let list = store.playlists.first(where: { $0.name == pair[1] }) { FolderWork.shared.add(pair[0], to: list) }
        case "pagepicture":
            // The sign-in window's page as WebKit draws it (`pagepicture:<file>`).
            WebSignIns.shared.testSnapshot(to: arg)
        case "closesignin":
            // The window's own close button.
            NSApp.windows.first { $0.identifier?.rawValue == "sign-in" }?.performClose(nil)
        case "signout":
            if let source = Streaming.shared.sources.first(where: { $0.id == activePlugin }) { WebSignIns.shared.signOut(source) }
        case "account":
            // What the app knows of the source's account now (never its cookies: the core keeps them).
            await Streaming.shared.readSources()
            let s = Streaming.shared.sources.first { $0.id == activePlugin }
            let w = WebSignIns.shared.state(activePlugin)
            Store.shared.core.logInfo(message: "Streaming test: account signed in \(s?.signedIn ?? false); changes \(s?.accountChanges ?? 0); error \(s?.signInError ?? "-"); can like \(s?.canLike ?? false); playlists \(s?.canEditPlaylists ?? false); window \(w.windowOpen); signing in \(w.signingIn); line \(w.line ?? "-"); home \(Streaming.shared.home.map(\.shelf.title)); needle playlists \(store.playlists.map { "\($0.name) add \($0.canAddSongs) remove \($0.canRemoveSongs) rename \($0.canRename)" })")
        case "like":
            // The heart, pressed (the same call and line as `LikeHeart`).
            if let id = store.playback?.current {
                switch await store.read({ try $0.toggleFavorite(id: id) }) {
                case .success(let liked): Store.shared.core.logInfo(message: "Streaming test: like taken: \(liked)")
                case .failure(let failure):
                    store.notify(failure.message)
                    Store.shared.core.logInfo(message: "Streaming test: like refused: \(failure.message)")
                }
            }
        case "newplaylist":
            store.editor = PlaylistModel.new()
        case "noeditor":
            store.editor = nil
        case "openplaylist":
            store.showBig(false)
            if let list = store.playlists.first(where: { $0.name == arg }) { store.navigate(.playlist(list.id)) }
        case "playvideo":
            // A source's video started directly (`playvideo:<words>`, the first video found).
            if let group = await Streaming.shared.searchOne(arg, source: activePlugin), let first = group.videos.first {
                VideoShow.shared.play([first], from: 0)
            }
            store.showBig(true)
        case "ownpicture":
            // The listener's own picture of an artist (`<name>=<file>`), as Choose Picture… sets it.
            let pair = arg.split(separator: "=", maxSplits: 1).map(String.init)
            if pair.count == 2 {
                _ = await store.ask { try $0.setArtistPicture(name: pair[0], kind: "photo", path: pair[1]) }
                PictureChanges.shared.count += 1
            }
        case "screen":
            // The main window onto the widest screen (`wide`) or the main one, at its top left.
            let screens = NSScreen.screens
            let target = arg == "wide" ? screens.max { $0.frame.width < $1.frame.width } : screens.first
            if let target, let window = NSApp.windows.first(where: { $0.identifier?.rawValue.hasPrefix("main") == true }) {
                window.setFrameTopLeftPoint(NSPoint(x: target.visibleFrame.minX + 40, y: target.visibleFrame.maxY - 40))
            }
        case "searchrun":
            // The Search page's own code for the sources (`SourceSearch.run`), as the page runs it
            // (a hidden test copy draws no page, so it runs no view's task).
            let search = SourceSearch()
            await search.run(arg)
            let groups = search.arrivals.groups
            Store.shared.core.logInfo(message: "Streaming test: Search asked \(groups.map(\.source.id)): songs \(groups.map(\.songs.count)), errors \(groups.map { $0.error ?? "-" })")
        case "homerun":
            // Home's own code for the sources' shelves.
            await Streaming.shared.loadHome()
            Store.shared.core.logInfo(message: "Streaming test: Home shelves \(Streaming.shared.home.map(\.shelf.title))")
        case "songs":
            store.showBig(false)
            store.navigate(.songs)
        case "libalbum":
            // The library's own album of the song added at the start (Night Ferry).
            store.showBig(false)
            let rule = "album = \(Rule.quote(arg))"
            if let first = await store.load({ try $0.searchSongsPage(query: rule, offset: 0, size: 1) })?.first,
               let track = JSON.decode(Track.self, await store.load({ try $0.trackJson(id: first.id) }) ?? nil) {
                store.navigate(track.albumRoute)
            }
        case "album":
            store.showBig(false)
            store.navigate(.sourceAlbum(SourceRef(source, id: arg), title: "Night Ferry", artist: ""))
        case "artist":
            store.showBig(false)
            store.navigate(.sourceArtist(SourceRef(source, id: arg), name: "Vale Lantern Choir"))
        case "play":
            let page = await store.load { try $0.catalogueAlbum(source: plugin, id: "nf") }
            if let songs = page?.songs, !songs.isEmpty { Streaming.shared.play(songs, from: 0) }
            try? await Task.sleep(for: .seconds(2))
            store.showBig(true)
        default:
            break
        }
    }

    /// The main window's tallest scroll view, scrolled to its end.
    private static func scrollToEnd() {
        guard let window = NSApp.windows.first(where: { $0.identifier?.rawValue.hasPrefix("main") == true }),
              let root = window.contentView else { return }
        var all: [NSScrollView] = []
        func walk(_ view: NSView) {
            if let s = view as? NSScrollView { all.append(s) }
            view.subviews.forEach(walk)
        }
        walk(root)
        guard let scroll = all.max(by: { ($0.documentView?.frame.height ?? 0) < ($1.documentView?.frame.height ?? 0) }),
              let doc = scroll.documentView else { return }
        let clip = scroll.contentView
        let y = doc.isFlipped ? max(0, doc.frame.height - clip.bounds.height + scroll.contentInsets.bottom) : -scroll.contentInsets.bottom
        clip.scroll(to: NSPoint(x: clip.bounds.origin.x, y: y))
        scroll.reflectScrolledClipView(clip)
    }
}
#endif
