# The Apple Music player page: protocol

This is the contract between Needle's Apple Music player page (`index.html`, `player.js`,
this folder) and every native host that runs it: WebView2 (Windows), Android WebView
(Android, Android TV), WKWebView (the Mac download). The Windows host is
`crates/needle-am-web`; its Rust types are in `src/protocol.rs`.

## The page

- Served from `https://needle.localhost/index.html` (a secure context; Apple's DRM needs one).
  Windows: WebView2's virtual host mapping of the folder. Android: `WebViewAssetLoader` (or
  an intercept) on that host. Mac: a `WKURLSchemeHandler` cannot serve `https`, so the Mac
  host must pick its own way to that origin (not decided here).
- It loads Apple's MusicKit on the Web v3 from
  `https://js-cdn.music.apple.com/musickit/v3/musickit.js`. Never a copy (Apple's licence).
- The web view is never shown and never takes focus. It must allow media to play without a
  user gesture (WebView2: `--autoplay-policy=no-user-gesture-required`; Android:
  `setMediaPlaybackRequiresUserGesture(false)`; WKWebView:
  `mediaTypesRequiringUserActionForPlayback = []`).
- Apple's sign-in opens with `window.open("https://authorize.music.apple.com/...")`. The host
  shows that popup as a normal small window, in the same web view environment so that
  `window.opener` works, and closes it when the page calls `window.close()`. The host refuses
  every other popup (only `https://` pages on `apple.com` and its subdomains may open). When
  the host refuses Apple's popup too (or cannot show it), `window.open` gives `null`; the page
  sees that and answers `authorize` with an error (below), so a sign-in never waits for ever.
- The page never plays anything by itself. Apple's autoplay radio is off. The system's media
  keys do nothing in the page (they belong to Needle); a host should also keep the web view
  out of the system's media overlay (WebView2: `--disable-features=HardwareMediaKeyHandling`).

## Channels

Every message is one JSON object with a `type` field. Fields not listed here may be added
later; both sides ignore fields they do not know.

**Page to host:** the page calls the first of these that exists, with the JSON as a string:

| Engine | Channel |
|---|---|
| WebView2 | `window.chrome.webview.postMessage(json)` |
| WKWebView | `window.webkit.messageHandlers.needle.postMessage(json)` (handler name `needle`) |
| Android WebView | `window.NeedleHost.postMessage(json)` (an `addJavascriptInterface` object named `NeedleHost`) |

**Host to page:** the host runs the script `window.needleReceive(<json>)` (WebView2
`ExecuteScript`, Android `evaluateJavascript`, WKWebView `evaluateJavaScript`). `<json>` may be
the object literal itself or a string with the JSON. On WebView2 the page also takes
`PostWebMessageAsJson` / `PostWebMessageAsString`.

Send `configure` only after the page finished loading (the engine's "navigation finished"
event for `https://needle.localhost/index.html`). If the page loads again (a renderer crash, a
reload), it has forgotten everything: send `configure` again.

The page handles messages one at a time, in order (a `play` waits for the `load` before it).
`stop` and `pause` never wait: they act at once. `authorize` does not hold up the others.

## Host to page

| `type` | Fields | What the page does |
|---|---|---|
| `configure` | `developerToken` (string), `userToken`? (string), `storefront`? (string, such as `us`), `appName` (string), `appBuild` (string) | Loads Apple's script, configures MusicKit, sets the kept user token. Answers `ready`, or `error`. Send it once; a second `configure` only sets a new `userToken` and answers `ready` again. |
| `authorize` | | Opens Apple's sign-in. Answers `authorized`, or `error` (`not-signed-in`, plain "Sign-in did not finish."). It always answers: `detail` `POPUP_REFUSED` (`window.open` gave `null`), `POPUP_CLOSED` (the window closed and MusicKit did not answer within 3 s), `NO_POPUP` (no window within 30 s), `TIMEOUT` (10 minutes), or Apple's own reason. A second `authorize` while one runs is ignored; the running one answers. If Apple's sign-in finishes after such an error, `authorized` still comes. |
| `unauthorize` | | Signs out. Answers `signedOut`. |
| `load` | `id` (string), `kind` (`"song"` or `"library-song"`), `startAt`? (seconds), `allowPreview`? (bool, default false; for tests only) | Stops what was there and readies one song. States `loading`, then `paused` (ready to play) or `failed`. Not signed in and no `allowPreview`: `error not-signed-in` and `state failed`, and Apple is not asked. |
| `play` | | Plays the loaded song (from `startAt` the first time). After a failed load it repeats that load's error. |
| `pause` | | Pauses. |
| `seek` | `seconds` (number) | Jumps there. |
| `volume` | `value` (0.0 to 1.0) | Apple's player volume. The page keeps it and sets it through MusicKit and on every media element in the page, again for each new song and whenever playback starts. What is really in force comes back in `volume` / `volumeApplied` (below). |
| `stop` | | Stops, forgets the song, and goes quiet: no more `state` or `time` for it. |

Any message other than `configure` before `ready`: `error unknown` ("The player is not
configured yet."). `stop` then is silently ignored.

## Page to host

| `type` | Fields | When |
|---|---|---|
| `ready` | `authorized` (bool), `storefront` (string), `keySystem` (string: the copy protection MusicKit chose, such as `com.widevine.alpha`, `com.microsoft.playready`, `com.apple.fps`; empty if none), `musicKitVersion` (string), `host` (`webview2`, `wkwebview`, `android`, `none`), `volume`? and `volumeApplied`? (see Volume) | After `configure` worked. WebKit: the key system is also seen in its old `WebKitMediaKeys` way (`com.apple.fps.1_0`). It may only be known once a song plays: see `keySystem` on `state`. |
| `authorized` | `userToken` (string, a secret), `storefront` (string) | After a sign-in; right after `ready` when the page starts signed in (a kept token, or Apple's own kept sign-in in the web view's data); when Apple's sign-in comes back later. The host stores the token in the system's credential store and gives it back in the next `configure`. |
| `signedOut` | | After `unauthorize`, or when Apple drops the sign-in. |
| `state` | `state` (`loading`, `playing`, `paused`, `ended`, `failed`), `id` (the loaded id), `reason`? (an error code, with `failed`), `preview`? (bool, with `playing`: true when Apple plays a 30-second preview), `keySystem`? (string, with `playing`, when known: the copy protection in use), `volume`? and `volumeApplied`? (see Volume) | When the state of the loaded song changes. The same state is not sent twice in a row. `ended` means the song is over; nothing else plays after it. |
| `time` | `position` (seconds), `duration` (seconds; 0 while unknown), `volume`? and `volumeApplied`? (see Volume) | About 4 a second while `playing`. None while paused, loading, after `ended`, or after `stop`. |
| `error` | `code` (below), `plain` (one short sentence a listener can read), `detail`? (Apple's own reason name, such as `MEDIA_LICENSE`; for logs, never shown) | Something failed. A failed song also gets `state failed` with the same code as `reason`. |

### Volume

`volume` (number 0.0 to 1.0) is the volume read back from the media element that makes the
sound. `volumeApplied` (bool) is true when that is the volume the host asked for (within 0.01),
false when the engine kept another value (WKWebView on iPhone keeps 1: the page cannot set the
volume there). Both are missing while no media element exists (before the first song). A host
learns that a player cannot set the volume only after it asks for a volume other than 1: then
`volumeApplied: false` means "use the system's own volume for these songs". A host that does
not know these fields ignores them.

### Error codes

| `code` | Apple's reasons (MusicKit `MKError`) | `plain` |
|---|---|---|
| `not-signed-in` | `AUTHORIZATION_ERROR`, `ACCESS_DENIED` (HTTP 403), and the page's own check | Sign in to Apple Music to play this song. |
| `no-plan` | `SUBSCRIPTION_ERROR` (code 3063, or HTTP 403 `40303`), `STREAM_UPSELL` | This Apple Music account has no plan that plays full songs. |
| `not-in-catalogue` | `CONTENT_UNAVAILABLE`, `NOT_FOUND` (HTTP 404), `GEO_BLOCK`, an empty queue after `load` | This song is not in the Apple Music catalogue for this country. |
| `protection-failed` | `MEDIA_LICENSE`, `MEDIA_KEY`, `MEDIA_SESSION`, `MEDIA_CERTIFICATE`, `WIDEVINE_CDM_EXPIRED`, `PLAYREADY_CBC_ENCRYPTION_ERROR`, `OUTPUT_RESTRICTED` | The copy protection for Apple Music did not work on this device. |
| `network` | `NETWORK_ERROR`, `SERVICE_UNAVAILABLE`, `SERVER_ERROR`, `BUFFER_STALLED_ERROR`, Apple's script did not load (`detail` `SCRIPT_LOAD`) | Apple Music cannot be reached. Check the network. |
| `token-refused` | `CONFIGURATION_ERROR` (also any failed `configure`), `UNAUTHORIZED_ERROR` (HTTP 401: the developer token), `TOKEN_EXPIRED` | Apple Music did not accept Needle's key. |
| `unknown` | everything else; some get their own sentence: `DEVICE_LIMIT` "Apple Music is playing on too many devices.", `CONTENT_RESTRICTED` and `AGE_GATE` "This song is blocked by this account's content settings." / "...age setting.", `CONTENT_UNSUPPORTED` "This song cannot play here." | Apple Music could not play this song. |

A host that gets a code it does not know treats it as `unknown`.

## Example

```
host: {"type":"configure","developerToken":"…","appName":"Needle","appBuild":"2.0.7"}
page: {"type":"ready","authorized":false,"storefront":"us","keySystem":"com.widevine.alpha","musicKitVersion":"3.2526.0-prerelease.x","host":"webview2"}
host: {"type":"load","id":"6781024437","kind":"song"}
page: {"type":"state","state":"loading","id":"6781024437"}
page: {"type":"error","code":"not-signed-in","plain":"Sign in to Apple Music to play this song."}
page: {"type":"state","state":"failed","id":"6781024437","reason":"not-signed-in"}
```

## Not proven yet

- Full songs (past 30 s) with a signed-in subscriber: only the owner's test shows it.
- `library-song`: the page passes the `i.` id to `setQueue({song})`; MusicKit tells library
  ids from catalogue ids by their form. Not tried with a real library.
- That a kept `userToken` given in `configure` counts as signed in without a new sign-in.
- That `volume` changes what is heard on Android WebView and WebView2: the page proves only
  that the element's volume changed (`volumeApplied`), not the sound.
