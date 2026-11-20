package fyi.nnx.needle.applemusic

import android.annotation.SuppressLint
import android.content.Context
import android.content.MutableContextWrapper
import android.os.Handler
import android.os.Looper
import android.os.Message
import android.os.SystemClock
import android.view.ViewGroup
import android.webkit.ConsoleMessage
import android.webkit.CookieManager
import android.webkit.GeolocationPermissions
import android.webkit.JavascriptInterface
import android.webkit.JsPromptResult
import android.webkit.JsResult
import android.webkit.PermissionRequest
import android.webkit.RenderProcessGoneDetail
import android.webkit.WebChromeClient
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebSettings
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.webkit.WebViewAssetLoader
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature
import kotlinx.coroutines.channels.BufferOverflow
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import java.io.ByteArrayInputStream

/**
 * What the player knows now: the hooks Needle's playback service reads (state, position,
 * duration) and the facts a test screen shows.
 */
data class AppleMusicStatus(
    /** The page is loaded (`configure` can go). */
    val pageLoaded: Boolean = false,
    /** The page answered `ready`. */
    val ready: Boolean = false,
    val authorized: Boolean = false,
    val storefront: String = "",
    /** The copy protection MusicKit chose (such as `com.widevine.alpha`); empty if none. */
    val keySystem: String = "",
    val musicKitVersion: String = "",
    /** The loaded song, or `null` when nothing is loaded. */
    val songId: String? = null,
    val state: AppleMusicPlayState? = null,
    /** True when Apple plays only a 30-second preview. */
    val preview: Boolean = false,
    /** Seconds, at [positionAt]. */
    val position: Double = 0.0,
    /** [SystemClock.elapsedRealtime] when [position] was told: add the time since, while playing. */
    val positionAt: Long = 0L,
    /** Seconds; 0 while unknown. */
    val duration: Double = 0.0,
    val lastError: AppleMusicEvent.Error? = null,
    val signInOpen: Boolean = false,
    /** The volume Needle last asked for (0 to 1). */
    val volumeAsked: Double = 1.0,
    /**
     * The volume really in force, as the page last told it; `null` before the first song.
     * After a volume other than 1, `applied == false` means this player cannot set its volume.
     */
    val volume: AppleMusicVolume? = null,
) {
    /** The position now, counted on from the last `time` while playing. */
    fun positionNow(now: Long = SystemClock.elapsedRealtime()): Double =
        if (state == AppleMusicPlayState.PLAYING) position + (now - positionAt).coerceAtLeast(0) / 1000.0 else position
}

/**
 * Apple Music's player on Android: Needle's Apple Music player page
 * (assets/apple-music-player, copied into the APK when it is built) in an Android WebView that
 * is never shown. The page loads Apple's MusicKit on the Web from Apple's server and plays
 * with Widevine; this class drives it with the page's messages (PROTOCOL.md).
 *
 * The web view keeps playing with the screen off and the app in the background because:
 * - it is made with the application's context and never put in a window, so no activity's
 *   life pauses it (a web view that is not in a window counts as shown to Chromium); and it
 *   is never given `onPause` or `pauseTimers`, which would stop it (pauseTimers stops every web
 *   view of the app: nothing in Needle may call it);
 * - its page process keeps an important priority even when nothing shows it
 *   ([WebView.setRendererPriorityPolicy]);
 * - the owner of this object runs a media foreground service while it plays, so Android
 *   neither freezes nor stops the app, and holds the audio focus and the locks
 *   ([AppleMusicFocus]).
 *
 * Every method may be called from any thread; the work is done on the main thread. The Music
 * User Token comes out in [AppleMusicEvent.Authorized] and goes back in [configure]: this class
 * keeps it nowhere.
 */
class AppleMusicWebPlayer(context: Context, private val options: Options = Options()) {
    data class Options(
        /** Takes "; wv" out of the web view's user agent (for a sign-in page that refuses web views). */
        val removeWebViewMark: Boolean = false,
    )

    private val app = context.applicationContext
    private val main = Handler(Looper.getMainLooper())

    private val _events = MutableSharedFlow<AppleMusicEvent>(extraBufferCapacity = 256, onBufferOverflow = BufferOverflow.DROP_OLDEST)

    /** The page's messages and the host's own events, in order. */
    val events: SharedFlow<AppleMusicEvent> = _events.asSharedFlow()

    private val _status = MutableStateFlow(AppleMusicStatus())

    /** What the player knows now. */
    val status: StateFlow<AppleMusicStatus> = _status.asStateFlow()

    private var web: WebView? = null
    private var pageLoaded = false
    private var started = false
    private var released = false

    /** Messages given before the page finished loading, sent once it has. */
    private val waiting = ArrayDeque<String>()

    private var signIn: WebView? = null

    private val loader by lazy {
        val assets = WebViewAssetLoader.AssetsPathHandler(app)
        WebViewAssetLoader.Builder()
            .setDomain(AppleMusicProtocol.HOST)
            .setHttpAllowed(false)
            .addPathHandler("/") { path ->
                val file = path.ifEmpty { "index.html" }
                if (file.contains("..")) null else assets.handle("$ASSET_FOLDER/$file")
            }
            .build()
    }

    /** Makes the web view and loads the page. Then wait for [AppleMusicEvent.PageLoaded]. */
    fun start() = onMain {
        if (started || released) return@onMain
        started = true
        create()
    }

    fun configure(developerToken: String, userToken: String?, storefront: String?, appName: String, appBuild: String) =
        send(AppleMusicProtocol.configure(developerToken, userToken, storefront, appName, appBuild))

    /** Opens Apple's sign-in (in [AppleMusicSignInActivity]). Call it while Needle is in front. */
    fun authorize() = send(AppleMusicProtocol.authorize())
    fun unauthorize() = send(AppleMusicProtocol.unauthorize())

    fun load(id: String, kind: AppleMusicSongKind = AppleMusicSongKind.SONG, startAt: Double? = null, allowPreview: Boolean = false) =
        send(AppleMusicProtocol.load(id, kind, startAt, allowPreview))

    fun play() = send(AppleMusicProtocol.play())
    fun pause() = send(AppleMusicProtocol.pause())
    fun seek(seconds: Double) = send(AppleMusicProtocol.seek(seconds))

    /** Apple's player volume, 0 to 1. What is really in force comes back in [AppleMusicStatus.volume]. */
    fun setVolume(value: Double) {
        val v = if (value.isFinite()) value.coerceIn(0.0, 1.0) else 1.0
        _status.update { it.copy(volumeAsked = v) }
        send(AppleMusicProtocol.volume(v))
    }
    fun stop() = send(AppleMusicProtocol.stop())

    /** Stops and throws the web view away. The object cannot start again. */
    fun release() = onMain {
        if (released) return@onMain
        released = true
        waiting.clear()
        closeSignIn()
        web?.let { w ->
            runCatching { w.evaluateJavascript(AppleMusicProtocol.script(AppleMusicProtocol.stop()), null) }
            destroy(w)
        }
        web = null
        pageLoaded = false
        _status.value = AppleMusicStatus()
    }

    /** The Android System WebView's package and version, such as "com.google.android.webview 142.0.7444.0". */
    fun webViewVersion(): String =
        WebViewCompat.getCurrentWebViewPackage(app)?.let { "${it.packageName} ${it.versionName}" } ?: "none"

    // -------------------------------------------------------------------------------------

    private fun onMain(block: () -> Unit) {
        if (Looper.myLooper() == Looper.getMainLooper()) block() else main.post(block)
    }

    private fun send(json: String) = onMain {
        if (released) return@onMain
        val w = web
        if (w == null || !pageLoaded) {
            // Before the page is there: kept, in order, and sent when it is.
            if (waiting.size < 64) waiting.addLast(json)
            return@onMain
        }
        w.evaluateJavascript(AppleMusicProtocol.script(json), null)
    }

    private fun emit(event: AppleMusicEvent) {
        _events.tryEmit(event)
    }

    /** One message from the page (on the main thread). */
    private fun received(json: String) {
        if (released) return
        val event = AppleMusicProtocol.parse(json) ?: return
        _status.update { s ->
            when (event) {
                is AppleMusicEvent.Ready -> s.copy(
                    ready = true,
                    authorized = event.authorized,
                    storefront = event.storefront,
                    keySystem = event.keySystem,
                    musicKitVersion = event.musicKitVersion,
                    volume = event.volume ?: s.volume,
                )
                is AppleMusicEvent.Authorized -> s.copy(authorized = true, storefront = event.storefront.ifEmpty { s.storefront })
                AppleMusicEvent.SignedOut -> s.copy(authorized = false)
                is AppleMusicEvent.State -> {
                    val newSong = event.id != s.songId
                    s.copy(
                        songId = event.id,
                        state = event.state,
                        preview = if (event.state == AppleMusicPlayState.PLAYING) event.preview else s.preview && !newSong,
                        position = if (newSong) 0.0 else s.positionNow(),
                        positionAt = SystemClock.elapsedRealtime(),
                        duration = if (newSong) 0.0 else s.duration,
                        keySystem = event.keySystem ?: s.keySystem,
                        volume = event.volume ?: s.volume,
                    )
                }
                is AppleMusicEvent.Time -> s.copy(
                    position = event.position,
                    positionAt = SystemClock.elapsedRealtime(),
                    duration = event.duration,
                    volume = event.volume ?: s.volume,
                )
                is AppleMusicEvent.Error -> s.copy(lastError = event)
                else -> s
            }
        }
        emit(event)
    }

    @SuppressLint("SetJavaScriptEnabled")
    private fun settings(w: WebView, popup: Boolean) {
        w.settings.apply {
            javaScriptEnabled = true
            domStorageEnabled = true
            mediaPlaybackRequiresUserGesture = false
            allowFileAccess = false
            allowContentAccess = false
            mixedContentMode = WebSettings.MIXED_CONTENT_NEVER_ALLOW
            setGeolocationEnabled(false)
            // MusicKit opens Apple's sign-in with window.open, after a promise, not in a tap.
            setSupportMultipleWindows(!popup)
            javaScriptCanOpenWindowsAutomatically = !popup
            if (options.removeWebViewMark) userAgentString = userAgentString.replace("; wv)", ")").replace("; wv", "")
        }
        // As in WebView2: Apple's pages may set cookies for each other.
        CookieManager.getInstance().apply {
            setAcceptCookie(true)
            setAcceptThirdPartyCookies(w, true)
        }
    }

    private fun create() {
        val w = try {
            WebView(MutableContextWrapper(app))
        } catch (e: RuntimeException) {
            // No Android System WebView, or one being updated (MissingWebViewPackageException).
            emit(AppleMusicEvent.NoWebView(e.javaClass.simpleName))
            return
        }
        web = w
        pageLoaded = false
        settings(w, popup = false)
        // The page process stays important when nothing shows it: Android keeps it as it
        // keeps the app.
        w.setRendererPriorityPolicy(WebView.RENDERER_PRIORITY_IMPORTANT, false)
        w.isFocusable = false
        w.isFocusableInTouchMode = false
        w.webViewClient = PageClient()
        w.webChromeClient = PageChrome()
        if (WebViewFeature.isFeatureSupported(WebViewFeature.WEB_MESSAGE_LISTENER)) {
            // window.NeedleHost.postMessage(json), for Needle's page only (main frame).
            WebViewCompat.addWebMessageListener(w, HOST_OBJECT, setOf(AppleMusicProtocol.ORIGIN)) { view, message, origin, isMainFrame, _ ->
                if (view === web && isMainFrame && AppleMusicProtocol.isPlayerPage(origin.toString())) {
                    message.data?.let(::received)
                }
            }
        } else {
            // An old web view: the plain bridge, taken only while Needle's page is loaded.
            w.addJavascriptInterface(OldBridge(w), HOST_OBJECT)
        }
        w.loadUrl(AppleMusicProtocol.PAGE)
    }

    private inner class OldBridge(private val owner: WebView) {
        @JavascriptInterface
        fun postMessage(json: String) {
            main.post {
                if (owner === web && AppleMusicProtocol.isPlayerPage(owner.url)) received(json)
            }
        }
    }

    private fun destroy(w: WebView) {
        runCatching {
            (w.parent as? ViewGroup)?.removeView(w)
            w.stopLoading()
            w.webChromeClient = null
            w.destroy()
        }
    }

    private fun blocked() = WebResourceResponse("text/plain", "utf-8", 403, "Refused", emptyMap(), ByteArrayInputStream(ByteArray(0)))

    private fun notFound() = WebResourceResponse("text/plain", "utf-8", 404, "Not found", emptyMap(), ByteArrayInputStream(ByteArray(0)))

    /** The hidden page's guard: it stays on Needle's page; Apple's servers are only fetched. */
    private inner class PageClient : WebViewClient() {
        override fun shouldInterceptRequest(view: WebView, request: WebResourceRequest): WebResourceResponse? {
            val url = request.url
            if (AppleMusicProtocol.isPlayerPage(url.toString())) return loader.shouldInterceptRequest(url) ?: notFound()
            // The page itself never goes anywhere else.
            if (request.isForMainFrame) return blocked()
            return null
        }

        override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean {
            val url = request.url.toString()
            val ok = if (request.isForMainFrame) AppleMusicProtocol.isPlayerPage(url) else AppleMusicProtocol.isPlayerPage(url) || AppleMusicProtocol.isAppleSignIn(url)
            if (!ok) main.post { emit(AppleMusicEvent.Refused(AppleMusicProtocol.hostOf(url))) }
            return !ok
        }

        override fun onPageStarted(view: WebView, url: String?, favicon: android.graphics.Bitmap?) {
            if (view !== web) return
            if (pageLoaded) {
                // The page loads again: it forgot everything.
                pageLoaded = false
                _status.value = AppleMusicStatus()
            }
        }

        override fun onPageFinished(view: WebView, url: String?) {
            if (view !== web || released || pageLoaded || !AppleMusicProtocol.isPlayerPage(url)) return
            pageLoaded = true
            _status.update { it.copy(pageLoaded = true) }
            emit(AppleMusicEvent.PageLoaded)
            while (waiting.isNotEmpty()) view.evaluateJavascript(AppleMusicProtocol.script(waiting.removeFirst()), null)
        }

        override fun onRenderProcessGone(view: WebView, detail: RenderProcessGoneDetail): Boolean {
            // Without this, Android ends the whole app. The web view is dead: a new one loads.
            if (view !== web) {
                destroy(view)
                return true
            }
            closeSignIn()
            destroy(view)
            web = null
            pageLoaded = false
            waiting.clear()
            _status.value = AppleMusicStatus()
            emit(AppleMusicEvent.PageGone(crashed = detail.didCrash()))
            if (!released) main.postDelayed({ if (!released && web == null) create() }, 1000)
            return true
        }
    }

    private inner class PageChrome : WebChromeClient() {
        override fun onPermissionRequest(request: PermissionRequest) {
            // Widevine's device id, for Needle's page only. Nothing else, ever.
            val ours = AppleMusicProtocol.isPlayerPage(request.origin?.toString())
            if (ours && PermissionRequest.RESOURCE_PROTECTED_MEDIA_ID in request.resources) {
                request.grant(arrayOf(PermissionRequest.RESOURCE_PROTECTED_MEDIA_ID))
            } else {
                request.deny()
            }
        }

        override fun onCreateWindow(view: WebView, isDialog: Boolean, isUserGesture: Boolean, resultMsg: Message): Boolean =
            openSignIn(resultMsg)

        // Kept out of the system log: MusicKit's own lines are not Needle's to keep.
        override fun onConsoleMessage(consoleMessage: ConsoleMessage) = true

        override fun onJsAlert(view: WebView, url: String?, message: String?, result: JsResult): Boolean = true.also { result.cancel() }
        override fun onJsConfirm(view: WebView, url: String?, message: String?, result: JsResult): Boolean = true.also { result.cancel() }
        override fun onJsPrompt(view: WebView, url: String?, message: String?, defaultValue: String?, result: JsPromptResult): Boolean =
            true.also { result.cancel() }
        override fun onJsBeforeUnload(view: WebView, url: String?, message: String?, result: JsResult): Boolean = true.also { result.confirm() }

        override fun onGeolocationPermissionsShowPrompt(origin: String?, callback: GeolocationPermissions.Callback) {
            callback.invoke(origin, false, false)
        }
    }

    // ---- Apple's sign-in window ----------------------------------------------------------

    /**
     * MusicKit's `window.open`: a second web view, in the same web view profile so that
     * `window.opener` works, shown in [AppleMusicSignInActivity]. It may only show Apple's
     * https pages; the page's `window.close()` closes it.
     */
    private fun openSignIn(resultMsg: Message): Boolean {
        if (released || signIn != null) return false
        val transport = resultMsg.obj as? WebView.WebViewTransport ?: return false
        val child = try {
            WebView(MutableContextWrapper(app))
        } catch (_: RuntimeException) {
            return false
        }
        settings(child, popup = true)
        child.webViewClient = SignInClient()
        child.webChromeClient = SignInChrome()
        signIn = child
        transport.webView = child
        resultMsg.sendToTarget()
        _status.update { it.copy(signInOpen = true) }
        emit(AppleMusicEvent.SignInWindow(open = true))
        AppleMusicSignInActivity.show(app, child) { if (signIn === child) closeSignIn() }
        // Android does not start a window for an app in the background: then the sign-in
        // window never shows, and is closed rather than left waiting.
        main.postDelayed({ if (signIn === child && !AppleMusicSignInActivity.isShowing(child)) closeSignIn() }, 5000)
        return true
    }

    private fun closeSignIn() {
        val child = signIn ?: return
        signIn = null
        AppleMusicSignInActivity.dismiss(child)
        (child.context as? MutableContextWrapper)?.baseContext = app
        destroy(child)
        _status.update { it.copy(signInOpen = false) }
        emit(AppleMusicEvent.SignInWindow(open = false))
    }

    private fun refuseInSignIn(view: WebView, url: String) {
        main.post {
            emit(AppleMusicEvent.Refused(AppleMusicProtocol.hostOf(url)))
            if (view === signIn) closeSignIn()
        }
    }

    private fun signInAllows(url: String) = url == "about:blank" || AppleMusicProtocol.isAppleSignIn(url)

    private inner class SignInClient : WebViewClient() {
        override fun shouldInterceptRequest(view: WebView, request: WebResourceRequest): WebResourceResponse? {
            val url = request.url.toString()
            if (request.isForMainFrame && !signInAllows(url)) {
                refuseInSignIn(view, url)
                return blocked()
            }
            return null
        }

        override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean {
            val url = request.url.toString()
            if (!request.isForMainFrame) return !(url == "about:blank" || url.startsWith("https://"))
            if (signInAllows(url)) return false
            refuseInSignIn(view, url)
            return true
        }

        override fun onPageStarted(view: WebView, url: String?, favicon: android.graphics.Bitmap?) {
            if (url != null && !signInAllows(url)) {
                view.stopLoading()
                refuseInSignIn(view, url)
            }
        }

        override fun onRenderProcessGone(view: WebView, detail: RenderProcessGoneDetail): Boolean {
            if (view === signIn) closeSignIn() else destroy(view)
            return true
        }
    }

    private inner class SignInChrome : WebChromeClient() {
        override fun onCloseWindow(window: WebView) {
            if (window === signIn) closeSignIn()
        }

        // No further windows from Apple's page.
        override fun onCreateWindow(view: WebView, isDialog: Boolean, isUserGesture: Boolean, resultMsg: Message) = false

        override fun onPermissionRequest(request: PermissionRequest) = request.deny()

        override fun onConsoleMessage(consoleMessage: ConsoleMessage) = true

        override fun onGeolocationPermissionsShowPrompt(origin: String?, callback: GeolocationPermissions.Callback) {
            callback.invoke(origin, false, false)
        }
    }

    companion object {
        /** Where the page is in the APK's assets (copied there by Gradle). */
        const val ASSET_FOLDER = "apple-music-player"
        private const val HOST_OBJECT = "NeedleHost"
    }
}
