# Spike: Apple Music page in a WKWebView (the Mac download)

A throwaway test, not part of Needle. It asks: can the Mac download (signed with Needle's own
key, no Apple team, no Apple entitlements) run `assets/apple-music-player/` in a hidden
`WKWebView`? It never shows a window, never plays a sound, never signs in, never prints the
developer token.

```
bash build.sh                       # on a Mac: four signed copies (see the script)
needle/Spike.app/Contents/MacOS/spike probe
needle/Spike.app/Contents/MacOS/spike page  <repo>/assets/apple-music-player https
needle/Spike.app/Contents/MacOS/spike popup <repo>/assets/apple-music-player https
```

`page` and `popup` read the developer token at run time from `~/.needle-musickit/dev-token.txt`
(in the sandbox: on stdin).

## Result, 2026-11-20, Mac mini, macOS 27.0 (26A425), Xcode 27.2

The same for all four signatures: ad hoc; Needle's own key (as the download); Needle's key with
the hardened runtime; ad hoc in Apple's sandbox (network client and server only).

| Way to load the page | `isSecureContext` | `location.origin` | `com.apple.fps` (skd, sinf) | `com.widevine.alpha` | `org.w3.clearkey` |
|---|---|---|---|---|---|
| a1 `loadHTMLString`, base `https://needle.localhost/` | true | `https://needle.localhost` | granted, `createMediaKeys` ok | NotSupportedError | granted |
| a2 `loadSimulatedRequest`, `https://needle.localhost/index.html` | true | `https://needle.localhost` | granted, `createMediaKeys` ok | NotSupportedError | granted |
| b `WKURLSchemeHandler`, `needle-am://player/` | true | `needle-am://player` | granted, `createMediaKeys` ok | NotSupportedError | granted |
| c http server, `http://127.0.0.1:<port>/` and `http://localhost:<port>/` | true | `http://127.0.0.1:<port>` | granted, `createMediaKeys` ok | NotSupportedError | granted |
| d `loadFileURL`, `file://` | true | `file://` | granted, `createMediaKeys` ok | NotSupportedError | granted |

Also on every way: `WebKitMediaKeys` is there, `com.apple.fps.1_0` and `com.apple.fps.2_0` are
supported, `MediaSource` and `ManagedMediaSource` exist, HLS `maybe`, `visibilityState` hidden.
Apple's `musickit.js` detects FairPlay on WebKit with `WebKitMediaKeys.isTypeSupported("com.apple.fps.1_0", …)`
and plays with `new WebKitMediaKeys(…)`, so the page's `keySystem` (it watches only the
standard EME calls) stays empty on the Mac.

The real page, way a2 (the host puts `player.js` inline; nothing is fetched from
`needle.localhost`):

```
page loaded at https://needle.localhost/index.html
page: {"authorized":false,"host":"wkwebview","keySystem":"","musicKitVersion":"3.2526.0-prerelease.x","storefront":"us","type":"ready"}
host: volume 0, unsigned load + play of catalogue song 6781024437
page: {"id":"6781024437","state":"loading","type":"state"}
page: {"code":"not-signed-in","plain":"Sign in to Apple Music to play this song.","type":"error"}
page: {"id":"6781024437","reason":"not-signed-in","state":"failed","type":"state"}
page: {"code":"not-signed-in","plain":"Sign in to Apple Music to play this song.","type":"error"}
host: the same song with previews allowed (web view muted: yes, volume 0)
page: {"id":"6781024437","state":"paused","type":"state"}
page: {"id":"6781024437","preview":true,"state":"playing","type":"state"}
Apple played it in the hidden web view (preview flag 1); stop sent at once
after stop: MusicKit playbackState 4
```

The sign-in popup, dry run (closed with `window.close()` before anything is typed):

```
createWebViewWith REFUSED: https://example.com/
host: authorize
createWebViewWith reached for https://authorize.music.apple.com/woa (asked size 650x650)
popup page: {"opener":true,"origin":"https://authorize.music.apple.com","secure":true,"title":"Apple","forms":0}
webViewDidClose for the popup
page: {"code":"not-signed-in","detail":"AUTHORIZATION_ERROR","plain":"Sign-in did not finish.","type":"error"}
```

No entitlement and no Info.plist key was needed (not sandboxed). The sandboxed copy had
`com.apple.security.network.client` and `network.server` (as Needle-Sandbox.entitlements); it
was not tried without them.

## `check/`: the Mac app's real player class, without the rest of Needle

`check/main.swift` drives `apps/macos/Needle/AppleMusicWebPlayer.swift` with no window (sign-in
window off), no sound, a data store that is not kept. 2026-11-20 on the mini:

```
1. configure sent at once, before the page loaded (it must wait in the queue)
event: pageLoaded
event: ready(authorized: false, storefront: "us", keySystem: "", musicKitVersion: "3.2526.0-prerelease.x")
2. volume 0, unsigned load + play of catalogue song 6781024437
event: state(loading) / error(notSignedIn) / state(failed, notSignedIn) / error(notSignedIn)
3. authorize with the sign-in window turned off: no answer in 15 s, no window shown
4. stop, then shut down: the events ended
```

Step 3: when the popup is refused, MusicKit's `authorize()` never settles, so the page sends
nothing. With the sign-in window on (the normal case) this does not happen.
