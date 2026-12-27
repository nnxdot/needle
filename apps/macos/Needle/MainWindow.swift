import SwiftUI
import UniformTypeIdentifiers

/// The main window: the sidebar, the page, the side panel (details, queue, lyrics), and the
/// player floating on glass at the foot; the big player over it all.
struct MainWindow: View {
    private var store: Store { .shared }
    @Environment(\.openWindow) private var openWindow
    @Environment(\.openSettings) private var openSettings
    @FocusState private var searchFocused: Bool
    @State private var suggestions: [Suggestion] = []
    /// The column widths saved in the layout, read once: they set where the columns start.
    /// (Following them as they are saved fed each squeeze of a column back into the split view,
    /// which then never settled, and AppKit stopped the app.)
    @State private var sidebarStart = CGFloat(Store.shared.settings.layout.sidebarWidth)
    /// Files from the Finder dragged over the window (they are added to the library).
    @State private var filesOver = false

    var body: some View {
        @Bindable var store = store
        let colors = store.colors
        ZStack {
            // Folded, the sidebar's column is closed; with the compact sidebar a strip of icons
            // (`Rail`) sits beside the page instead. (As a split view column of a fixed width,
            // the strip crashed the app when its edge was dragged.)
            NavigationSplitView(columnVisibility: Binding(
                get: { store.settings.layout.sidebarHidden ? .detailOnly : .all },
                set: { store.setLayout(["sidebar_hidden": $0 == .detailOnly]) })) {
                Sidebar()
                    .toolbar(removing: .sidebarToggle)
                    .navigationSplitViewColumnWidth(min: 175, ideal: sidebarStart, max: 260)
                    .background { WidthKeeper(key: "sidebar_width", range: 175...260, saved: store.settings.layout.sidebarWidth) }
            } detail: {
                detail
            }
            .modifier(SearchField(searchFocused: $searchFocused, suggestions: suggestions))
            // Under the big player the page takes no focus (Tab went into its hidden search
            // field, whose ring showed over the cover, and Esc only left that field) and
            // VoiceOver does not read it.
            .disabled(store.big || store.immersive)
            .accessibilityHidden(store.big || store.immersive || YearStoryShow.shared.mounted)
            .toolbar(removing: .sidebarToggle)
            // Under the full screen player none: the sidebar's button and Back showed over the
            // cover when the pointer touched the top. Under the big player in a window it stays,
            // empty (see `toolbar`), so the window's own three buttons stay where they are.
            .toolbar(store.immersive ? .hidden : .visible, for: .windowToolbar)
            // No band behind the toolbar over the page only: the window's one background shows
            // through the whole top bar, the search field included.
            .toolbarBackgroundVisibility(.hidden, for: .windowToolbar)
            // In full screen the toolbar shows only while the pointer is at the top.
            .windowToolbarFullScreenVisibility(.onHover)
            .onChange(of: store.search) { _, text in findSuggestions(text) }
            .onChange(of: store.leaveSearch) { _, _ in searchFocused = false }
            .onChange(of: store.focusSearch) { _, _ in
                // With the sidebar folded away, its search field is too: the palette searches.
                if store.settings.layout.searchHidden || store.settings.layout.sidebarHidden {
                    store.palette = true
                } else {
                    // Off, then on: after a click away (see `Keys`) the focus state may still
                    // read as on, and setting it on again would do nothing.
                    searchFocused = false
                    DispatchQueue.main.async { searchFocused = true }
                }
            }
            // The big and full screen players cover the sidebar, but not its search field's focus:
            // AppKit drew the field's ring over the cover, and keys went into the hidden field
            // instead of playing and pausing. They take the focus from the field when they open.
            .onChange(of: store.big || store.immersive) { _, covered in
                // The big player's More is closed with it (⌘P, the menu), not open next time.
                if !covered { store.bigMore = nil }
                guard covered else { return }
                searchFocused = false
                // Only a search field's editor: a field being typed in Settings stays as it is.
                for window in NSApp.windows where (window.firstResponder as? NSTextView)?.delegate is NSSearchField {
                    window.makeFirstResponder(nil)
                }
            }

            if store.big || store.immersive {
                // From the side of the window its player sits on. It moves only when a click
                // opens or closes it (`Store.showBig`); ⌘P, Esc and ⌃⌘F show it at once.
                BigPlayer()
                    .transition(store.motion ? .move(edge: store.settings.layout.playerOnTop ? .top : .bottom).combined(with: .opacity) : .opacity)
                    .zIndex(2)
            }
            if YearStoryShow.shared.mounted {
                // It grows out of the History card and shrinks back into it by itself.
                YearStoryOverlay()
                    .transition(.identity)
                    .zIndex(2.5)
            }
            if store.palette {
                // Shows and goes at once, as a command palette should.
                CommandPalette()
                    .transition(.identity)
                    .zIndex(3)
            }
            if (store.grainPreview ?? store.settings.grain) > 0.001 {
                Grain(amount: min(max(Double(store.grainPreview ?? store.settings.grain), 0), 1)).zIndex(4).accessibilityHidden(true)
            }
        }
        .overlay(alignment: .bottom) { ToastView().padding(.bottom, store.big ? 0 : 110).zIndex(5) }
        .containerBackground(for: .window) { WindowBackground() }
        .tint(colors.accent)
        .preferredColorScheme(colors.dark ? .dark : .light)
        .frame(minWidth: Store.leastWidth(store.settings), minHeight: 620)
        .onAppear {
            Store.makeRoom(Store.leastWidth(store.settings))
            // A key everywhere can open the mini player.
            GlobalKeys.openMini = { [openWindow] in openWindow(id: "mini") }
        }
        .overlay {
            if filesOver {
                RoundedRectangle(cornerRadius: 14, style: .continuous)
                    .strokeBorder(colors.accent, lineWidth: 2)
                    .padding(4)
                    .ignoresSafeArea()
                    .allowsHitTesting(false)
            }
        }
        .onDrop(of: [.fileURL], isTargeted: $filesOver) { providers in
            drop(providers)
            return true
        }
        .sheet(item: $store.editor, onDismiss: { store.editorFolder = nil }) { playlist in
            PlaylistEditor(playlist: playlist, folder: store.editorFolder).environment(store)
        }
        .sheet(item: $store.addingTo) { playlist in AddSongs(playlist: playlist).environment(store) }
        .sheet(item: Binding(get: { store.tagging.map { TagSheet.Target(ids: $0) } }, set: { store.tagging = $0?.ids })) { target in
            TagSheet(ids: target.ids).environment(store)
        }
        .sheet(item: $store.question) { question in PluginQuestion(question: question).environment(store) }
        .sheet(isPresented: $store.welcome) { Welcome().environment(store) }
        .sheet(item: $store.whatsNew) { notes in WhatsNew(notes: notes).environment(store) }
        #if DEBUG
        .task { showForTest() }
        #endif
    }

    #if DEBUG
    /// The plain window behind Needle's for pictures (`--plain-backdrop`), kept while it shows.
    @MainActor private static var backdrop: NSWindow?

    /// Test builds: `--show settings|mini|big|palette|panel-later|sidebar-flips` opens that at the start (the
    /// side panel two seconds later), to look at it.
    private func showForTest() {
        let arguments = CommandLine.arguments
        BigPlayer.testFlags(arguments)
        if let i = arguments.firstIndex(of: "--window-size"), arguments.indices.contains(i + 1) {
            let parts = arguments[i + 1].split(separator: "x").compactMap { Double($0) }
            if parts.count == 2, let window = NSApp.windows.first(where: { $0.identifier?.rawValue.hasPrefix("main") == true }) {
                window.setContentSize(NSSize(width: parts[0], height: parts[1]))
            }
        }
        // `--artist <name>`, `--album <title>`: open that page.
        let value = { (flag: String) in arguments.firstIndex(of: flag).flatMap { arguments.indices.contains($0 + 1) ? arguments[$0 + 1] : nil } }
        // `--rescan`: read the music folders again.
        if arguments.contains("--rescan") { store.rescan() }
        // `--search <words>`: types them in search (on a page that is not a list: Search).
        if let words = value("--search") {
            Task {
                try? await Task.sleep(for: .seconds(2))
                store.search = words
            }
        }
        // `--snapshot-main <path>`: after 12 seconds, the main window drawn twice, half a second
        // apart (<path>-1.png, <path>-2.png), to see whether something moves.
        if let path = value("--snapshot-main") {
            Task {
                try? await Task.sleep(for: .seconds(12))
                for n in 1...2 {
                    if let window = NSApp.windows.first(where: { $0.identifier?.rawValue.hasPrefix("main") == true }),
                       let view = window.contentView,
                       let rep = view.bitmapImageRepForCachingDisplay(in: view.bounds) {
                        view.cacheDisplay(in: view.bounds, to: rep)
                        try? rep.representation(using: .png, properties: [:])?.write(to: URL(fileURLWithPath: "\(path)-\(n).png"))
                    }
                    try? await Task.sleep(for: .milliseconds(500))
                }
            }
        }
        // `--snapshot-settings <path.png>`: after 8 seconds, the Settings window drawn into a
        // picture at the screen's scale (Needle's own drawing: no screen recording needed).
        if let path = value("--snapshot-settings") {
            Task {
                try? await Task.sleep(for: .seconds(8))
                guard let window = NSApp.windows.first(where: { $0.isVisible && $0.title == (UserDefaults.standard.string(forKey: "settings-tab") ?? "") }),
                      let view = window.contentView?.superview ?? window.contentView,
                      let rep = view.bitmapImageRepForCachingDisplay(in: view.bounds) else { return }
                view.cacheDisplay(in: view.bounds, to: rep)
                try? rep.representation(using: .png, properties: [:])?.write(to: URL(fileURLWithPath: path))
            }
        }
        // `--snapshot-window <path.png> [seconds]`: the main window drawn into a picture after
        // that many seconds (12 at first), and once more a second later as `<path>-2.png`. The
        // same drawing as above: it needs no screen recording, and the window may stay hidden.
        if let path = value("--snapshot-window") {
            let wait = arguments.firstIndex(of: path).flatMap { arguments.indices.contains($0 + 1) ? Double(arguments[$0 + 1]) : nil } ?? 12
            Task {
                try? await Task.sleep(for: .seconds(wait))
                for (n, file) in [path, path.replacingOccurrences(of: ".png", with: "-2.png")].enumerated() {
                    if n > 0 { try? await Task.sleep(for: .seconds(1)) }
                    guard let window = NSApp.windows.first(where: { $0.identifier?.rawValue.hasPrefix("main") == true }),
                          let view = window.contentView?.superview ?? window.contentView,
                          let rep = view.bitmapImageRepForCachingDisplay(in: view.bounds) else { return }
                    view.cacheDisplay(in: view.bounds, to: rep)
                    try? rep.representation(using: .png, properties: [:])?.write(to: URL(fileURLWithPath: file))
                }
            }
        }
        if let name = value("--artist") { store.navigate(.artist(name)) }
        if let title = value("--album") {
            Task {
                try? await Task.sleep(for: .seconds(1))
                let albums = JSON.decode([AlbumSummary].self, await store.load { try $0.albumsJson(query: "") }) ?? []
                if let album = albums.first(where: { $0.album == title }) { store.navigate(album.route) }
            }
        }
        // For the website's pictures: `--page albums|songs|artists|home|radio|genremap|numbers|doctor|search` opens that page,
        // `--panel queue|details|lyrics` the side panel on that, and `--play-album <title>`
        // plays that album from its first song, `--seek <seconds>` into it.
        switch value("--page") {
        case "albums": store.navigate(.albums)
        case "songs": store.navigate(.songs)
        case "artists": store.navigate(.artists)
        case "home": store.navigate(.home)
        case "radio": store.navigate(.radio)
        case "genremap": store.navigate(.genreMap)
        case "history": store.navigate(.history)
        // History, and its year story a moment later (grown out of the card); with
        // `--year-page <n>`, on page n (0 to 6), held still once its entrance has played.
        case "year":
            store.navigate(.history)
            let page = value("--year-page").flatMap(Int.init)
            Task {
                try? await Task.sleep(for: .seconds(2))
                YearStoryShow.shared.open(year: store.reviewYear)
                guard let page else { return }
                try? await Task.sleep(for: .seconds(0.8))
                YearStoryShow.shared.show(page)
                try? await Task.sleep(for: .seconds(2.8))
                YearStoryShow.shared.pause(quiet: true)
            }
        case "timing": store.navigate(.timing)
        case "numbers": store.navigate(.numbers)
        case "doctor": store.navigate(.doctor)
        case "search": store.navigate(.search)
        default: break
        }
        // `--sleep <minutes>` starts the sleep timer, `--speed <times>` plays at that speed, and
        // `--tool sleep|speed` opens that pane of the player, a few seconds in.
        if let minutes = value("--sleep").flatMap(UInt32.init) { store.startSleep("minutes", minutes: minutes) }
        if let speed = value("--speed").flatMap(Float.init) {
            var pace = store.tempo
            pace.speed = speed
            store.setTempo(pace)
        }
        // `--card-test <folder>`: lyric cards of a short, a long, a Japanese, and a Korean line
        // as pictures there, with the cover of `--card-cover <file>` (any name, such as a
        // server's ".img").
        if let folder = value("--card-test") {
            let coverPath = value("--card-cover")
            Task {
                let image = if let coverPath { await Covers.load(coverPath, size: 1080) } else { NSImage?.none }
                let cover = image?.cgImage(forProposedRect: nil, context: nil, hints: nil)
                let lines = [
                    ("short", "Hold the light a little longer"),
                    ("long", "And every wave that finds my feet is softer than the last one, sweet, and I will wait here by the water till the morning brings you home to me again"),
                    ("japanese", "夜の海に光が揺れている、君の声が遠くから聞こえる"),
                    ("korean", "바다 위의 빛이 흔들리고 너의 목소리가 들려"),
                ]
                for (name, line) in lines {
                    let renderer = ImageRenderer(content: LyricCard(line: line, title: "Undertow", artist: "Coral Avenue", cover: cover))
                    renderer.scale = 3
                    if let tiff = renderer.nsImage?.tiffRepresentation,
                       let png = NSBitmapImageRep(data: tiff)?.representation(using: .png, properties: [:]) {
                        try? png.write(to: URL(fileURLWithPath: folder).appendingPathComponent("card-\(name).png"))
                    }
                }
            }
        }
        // `--album-rule tags|folder|compilations-on|compilations-off`: as Settings › Library ›
        // Albums does, a few seconds in.
        if let rule = value("--album-rule") {
            Task {
                try? await Task.sleep(for: .seconds(4))
                switch rule {
                case "tags", "folder": store.setAlbumRule(grouping: rule)
                case "compilations-on": store.setAlbumRule(compilations: true)
                case "compilations-off": store.setAlbumRule(compilations: false)
                default: break
                }
            }
        }
        if let tool = value("--tool") {
            Task {
                try? await Task.sleep(for: .seconds(5))
                store.tool = tool
            }
        }
        if let name = value("--panel"), let panel = Store.Panel.allCases.first(where: { $0.rawValue.lowercased() == name }) {
            store.panel = panel
            store.set(["show_inspector": true])
        }
        // `--plain-backdrop`: a plain black window behind Needle's, so its glass shows nothing of
        // the desktop (no wallpaper, no other windows) in a picture.
        if arguments.contains("--plain-backdrop"), let screen = NSScreen.main {
            Task {
                try? await Task.sleep(for: .seconds(1))
                guard let main = NSApp.windows.first(where: { $0.identifier?.rawValue.hasPrefix("main") == true }) else { return }
                let backdrop = NSWindow(contentRect: screen.frame, styleMask: .borderless, backing: .buffered, defer: false)
                backdrop.backgroundColor = .black
                backdrop.isReleasedWhenClosed = false
                backdrop.ignoresMouseEvents = true
                backdrop.order(.below, relativeTo: main.windowNumber)
                Self.backdrop = backdrop
            }
        }
        if let title = value("--play-album") {
            let seek = value("--seek").flatMap(Double.init)
            Task {
                try? await Task.sleep(for: .seconds(2))
                let albums = JSON.decode([AlbumSummary].self, await store.load { try $0.albumsJson(query: "") }) ?? []
                guard let album = albums.first(where: { $0.album == title }) else { return }
                _ = await store.ask { try $0.playView(query: album.query, playlist: nil, filter: "", start: 0, shuffle: false, reason: "From the album \(title)") }
                if let seek {
                    try? await Task.sleep(for: .seconds(1))
                    store.seek(seek)
                }
            }
        }
        guard let i = arguments.firstIndex(of: "--show"), arguments.indices.contains(i + 1) else { return }
        switch arguments[i + 1] {
        case "settings": openSettings()
        case "mini": openWindow(id: "mini")
        case "big": store.big = true
        case "palette": store.palette = true
        case "sidebar-flips":
            // Each switch, then the longest the main thread stalled in the 1.5 s after it.
            let probe = StallProbe()
            Task {
                if arguments.contains("songs") { store.navigate(.songs) }
                try? await Task.sleep(for: .seconds(3))
                for _ in 0..<6 {
                    probe.reset()
                    let start = Date()
                    if arguments.contains("noanim") {
                        var instant = Transaction(animation: nil)
                        instant.disablesAnimations = true
                        withTransaction(instant) { store.setLayout(["sidebar_hidden": !store.settings.layout.sidebarHidden]) }
                    } else {
                        store.setLayout(["sidebar_hidden": !store.settings.layout.sidebarHidden])
                    }
                    let call = Date().timeIntervalSince(start)
                    try? await Task.sleep(for: .seconds(1.5))
                    print(String(format: "flip: set %.0f ms, longest stall %.0f ms", call * 1000, probe.longest * 1000))
                }
                fflush(stdout)
            }
        case "panel-later":
            Task { try? await Task.sleep(for: .seconds(2)); store.set(["show_inspector": true]) }
        default: break
        }
    }
    #endif

    private var rail: Bool { store.settings.layout.sidebarHidden && store.settings.layout.compactSidebar }

    #if DEBUG
    /// Test builds: `--drop page,player,panel` leaves those parts out, to find which one a
    /// layout problem comes from.
    private static let drop: Set<String> = {
        let arguments = CommandLine.arguments
        guard let i = arguments.firstIndex(of: "--drop"), arguments.indices.contains(i + 1) else { return [] }
        return Set(arguments[i + 1].split(separator: ",").map(String.init))
    }()
    #else
    private static let drop: Set<String> = []
    #endif

    /// The side panel's width, when open.
    static let panelWidth: CGFloat = 320

    /// Pages with a picture across the top, which runs on under the side panel.
    static func runsUnder(_ route: Route) -> Bool {
        switch route {
        case .album, .artist, .sourceAlbum, .sourceArtist: true
        default: false
        }
    }

    @ViewBuilder
    private var detail: some View {
        let open = store.settings.showInspector && !Self.drop.contains("panel")
        let inset = open ? Self.panelWidth + 20 : 0
        HStack(spacing: 0) {
            if rail { Rail() }
            page
                // Album and artist pages run their picture on under the panel's glass and keep
                // their words clear of it themselves; other pages stop beside it.
                .safeAreaPadding(.trailing, Self.runsUnder(store.route) ? 0 : inset)
                .environment(\.panelInset, Self.runsUnder(store.route) ? inset : 0)
                // The page takes its new width at once when the panel comes or goes: only the
                // panel moves, so the song table does not lay itself out again on every frame.
                .transaction(value: open) { $0.animation = nil }
        }
        // The side panel: a pane of glass floating over the page's right side, as in Apple
        // Music, not a column of its own.
        .overlay(alignment: .trailing) {
            if open {
                Inspector()
                    .frame(width: Self.panelWidth)
                    .frame(maxHeight: .infinity)
                    .clipShape(RoundedRectangle(cornerRadius: Radius.large, style: .continuous))
                    .pane(RoundedRectangle(cornerRadius: Radius.large, style: .continuous), tinted: true)
                    .padding(.trailing, 10)
                    .padding(.bottom, 10)
                    .padding(.top, 4)
                    // It slides only when a click opens it (`Store.togglePanel`); keys show it at once.
                    .transition(.move(edge: .trailing).combined(with: .opacity))
            }
        }
        .toolbar { toolbar }
        // The page's name stays the window's, but leaves the bar to the player, as in Apple Music.
        .toolbar(removing: store.settings.layout.playerOnTop || store.big || YearStoryShow.shared.mounted ? .title : nil)
        .navigationTitle(title)
    }

    /// The page and the player at its foot.
    @ViewBuilder
    private var page: some View {
        Group { if Self.drop.contains("page") { Color.clear } else { PageView() } }
            // The page column's least size is its own, not its page's: a page that asked for
            // more room than the window had set the split view fighting over the columns until
            // AppKit stopped the app.
            .frame(minWidth: 360, idealWidth: 360, maxWidth: .infinity, minHeight: 300, idealHeight: 300, maxHeight: .infinity)
            // Clipped at the sides only: an album's or artist's picture goes on under the title
            // bar's glass, and the page runs on under the floating player (the inset below only
            // leaves its last row room to scroll out from under it). Clipped at the foot too, the
            // page stopped in a hard line above the player, which sat in a flat band.
            .clipShape(OpenAtTopAndFoot())
            // The player floats over the foot of the page, which slides under it (or sits in
            // the title bar; see `toolbar`). On macOS 26 it is the page's bar: the page fades
            // softly under it, not in a hard cut.
            .modifier(FootBar {
                if !store.settings.layout.playerOnTop && !Self.drop.contains("player") {
                    PlayerFoot()
                        // Clear of the side panel on pages that run under it.
                        .padding(.trailing, store.settings.showInspector && Self.runsUnder(store.route) ? Self.panelWidth + 20 : 0)
                }
            })
    }

    /// The bar at the page's foot: a safe area bar on macOS 26, which gives the page's scrolling
    /// a soft edge under it; an inset before.
    private struct FootBar<Bar: View>: ViewModifier {
        @ViewBuilder let bar: () -> Bar

        func body(content: Content) -> some View {
            if #available(macOS 26, *) {
                content.safeAreaBar(edge: .bottom, spacing: 0, content: bar)
            } else {
                content.safeAreaInset(edge: .bottom, spacing: 0, content: bar)
            }
        }
    }

    /// The player at the page's foot, with the line being sung under it (Settings › Appearance):
    /// one group of glass, so the strip grows out of the player's glass and flows into it.
    struct PlayerFoot: View {
        private var store: Store { .shared }
        @Namespace private var glass

        var body: some View {
            let lyrics = LyricStrip.shows
            // The strip takes about 12 pt more than the bar alone: no tall band under it.
            GlassGroup(spacing: 10) {
                VStack(spacing: 2) {
                    PlayerBar(space: glass)
                    if lyrics { LyricStrip(space: glass) }
                }
            }
            .animation(store.motion ? .smooth(duration: 0.35) : nil, value: lyrics)
            .padding(.horizontal, 20).padding(.bottom, lyrics ? 4 : 14).padding(.top, 4)
        }
    }

    /// The page's box, the bar above it, and the player below it.
    private struct OpenAtTopAndFoot: Shape {
        func path(in rect: CGRect) -> Path {
            Path(CGRect(x: rect.minX, y: rect.minY - 160, width: rect.width, height: rect.height + 160 + 240))
        }
    }

    private var title: String {
        // An album's, artist's, or playlist's own big title shows on the page until it folds
        // away on scroll; then the title bar takes it.
        let folds: Bool = switch store.route {
        case .album, .artist, .playlist, .sourceAlbum, .sourceArtist, .sourcePlaylist: true
        default: false
        }
        if folds && !store.headerFolded { return "" }
        if case .playlist = store.route { return store.pagePlaylist?.name ?? "Playlist" }
        return store.route.title
    }

    @ToolbarContentBuilder
    private var toolbar: some ToolbarContent {
        // Under the big player and the year story the bar is empty: the window's three buttons
        // stay, and the player draws its own buttons (see `BigPlayer`).
        if !store.big && !YearStoryShow.shared.mounted {
            pageToolbar
        }
    }

    @ToolbarContentBuilder
    private var pageToolbar: some ToolbarContent {
        if store.settings.layout.playerOnTop && !Self.drop.contains("player") {
            if #available(macOS 26, *) {
                // One group of glass: the buttons, the player, and the line being sung flow
                // together, and the line grows out of the player's glass when it comes.
                ToolbarItem(placement: .navigation) { TitleBarGlass().padding(.leading, 2) }
                    .sharedBackgroundVisibility(.hidden)
            } else {
                navigation
                ToolbarItem(placement: .navigation) { TopPlayer() }
                // The line being sung beside the player, in the title bar's room to its right;
                // under it, centred over the page, it sat apart from the player it belongs to.
                if LyricStrip.shows {
                    ToolbarItem(placement: .navigation) { LyricStrip(inBar: true).frame(minWidth: 140, idealWidth: 300, maxWidth: 300) }
                }
            }
        } else {
            navigation
        }
    }

    /// The sidebar's button, Back and Forward, and the palette's button, as the system's
    /// toolbar buttons.
    @ToolbarContentBuilder
    private var navigation: some ToolbarContent {
        // The sidebar's button leads Back and Forward, in one place whether the sidebar is open,
        // folded, or a strip of icons.
        // The fold button its own round glass item; Back and Forward one capsule.
        ToolbarItem(placement: .navigation) { SidebarButton() }
        ToolbarItemGroup(placement: .navigation) {
            Button { store.goBack() } label: { Image(systemName: "chevron.left") }
                .help("Back · ⌘[")
                .accessibilityLabel("Back")
                .disabled(store.back.isEmpty)
            Button { store.goForward() } label: { Image(systemName: "chevron.right") }
                .help("Forward · ⌘]")
                .accessibilityLabel("Forward")
                .disabled(store.forward.isEmpty)
        }
        // With Back and Forward, not alone at the far right over the side panel.
        ToolbarItem(placement: .navigation) {
            Button { store.palette = true } label: { Image(systemName: "command") }
                .help("Command palette: go anywhere, do anything · ⌘K")
                .accessibilityLabel("Command palette: go anywhere, do anything")
        }
    }

    private func findSuggestions(_ text: String) {
        suggestions = []
        guard !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return }
        let core = store.core
        let units = UInt32(text.utf16.count)
        Task {
            let found = await Task.detached { core.suggest(input: text, cursor: units) }.value
            if store.search == text { suggestions = Array(found.prefix(4)) }
        }
    }

    private func drop(_ providers: [NSItemProvider]) {
        var urls: [URL] = []
        let group = DispatchGroup()
        for provider in providers {
            group.enter()
            _ = provider.loadObject(ofClass: URL.self) { url, _ in
                if let url { DispatchQueue.main.async { urls.append(url) } }
                group.leave()
            }
        }
        group.notify(queue: .main) { store.open(urls) }
    }
}

/// The search field at the top of the sidebar (unless hidden in Settings), with completions
/// for rules.
private struct SearchField: ViewModifier {
    private var store: Store { .shared }
    var searchFocused: FocusState<Bool>.Binding
    let suggestions: [Suggestion]

    // The field stays on with the sidebar folded (it folds away with it): turning it off and on
    // rebuilt the whole window, the song table included, at each switch of the sidebar.
    func body(content: Content) -> some View {
        @Bindable var store = store
        if store.settings.layout.searchHidden {
            content
        } else {
            content
                // At the top of the sidebar, as in Apple Music: in the toolbar it sat across the
                // page and the side panel, half on each background.
                .searchable(text: $store.search, placement: .sidebar, prompt: "Search")
                .searchFocused(searchFocused)
                // Return in the field keeps the words in Search's Recent list (see
                // `SearchMemory.watchReturn`: `onSubmit(of: .search)` never fires here).
                .onAppear { SearchMemory.watchReturn() }
                .searchSuggestions {
                    ForEach(suggestions, id: \.label) { s in
                        HStack {
                            Text(s.label)
                            Spacer()
                            Text(s.detail).foregroundStyle(.secondary)
                        }
                        .searchCompletion(completed(s))
                    }
                }
        }
    }

    private func completed(_ s: Suggestion) -> String {
        let text = store.search as NSString
        let start = min(Int(s.start), text.length), end = min(max(Int(s.end), start), text.length)
        return text.replacingCharacters(in: NSRange(location: start, length: end - start), with: s.insert)
    }
}

#if DEBUG
/// Test builds: the longest gap between ticks of a 5 ms timer on the main thread, which is how
/// long the window could not draw.
@MainActor
final class StallProbe {
    private(set) var longest: TimeInterval = 0
    private var last = Date()
    private var timer: Timer?

    init() {
        timer = Timer.scheduledTimer(withTimeInterval: 0.005, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated {
                guard let self else { return }
                let now = Date()
                self.longest = max(self.longest, now.timeIntervalSince(self.last))
                self.last = now
            }
        }
        RunLoop.main.add(timer!, forMode: .common)
    }

    func reset() {
        longest = 0
        last = Date()
    }
}
#endif

/// Folds the sidebar (to its strip of icons, with the compact sidebar) or opens it. Needle's
/// own, with Back and Forward: the system's jumped between the sidebar's far edge and the
/// toolbar.
struct SidebarButton: View {
    private var store: Store { .shared }

    var body: some View {
        let hidden = store.settings.layout.sidebarHidden
        Button { store.setLayout(["sidebar_hidden": !hidden]) } label: { Image(systemName: "sidebar.left") }
            .accessibilityLabel(hidden ? "Show the sidebar" : "Hide the sidebar")
            .help(hidden ? "Show the sidebar · ⌃⌘S" : "Hide the sidebar · ⌃⌘S")
    }
}

/// Remembers a column's width in the layout (shared with the layout file) a moment after it
/// is dragged.
struct WidthKeeper: View {
    private var store: Store { .shared }
    let key: String
    let range: ClosedRange<Float>
    let saved: Float
    @State private var width: Float = 0

    var body: some View {
        GeometryReader { geo in
            Color.clear
                .onAppear { width = Float(geo.size.width) }
                .onChange(of: geo.size.width) { _, w in width = Float(w) }
        }
        .task(id: width) {
            try? await Task.sleep(for: .milliseconds(700))
            // Only a width it can be dragged to: folding or closing the column passes through
            // smaller ones, and saving those shrank the column and redrew the window again.
            guard !Task.isCancelled, range.contains(width) else { return }
            let next = width.rounded()
            if abs(next - saved) >= 2 { store.setLayout([key: next]) }
        }
    }
}

/// Behind the whole window, the sidebar and side panel included: the look's page colour, or
/// with Ambient background on, the playing cover, blurred.
struct WindowBackground: View {
    private var store: Store { .shared }

    var body: some View {
        // An album's or artist's page in its own colours: its ink was chosen for that colour,
        // so the playing cover is not drawn behind it.
        ZStack {
            if store.settings.ambient && !store.isPaged {
                store.colors.chrome
                if let p = store.playback, p.hasSong {
                    // Full strength, dimmed only a little: mixed into the grey beneath and
                    // darkened twice, the colours looked washed out.
                    CoverBackdrop(path: p.artwork, seed: p.album + p.artist, moving: store.motion && store.isPlaying,
                                  dim: store.colors.dark ? 0.35 : 0, light: !store.colors.dark)
                        .opacity(store.colors.dark ? 1 : 0.85)
                } else {
                    store.colors.glow.opacity(0.25)
                }
            } else {
                store.colors.canvas
            }
        }
        // The one place new colours fade in: the page's and the cover's colours change at once
        // everywhere else (see `Store.setPageTint`). Nothing here is a table.
        .animation(store.motion ? .easeInOut(duration: 0.5) : nil, value: store.colors)
        .ignoresSafeArea()
    }
}

/// The page the window shows.
struct PageView: View {
    private var store: Store { .shared }
    @Namespace private var covers
    @State private var total: UInt32?

    var body: some View {
        Group {
            switch store.route {
            // An empty library with a music source on: the welcome part, and the source's shelves
            // under it (as on Windows); else the library's Home or the welcome.
            case .home: if total == 0, !store.scan.running, !Streaming.shared.sources.isEmpty { EmptyHome() } else { library { HomePage() } }
            case .radio: library { RadioPage() }
            case .albums: library { AlbumsPage() }
            case .artists: library { ArtistsPage() }
            case .artist(let name): ArtistPage(name: name)
            case .sourceArtist(let ref, let name): ArtistPage(name: name, source: ref)
            case .folders: FoldersPage()
            case .history: HistoryPage()
            // Search asks the music sources too: never the welcome page in its place while one is on.
            case .search: if Streaming.shared.searching.isEmpty { library { SearchPage() } } else { SearchPage() }
            case .numbers: library { NumbersPage() }
            case .genreMap: library { GenreMapPage() }
            case .sound:
                Form { SoundPane() }
                    .formStyle(.grouped)
                    .scrollContentBackground(.hidden)
                    .frame(maxWidth: 820)
                    .frame(maxWidth: .infinity)
            case .importing: ImportPage()
            case .timing: TimingPage()
            case .doctor: DoctorPage()
            // A source's album or playlist is the source's, never the welcome page (an empty
            // library showed the welcome in its place).
            default: if store.route.sourceRef != nil { SongsPage(route: store.route) } else { library { SongsPage(route: store.route) } }
            }
        }
        .id(store.route)
        // A page changes at once. Only a click on an album tile animates (`AlbumTile.open`), for
        // its cover's flight; keys, the side bar and the back buttons never start a fade.
        .transition(.opacity)
        .onAppear { store.coverSpace = covers }
        .task(id: store.libraryVersion) { total = await store.load { try $0.songCount() } }
    }

    /// Library pages, or the way in while the library is empty.
    @ViewBuilder
    private func library<Page: View>(@ViewBuilder _ page: () -> Page) -> some View {
        if total == 0 && !store.scan.running {
            Onboarding()
        } else {
            page()
        }
    }
}

/// An empty library: where music lives, and how to bring it in.
struct Onboarding: View {
    private var store: Store { .shared }

    var body: some View {
        VStack(spacing: 16) {
            Image(systemName: "music.note.house").font(.system(size: 52)).foregroundStyle(store.colors.accent)
            Text("Bring your music home.").font(store.display(26, weight: .semibold))
            Text("Point Needle at the folders where your music lives. It reads your files in place, keeps its own index, and never uploads anything.")
                .multilineTextAlignment(.center).foregroundStyle(store.colors.ink2).frame(maxWidth: 440)
            HStack {
                Button { store.addFolder() } label: { Label("Add a music folder", systemImage: "folder.badge.plus") }
                    .glassButton(prominent: true)
                Button("Try three demo recordings") { store.demo() }.glassButton()
            }
            .controlSize(.large)
            Text("⌘O adds a folder at any time. No account needed.").font(.needle(.caption)).foregroundStyle(store.colors.ink3)
            Button { store.navigate(.importing) } label: {
                Label("Coming from iTunes, Spotify, or Last.fm? Bring your history", systemImage: "square.and.arrow.down")
            }
            .buttonStyle(.link)
        }
        .padding(40)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

/// The short message at the foot of the window.
struct ToastView: View {
    private var store: Store { .shared }

    var body: some View {
        if let toast = store.toast {
            // A capsule for one line; a longer message (it may take four) in a rounded box, so
            // its lines do not run into round ends.
            let long = toast.text.count > 64 || toast.text.contains("\n")
            let shape = long ? AnyShape(RoundedRectangle(cornerRadius: Radius.medium, style: .continuous)) : AnyShape(Capsule())
            HStack(spacing: 10) {
                Image(systemName: toast.error ? "exclamationmark.triangle.fill" : "info.circle.fill")
                    .foregroundStyle(toast.error ? store.colors.danger : store.colors.accent)
                Text(toast.text).lineLimit(4).frame(maxWidth: 520, alignment: .leading)
                Button { store.closeToast() } label: { Image(systemName: "xmark").font(.needle(.caption).bold()) }
                    .buttonStyle(.borderless)
                    .accessibilityLabel("Close the message")
            }
            .padding(.vertical, 10)
            .padding(.horizontal, 16)
            .pane(shape, interactive: true, tinted: true)
            .shadow(color: .black.opacity(0.18), radius: 16, y: 6)
            // One message box: a new message changes its text in place, it never slides out
            // and in again.
            .transition(store.motion ? .move(edge: .bottom).combined(with: .opacity) : .opacity)
        }
    }
}

extension Notes: Identifiable {
    public var id: String { version }
}
