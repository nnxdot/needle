import AppKit

/// Keys that work anywhere in Needle's windows except while typing: Space plays or pauses,
/// ← and → seek 10 seconds, Esc closes the big player, and the mouse's side buttons go back
/// and forward. A click outside the search field, or Esc in it, ends its focus (its text
/// stays), so the keys come back to the app.
@MainActor
enum Keys {
    static func install(_ store: @escaping () -> Store?) -> Any? {
        NSEvent.addLocalMonitorForEvents(matching: [.keyDown, .otherMouseDown, .scrollWheel, .leftMouseDown, .rightMouseDown]) { event in
            guard let store = store() else { return event }
            if event.type == .leftMouseDown || event.type == .rightMouseDown {
                leaveSearch(after: event, store: store)
                return event
            }
            if event.type == .scrollWheel {
                return VolumeWheel.handle(event, store: store) ? nil : event
            }
            if event.type == .otherMouseDown {
                // Buttons 4 and 5: back and forward.
                switch event.buttonNumber {
                case 3: store.goBack(); return nil
                case 4: store.goForward(); return nil
                default: return event
                }
            }
            // ⌘ and an arrow while typing (any window): it moves in the text, as everywhere on
            // the Mac. The menus' ⌘← ⌘→ (Previous, Next) and ⌘↑ ⌘↓ (the volume) would take it
            // first, so the text gets it here.
            if [123, 124, 125, 126].contains(event.keyCode), event.modifierFlags.contains(.command),
               !event.modifierFlags.contains(.control), let editor = event.window?.firstResponder as? NSText {
                editor.keyDown(with: event)
                return nil
            }
            // Only in the main window and the mini player, with no sheet or panel over them: an
            // open panel's column view, a sheet's buttons, and Settings use these keys themselves.
            guard let window = event.window,
                  window.identifier.map({ $0.rawValue.hasPrefix("main") || $0.rawValue.hasPrefix("mini") }) == true,
                  window.attachedSheet == nil, NSApp.modalWindow == nil else { return event }
            // A button with the focus (a sheet's, a menu's) takes Space; lists, sliders, and
            // switches clicked do not.
            let control = window.firstResponder is NSButton
            // The lyric timing editor uses Space and the arrows itself.
            let typing = (window.firstResponder as? NSText) != nil || (window.firstResponder is NSTextView)
                || store.route == .timing || control
            let plain = event.modifierFlags.intersection([.command, .control, .option]).isEmpty
            let covered = store.big || store.immersive
            guard plain else { return event }
            // The year story over the window takes ← →, Space, and Esc (the palette over it first).
            if !store.palette, YearStoryShow.shared.key(event.keyCode) { return nil }
            switch event.keyCode {
            case 49 where !typing: // Space
                if store.playback?.hasSong == true { store.toggle() } else { return event }
                return nil
            // Over the big player the song list under it may still hold the focus: the arrows seek.
            case 123 where !typing && (covered || !inTable(event)): // ←
                store.seekBy(-10)
                return nil
            case 124 where !typing && (covered || !inTable(event)): // →
                store.seekBy(10)
                return nil
            case 53: // Esc
                if store.palette { store.palette = false; return nil }
                // The big player's More closes before the player does. Over the big player the
                // search field under it may still hold the focus: Esc closes the player first
                // (it only left that hidden field, each time).
                if store.bigMore != nil, store.big || store.immersive { store.bigMore = nil; return nil }
                if store.big || store.immersive, searchEditor(window) != nil { leave(window, store: store) }
                if store.immersive { store.setImmersive(false); return nil }
                if store.big { store.big = false; return nil }
                // In the search field: leave it, its text kept (a second Esc clears the search).
                if searchEditor(window) != nil { leave(window, store: store); return nil }
                if !typing, !store.search.isEmpty { store.search = ""; return nil }
                return event
            default:
                return event
            }
        }
    }

    /// The search field's editor, while the search field has the focus.
    static func searchEditor(_ window: NSWindow?) -> NSTextView? {
        guard let editor = window?.firstResponder as? NSTextView, editor.delegate is NSSearchField else { return nil }
        return editor
    }

    /// A click outside the search field ends its focus. SwiftUI's pages, rows, and tiles do not
    /// take the focus when clicked, so the field kept it (its ring, and every key typed) until
    /// something else did. After the click: what it focused (a list, a field) keeps that.
    private static func leaveSearch(after event: NSEvent, store: Store) {
        guard let window = event.window, let field = searchEditor(window)?.delegate as? NSSearchField,
              !field.convert(field.bounds, to: nil).contains(event.locationInWindow) else { return }
        DispatchQueue.main.async {
            if searchEditor(window) != nil { leave(window, store: store) }
        }
    }

    /// Out of the search field: SwiftUI's focus for it off too, or SwiftUI gave the field the
    /// focus back a moment later.
    private static func leave(_ window: NSWindow, store: Store) {
        store.leaveSearch += 1
        window.makeFirstResponder(nil)
    }

    /// Lists and tables use ← and → themselves (to open and close rows).
    private static func inTable(_ event: NSEvent) -> Bool {
        guard let responder = event.window?.firstResponder as? NSView else { return false }
        return responder is NSOutlineView
    }
}
