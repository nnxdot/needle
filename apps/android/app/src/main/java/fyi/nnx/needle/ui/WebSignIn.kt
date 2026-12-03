package fyi.nnx.needle.ui

import android.annotation.SuppressLint
import android.graphics.Color
import android.net.Uri
import android.os.Bundle
import android.util.TypedValue
import android.view.Gravity
import android.view.ViewGroup
import android.webkit.CookieManager
import android.webkit.WebChromeClient
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebSettings
import android.webkit.WebStorage
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.Button
import android.widget.LinearLayout
import android.widget.TextView
import androidx.activity.ComponentActivity
import androidx.activity.OnBackPressedCallback
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.Logout
import androidx.compose.material.icons.rounded.AccountCircle
import androidx.compose.material.icons.rounded.Sync
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import androidx.webkit.ProfileStore
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature
import fyi.nnx.needle.NeedleApp
import fyi.nnx.needle.core.CatalogueSource
import fyi.nnx.needle.core.WebSignIn
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/*
 * A source's sign-in on the service's own web page (the core's `WebSignIn`; the YouTube Music
 * plugin's Google sign-in): the service's page in a window of Needle's, its cookies handed to
 * the plugin when the window reaches the done page. The listener never sees a cookie, and none
 * is ever logged, kept, or shown.
 *
 * The window keeps its own cookies and storage: a web profile of its own when this phone's
 * WebView has profiles, else the app's one store, whose cookies of the source's sites are
 * cleared before and after. The sign-in under way lives here, not in the window or a service:
 * a turn, a fold, or Needle's screen going behind the window never ends it (the lesson of
 * Apple Music's window, 41ee8ee0).
 */
object WebSignIns {
    /** What a source's account row shows while it signs in, and why the last one did not work. */
    data class State(
        /** A sign-in is under way (the window is open, or the plugin is being given it). */
        val signingIn: Boolean = false,
        /** The window is on the screen. */
        val windowOpen: Boolean = false,
        /** Why the last sign-in did not work, in plain words (the core's own line first). */
        val line: String? = null,
    )

    private val _states = MutableStateFlow<Map<String, State>>(emptyMap())
    val states: StateFlow<Map<String, State>> = _states

    /** Debug builds only: made-up pages for made-up hosts (a test with no real service). */
    @Volatile var testPages: ((Uri) -> WebResourceResponse?)? = null

    /** The sign-in under way (main thread only). */
    internal class Running(val source: String, val name: String, val web: WebSignIn, val seen: ULong) {
        @Volatile var handedOver = false
    }

    internal var running: Running? = null
        private set

    private val main = android.os.Handler(android.os.Looper.getMainLooper())

    private fun set(id: String, change: (State) -> State) = _states.update { it + (id to change(it[id] ?: State())) }

    /** "Sign in…": the service's page in Needle's window. Main thread. */
    fun start(source: CatalogueSource) {
        val web = source.webSignIn ?: return
        if (running != null) return
        val run = Running(source.id, source.name, web, source.accountChanges)
        running = run
        set(source.id) { State(signingIn = true) }
        // A fresh window: nothing of an earlier sign-in (or another account) is in it.
        CookieJar.clear(source.id, web)
        val app = NeedleApp.instance
        val opened = runCatching {
            app.startActivity(
                android.content.Intent(app, WebSignInActivity::class.java)
                    .addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK or android.content.Intent.FLAG_ACTIVITY_NO_ANIMATION),
            )
        }.isSuccess
        if (!opened) {
            finish(run, "The sign-in window could not open. Try again.")
            return
        }
        // Android opens no window for an app in the background: no window in 10 s, no sign-in.
        main.postDelayed({
            if (running === run && !(states.value[run.source]?.windowOpen ?: false) && !run.handedOver) {
                finish(run, "The sign-in window did not open. Try again.")
            }
        }, 10_000)
    }

    internal fun windowShown(run: Running) {
        if (running === run) set(run.source) { it.copy(windowOpen = true) }
    }

    /**
     * The window reached the done page: its cookies of the cookie site (`name=value; …`) and the
     * account's number. Handed to the plugin; then the window's cookies and storage go.
     */
    internal fun done(run: Running, cookies: String, authUser: String?, pageValues: Map<String, String> = emptyMap()) {
        if (running !== run || run.handedOver) return
        run.handedOver = true
        set(run.source) { it.copy(windowOpen = false) }
        // The window goes now; the row says "Signing in…" while the plugin is given it.
        WebSignInActivity.closeFor(run)
        val fields = HashMap<String, String>()
        fields["cookies"] = cookies
        authUser?.let { fields["auth_user"] = it }
        // The done page's own values (`page_values`: the channel, the account's number); a page
        // `auth_user` wins over the link's. The core checks each and hides them in logs.
        fields.putAll(pageValues)
        NeedleApp.instance.scope.launch(Dispatchers.Main) {
            // The number to see go up, read now (the list the row was drawn from may be older).
            val seen = withContext(Dispatchers.IO) {
                runCatching { NeedleApp.instance.core.catalogueSources() }.getOrNull()?.firstOrNull { it.id == run.source }?.accountChanges
            } ?: run.seen
            val asked = withContext(Dispatchers.IO) { runCatching { NeedleApp.instance.core.sourceSignIn(run.source, fields) } }
            fields.clear()
            CookieJar.clear(run.source, run.web)
            if (asked.isFailure) {
                finish(run, "${run.name} did not take the sign-in. Try again.")
                return@launch
            }
            // The plugin's answer: `account_changes` goes up, with `signed_in` or `sign_in_error`.
            var after: CatalogueSource? = null
            for (i in 0 until 60) {
                delay(500)
                after = withContext(Dispatchers.IO) { runCatching { NeedleApp.instance.core.catalogueSources() }.getOrNull() }
                    ?.firstOrNull { it.id == run.source }
                    ?.takeIf { it.accountChanges != seen }
                if (after != null) break
            }
            Sources.refresh()
            finish(
                run,
                when {
                    after == null -> "${run.name} did not answer the sign-in. Try again."
                    after.signInError != null -> after.signInError
                    after.signedIn -> null
                    else -> "${run.name} did not take the sign-in. Try again."
                },
            )
        }
    }

    /** The window closed before the done page (Close, Back, or Android closed it). */
    internal fun closed(run: Running) {
        if (running !== run || run.handedOver) return
        CookieJar.clear(run.source, run.web)
        finish(run, "The sign-in window closed before the sign-in was done.")
    }

    /** Google refused the window ("This browser or app may not be secure"). */
    internal fun refused(run: Running) {
        if (running !== run || run.handedOver) return
        CookieJar.clear(run.source, run.web)
        finish(run, "Google did not allow a sign-in in this window (\"This browser or app may not be secure\").")
    }

    private fun finish(run: Running, line: String?) {
        if (running === run) running = null
        set(run.source) { State(line = line) }
        WebSignInActivity.closeFor(run)
    }

    /** "Sign out": the plugin forgets the account; the window's cookies go again. */
    fun signOut(source: CatalogueSource) {
        val web = source.webSignIn
        set(source.id) { State() }
        NeedleApp.instance.scope.launch(Dispatchers.Main) {
            withContext(Dispatchers.IO) { runCatching { NeedleApp.instance.core.sourceSignOut(source.id) } }
            if (web != null) CookieJar.clear(source.id, web)
            // Read until the plain Home is the core's answer (account_changes goes up).
            for (i in 0 until 20) {
                delay(300)
                val now = withContext(Dispatchers.IO) { runCatching { NeedleApp.instance.core.catalogueSources() }.getOrNull() }
                    ?.firstOrNull { it.id == source.id }
                if (now == null || now.accountChanges != source.accountChanges) break
            }
            Sources.refresh()
        }
    }
}

/**
 * The window's cookies and web storage: a web profile of the source's own where this phone's
 * WebView has profiles (nothing in it is shared with Apple Music's player or another source);
 * else the app's one store, where only the cookies of the source's sites are cleared. Main
 * thread only (WebView's rule).
 */
internal object CookieJar {
    val profiles: Boolean get() = WebViewFeature.isFeatureSupported(WebViewFeature.MULTI_PROFILE)

    fun profileName(source: String) = "sign-in-" + source.filter { it.isLetterOrDigit() || it == '-' }

    fun cookies(source: String): CookieManager =
        if (profiles) ProfileStore.getInstance().getOrCreateProfile(profileName(source)).cookieManager
        else CookieManager.getInstance()

    private fun storage(source: String): WebStorage? =
        if (profiles) ProfileStore.getInstance().getOrCreateProfile(profileName(source)).webStorage else null

    /** The cookie site's cookies as one `Cookie:` text, HttpOnly ones too. */
    fun read(source: String, web: WebSignIn): String? = cookies(source).getCookie(web.cookieSite)?.takeIf { it.isNotBlank() }

    fun clear(source: String, web: WebSignIn) {
        runCatching {
            val jar = cookies(source)
            if (profiles) {
                jar.removeAllCookies(null)
                storage(source)?.deleteAllData()
            } else {
                // The app's own store: only the sign-in's sites (Apple Music's player keeps its own).
                listOf(web.cookieSite, web.startUrl, web.doneUrl).mapNotNull { runCatching { Uri.parse(it) }.getOrNull() }
                    .mapNotNull { u -> u.host?.let { "https://$it" } }
                    .distinct()
                    .forEach { site -> expire(jar, site) }
            }
            jar.flush()
        }
    }

    /** Every cookie the store gives for `site`, set again already expired (each domain it may have). */
    private fun expire(jar: CookieManager, site: String) {
        val host = Uri.parse(site).host ?: return
        val names = jar.getCookie(site)?.split(';')?.mapNotNull { it.substringBefore('=').trim().ifEmpty { null } }.orEmpty()
        val parts = host.split('.')
        val domains = (0 until (parts.size - 1).coerceAtLeast(1)).map { parts.drop(it).joinToString(".") }
        names.forEach { name ->
            jar.setCookie(site, "$name=; Max-Age=0; Path=/")
            domains.forEach { d -> jar.setCookie(site, "$name=; Max-Age=0; Path=/; Domain=.$d") }
        }
    }
}

/** Whether `url` is the done page: the same scheme and host as `done`, and a path that starts with its. */
internal fun isDonePage(url: String?, done: String): Boolean {
    val u = runCatching { Uri.parse(url ?: return false) }.getOrNull() ?: return false
    val d = runCatching { Uri.parse(done) }.getOrNull() ?: return false
    if (!u.scheme.equals(d.scheme, ignoreCase = true) || !u.host.equals(d.host, ignoreCase = true)) return false
    return (u.path ?: "/").ifEmpty { "/" }.startsWith((d.path ?: "/").ifEmpty { "/" })
}

/**
 * Whether a `Cookie:` text (`name=value; name=value`) holds the cookie `name` with a value: the
 * core's `done_cookie`, the service's own session cookie. A blank `name`: any text will do (the
 * address alone says done).
 */
internal fun hasCookie(text: String?, name: String): Boolean {
    if (text.isNullOrBlank()) return false
    if (name.isBlank()) return true
    return text.split(';').any { part ->
        val at = part.indexOf('=')
        at > 0 && part.substring(0, at).trim() == name && part.substring(at + 1).isNotBlank()
    }
}

/**
 * Why the last sign-in of `source` did not work, for the listener wherever they are (Settings'
 * Account row, the Home line): Needle's own line, else the core's `sign_in_error`; none while a
 * new try is under way.
 */
internal fun signInLine(source: CatalogueSource, state: WebSignIns.State?): String? =
    if (state?.signingIn == true) null else state?.line ?: source.signInError

/** The account's number from a link's `authuser=<n>` (digits only), or null. */
internal fun authUserOf(url: String?): String? =
    runCatching { Uri.parse(url ?: return null).getQueryParameter("authuser") }.getOrNull()?.takeIf { it.isNotEmpty() && it.all(Char::isDigit) }

/** A link's host, lower case (java.net.URI: no Android, so the unit tests read it too). */
internal fun hostOf(url: String?): String? =
    runCatching { java.net.URI(url ?: return null).host }.getOrNull()?.lowercase()?.ifEmpty { null }

/**
 * The registrable domain of a host: its last two labels ("accounts.google.com" is
 * "google.com"), three under a two-letter country's "co", "com", "org" … ("x.co.uk"), and an
 * address (127.0.0.1) itself.
 */
internal fun registrableDomain(host: String): String {
    val h = host.lowercase().trimEnd('.')
    if (h.all { it.isDigit() || it == '.' } || h.contains(':')) return h
    val parts = h.split('.')
    if (parts.size <= 2) return h
    val second = parts[parts.size - 2]
    val wide = parts.last().length == 2 && second in setOf("co", "com", "org", "net", "ac", "gov", "edu", "ne", "or")
    return parts.takeLast(if (wide) 3 else 2).joinToString(".")
}

/** Whether `host` is `domain` or under it. */
internal fun isUnder(host: String?, domain: String): Boolean {
    val h = host?.lowercase() ?: return false
    return h == domain || h.endsWith(".$domain")
}

/**
 * Whether a new window (a popup, `window.open`, a `target=_blank` link) may load in the sign-in
 * window: https, and its host under the registrable domain of the start page or of the cookie
 * site (for YouTube Music: google.com, youtube.com). Any other new window is refused.
 */
internal fun trustedNewWindow(url: String?, startUrl: String, cookieSite: String): Boolean {
    if (url == null || !url.startsWith("https://", ignoreCase = true)) return false
    val host = hostOf(url) ?: return false
    return listOf(startUrl, cookieSite).mapNotNull { hostOf(it) }.any { isUnder(host, registrableDomain(it)) }
}

/** Whether `url` is a page of the cookie site's own domain (e.g. www.youtube.com for music.youtube.com). */
internal fun nextToDone(url: String?, cookieSite: String): Boolean {
    if (url == null || !url.startsWith("https://", ignoreCase = true)) return false
    val site = hostOf(cookieSite) ?: return false
    return isUnder(hostOf(url), registrableDomain(site))
}

private val pageField = Regex("^[A-Za-z0-9_]{1,32}$")
private val pagePath = Regex("^[A-Za-z_$][A-Za-z0-9_$]*(\\.[A-Za-z_$][A-Za-z0-9_$]*){0,7}$")
private val pageValue = Regex("^[A-Za-z0-9|.:_-]{1,256}$")

/** The core's `page_values` the window may read: plain field names, dotted names only, at most 4. */
internal fun usablePageValues(values: Map<String, String>): Map<String, String> =
    values.entries.filter { pageField.matches(it.key) && pagePath.matches(it.value) }.take(4).associate { it.key to it.value }

/**
 * The one small script that reads the done page's values: it walks `window`'s properties by the
 * dotted names (nothing is called or evaluated), keeps a string or number of the core's
 * characters, and answers `field=value,field=value` (neither `=` nor `,` can be in a value).
 * Null when there is nothing to read.
 */
internal fun pageValuesScript(values: Map<String, String>): String? {
    val use = usablePageValues(values)
    if (use.isEmpty()) return null
    // Every name was checked above: letters, digits, `_` and `$` only, so the list is plain text.
    val list = use.entries.joinToString(",") { "['${it.key}','${it.value}']" }
    return "(function(){var o=[];var p=[$list];for(var i=0;i<p.length;i++){var v=window;var n=p[i][1].split('.');" +
        "for(var j=0;j<n.length&&v!==null&&v!==undefined;j++){v=v[n[j]];}" +
        "if(typeof v==='number'){v=String(v);}" +
        "if(typeof v==='string'&&/^[A-Za-z0-9|.:_-]{1,256}$/.test(v)){o.push(p[i][0]+'='+v);}}" +
        "return o.join(',');})()"
}

/** The script's answer (WebView gives it as a JSON string) as the fields read; anything odd is left out. */
internal fun parsePageValues(answer: String?): Map<String, String> {
    val text = answer?.trim()?.removeSurrounding("\"") ?: return emptyMap()
    if (text.isEmpty() || text == "null") return emptyMap()
    return text.split(',').mapNotNull { part ->
        val at = part.indexOf('=')
        if (at <= 0) return@mapNotNull null
        val k = part.substring(0, at)
        val v = part.substring(at + 1)
        if (pageField.matches(k) && pageValue.matches(v)) k to v else null
    }.toMap()
}

/**
 * The sign-in window: the service's page, a title, Finish sign-in (once its session cookie is
 * there), and Close. Its settings follow Metrolist's (the phone's own WebView user agent,
 * JavaScript and web storage on, zoom, no files, no mixed content); only https pages load in it.
 * A new window to the service's own domains loads here, in the same window (YouTube's channel
 * picker opens one); any other is refused. The done page counts on a page load and on a
 * single-page change of address.
 */
class WebSignInActivity : ComponentActivity() {
    companion object {
        private var current: java.lang.ref.WeakReference<WebSignInActivity>? = null

        /** The sign-in ended: its window goes. */
        internal fun closeFor(run: WebSignIns.Running) {
            current?.get()?.takeIf { it.signIn === run }?.let { it.ending = true; it.finish() }
        }
    }

    private var signIn: WebSignIns.Running? = null
    private var web: WebView? = null
    private var ending = false
    /** "Finish signing in on <service>'s own page": on the done page without its session cookie. */
    private var hint: TextView? = null
    /** "Finish sign-in": once the session cookie is there (the listener's own way out). */
    private var finishButton: Button? = null
    private val ticker = android.os.Handler(android.os.Looper.getMainLooper())
    /** When the address last changed (a load or a single-page change), and from where the window last went to the done page by itself. */
    private var movedAt = android.os.SystemClock.uptimeMillis()
    private var restedFrom: String? = null
    /** The done page's values are being read (a few tries, a second apart). */
    private var reading = false

    /** Once a second while the window is open: the done page, the page next to it, the button. */
    private val tick = object : Runnable {
        override fun run() {
            look()
            if (!ending && !isFinishing && signIn?.handedOver == false) ticker.postDelayed(this, 1000)
        }
    }

    private fun showHint(on: Boolean) {
        hint?.visibility = if (on) android.view.View.VISIBLE else android.view.View.GONE
    }

    /** The service's own session cookie (`done_cookie`) is on the cookie site. Never true without a done_cookie. */
    private fun sessionThere(r: WebSignIns.Running): Boolean =
        r.web.doneCookie.isNotBlank() && hasCookie(CookieJar.read(r.source, r.web), r.web.doneCookie)

    /** The address changed (a page load, or a single-page change). */
    private fun moved() {
        movedAt = android.os.SystemClock.uptimeMillis()
        look()
    }

    /**
     * Where the window is now: on the done page with its session, the values are read and it is
     * handed over; on the done page without it, the line; resting 3 s next to the done page
     * with the session (a channel's own page), the done page is loaded.
     */
    private fun look() {
        val w = web ?: return
        val r = signIn ?: return
        if (r.handedOver || isFinishing || ending) return
        val url = w.url
        val session = sessionThere(r)
        finishButton?.visibility = if (session && !reading) android.view.View.VISIBLE else android.view.View.GONE
        if (isDonePage(url, r.web.doneUrl)) {
            val text = CookieJar.read(r.source, r.web)
            if (text != null && hasCookie(text, r.web.doneCookie)) {
                showHint(false)
                readThenHand(w, 0)
            } else {
                showHint(r.web.doneCookie.isNotBlank())
            }
            return
        }
        showHint(false)
        if (session && nextToDone(url, r.web.cookieSite) && url != restedFrom &&
            android.os.SystemClock.uptimeMillis() - movedAt >= 3000
        ) {
            restedFrom = url
            w.loadUrl(r.web.doneUrl)
        }
    }

    /**
     * On the done page: the page's values (`page_values`, set by its script), tried at once and
     * then each second for up to 5 s; then the cookies and the values go to the plugin.
     */
    private fun readThenHand(w: WebView, attempt: Int) {
        val r = signIn ?: return
        if (r.handedOver || (reading && attempt == 0)) return
        reading = true
        finishButton?.visibility = android.view.View.GONE
        val wanted = usablePageValues(r.web.pageValues)
        val script = pageValuesScript(r.web.pageValues)
        if (script == null) return hand(w, emptyMap())
        w.evaluateJavascript(script) { answer ->
            if (r.handedOver || web == null) return@evaluateJavascript
            val got = parsePageValues(answer)
            if (got.keys.containsAll(wanted.keys) || attempt >= 5) {
                hand(w, got)
            } else {
                ticker.postDelayed({ if (web != null && isDonePage(web?.url, r.web.doneUrl)) readThenHand(w, attempt + 1) else reading = false }, 1000)
            }
        }
    }

    private fun hand(w: WebView, values: Map<String, String>) {
        val r = signIn ?: return
        val url = w.url
        val text = CookieJar.read(r.source, r.web)
        // Still on the done page, with its session: else nothing is handed over.
        if (!isDonePage(url, r.web.doneUrl) || text == null || !hasCookie(text, r.web.doneCookie)) {
            reading = false
            return
        }
        ticker.removeCallbacks(tick)
        w.stopLoading()
        WebSignIns.done(r, text, authUserOf(url), values)
    }

    @SuppressLint("SetJavaScriptEnabled")
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val r = WebSignIns.running
        if (r == null || r.handedOver) {
            finish()
            return
        }
        signIn = r
        current = java.lang.ref.WeakReference(this)
        val w = try {
            WebView(this)
        } catch (_: RuntimeException) {
            // No Android System WebView (or one being updated).
            ending = true
            finish()
            return
        }
        web = w
        if (CookieJar.profiles) WebViewCompat.setProfile(w, CookieJar.profileName(r.source))
        w.settings.apply {
            javaScriptEnabled = true
            domStorageEnabled = true
            mixedContentMode = WebSettings.MIXED_CONTENT_NEVER_ALLOW
            allowFileAccess = false
            allowContentAccess = false
            setSupportZoom(true)
            builtInZoomControls = true
            displayZoomControls = false
            setGeolocationEnabled(false)
            // New windows come to onCreateWindow (Metrolist's way), to load here or be refused.
            setSupportMultipleWindows(true)
            javaScriptCanOpenWindowsAutomatically = true
        }
        if (!CookieJar.profiles) CookieManager.getInstance().setAcceptThirdPartyCookies(w, true)
        w.webViewClient = Client(r)
        w.webChromeClient = object : WebChromeClient() {
            // Kept out of the system log: the pages' own lines are not Needle's to keep.
            override fun onConsoleMessage(consoleMessage: android.webkit.ConsoleMessage) = true

            /**
             * A new window: a stand-in window takes its first address; one of the service's own
             * domains loads in this window, any other is dropped. The stand-in is never shown.
             */
            override fun onCreateWindow(view: WebView, isDialog: Boolean, isUserGesture: Boolean, resultMsg: android.os.Message): Boolean {
                val stand = runCatching { WebView(this@WebSignInActivity) }.getOrNull() ?: return false
                if (CookieJar.profiles) runCatching { WebViewCompat.setProfile(stand, CookieJar.profileName(r.source)) }
                var taken = false
                fun take(url: String?) {
                    if (taken || url == null || url == "about:blank") return
                    taken = true
                    if (trustedNewWindow(url, r.web.startUrl, r.web.cookieSite)) w.loadUrl(url)
                    ticker.post { runCatching { stand.stopLoading(); stand.destroy() } }
                }
                stand.webViewClient = object : WebViewClient() {
                    override fun shouldOverrideUrlLoading(v: WebView, request: WebResourceRequest): Boolean {
                        take(request.url.toString())
                        return true
                    }

                    override fun onPageStarted(v: WebView, url: String?, favicon: android.graphics.Bitmap?) {
                        take(url)
                        v.stopLoading()
                    }
                }
                val transport = resultMsg.obj as? WebView.WebViewTransport ?: return false.also { stand.destroy() }
                transport.webView = stand
                resultMsg.sendToTarget()
                return true
            }
        }

        val dark = (resources.configuration.uiMode and android.content.res.Configuration.UI_MODE_NIGHT_MASK) ==
            android.content.res.Configuration.UI_MODE_NIGHT_YES
        val dp = { v: Int -> TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_DIP, v.toFloat(), resources.displayMetrics).toInt() }
        val title = TextView(this).apply {
            // The site, always: what the listener said yes to (the core's `host`).
            text = "Sign in to ${r.web.host.ifEmpty { Uri.parse(r.web.cookieSite).host ?: r.name }}"
            setTextColor(if (dark) Color.WHITE else Color.BLACK)
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 18f)
            gravity = Gravity.CENTER_VERTICAL
            maxLines = 1
            ellipsize = android.text.TextUtils.TruncateAt.END
        }
        // The listener's own way out once the service's session is there (Metrolist's "Complete
        // sign-in"): the done page, which finishes at once when it is already there.
        val finishNow = Button(this).apply {
            text = "Finish sign-in"
            visibility = android.view.View.GONE
            setOnClickListener {
                if (isDonePage(w.url, r.web.doneUrl)) look() else w.loadUrl(r.web.doneUrl)
            }
        }
        finishButton = finishNow
        val close = Button(this).apply {
            text = "Close"
            setOnClickListener { finish() }
        }
        val bar = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(dp(16), dp(4), dp(8), dp(4))
            addView(title, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
            addView(finishNow, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT))
            addView(close, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        }
        // Shown only on the done page while the service's own session is not there yet (its
        // Home opened, but it is not signed in): the listener finishes on that page.
        val finishLine = TextView(this).apply {
            text = "Finish signing in on ${r.name}'s own page"
            setTextColor(if (dark) Color.WHITE else Color.BLACK)
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 15f)
            setPadding(dp(16), dp(2), dp(16), dp(8))
            visibility = android.view.View.GONE
        }
        hint = finishLine
        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(if (dark) Color.rgb(0x20, 0x1E, 0x1D) else Color.WHITE)
            addView(bar, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
            addView(finishLine, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
            addView(w, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f))
        }
        ViewCompat.setOnApplyWindowInsetsListener(root) { v, insets ->
            val i = insets.getInsets(WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.ime() or WindowInsetsCompat.Type.displayCutout())
            v.setPadding(i.left, i.top, i.right, i.bottom)
            WindowInsetsCompat.CONSUMED
        }
        setContentView(root)
        onBackPressedDispatcher.addCallback(this, object : OnBackPressedCallback(true) {
            override fun handleOnBackPressed() {
                if (w.canGoBack()) w.goBack() else finish()
            }
        })
        WebSignIns.windowShown(r)
        w.loadUrl(r.web.startUrl)
        ticker.postDelayed(tick, 1000)
    }

    private inner class Client(private val r: WebSignIns.Running) : WebViewClient() {
        private fun https(url: String) = url.startsWith("https://", ignoreCase = true)

        override fun shouldInterceptRequest(view: WebView, request: WebResourceRequest): WebResourceResponse? =
            WebSignIns.testPages?.invoke(request.url)

        override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean {
            val url = request.url.toString()
            // Only the service's pages: no app links, no other schemes.
            return !https(url) && url != "about:blank"
        }

        // A single-page change of address (history.pushState) counts as much as a load.
        override fun doUpdateVisitedHistory(view: WebView, url: String?, isReload: Boolean) {
            if (r.handedOver || isFinishing) return
            // Next on the main thread, once the window's own address has the change.
            ticker.post { moved() }
        }

        override fun onPageFinished(view: WebView, url: String?) {
            if (r.handedOver || isFinishing) return
            moved()
            if (r.handedOver) return
            // Google's refusal of embedded windows.
            if (url?.contains("/signin/rejected") == true || url?.contains("disallowed_useragent") == true) {
                WebSignIns.refused(r)
                return
            }
            if (Uri.parse(url ?: "").host?.endsWith("google.com") == true) {
                view.evaluateJavascript("(document.body && document.body.innerText.indexOf('may not be secure') >= 0) ? 1 : 0") { found ->
                    if (found == "1") WebSignIns.refused(r)
                }
            }
        }

        override fun onRenderProcessGone(view: WebView, detail: android.webkit.RenderProcessGoneDetail): Boolean {
            finish()
            return true
        }
    }

    override fun onDestroy() {
        val r = signIn
        ticker.removeCallbacksAndMessages(null)
        if (current?.get() === this) current = null
        web?.let { w ->
            (w.parent as? ViewGroup)?.removeView(w)
            runCatching { w.stopLoading(); w.destroy() }
        }
        web = null
        // Closed by the listener (Close, Back) or by Android before the done page.
        if (r != null && isFinishing && !ending && !r.handedOver) WebSignIns.closed(r)
        super.onDestroy()
    }
}

// ---------- A source's account in Settings

/**
 * A source that signs in on its service's own page (Settings › Plugins › the plugin): signed
 * out, one row with Sign in… and one plain line about the risk; signed in, the account and
 * Sign out at the foot.
 */
@Composable
fun SourceAccount(pluginId: String) {
    val list by Sources.list.collectAsState()
    val source = list.firstOrNull { it.id == pluginId && it.webSignIn != null } ?: return
    val states by WebSignIns.states.collectAsState()
    val state = states[source.id] ?: WebSignIns.State()
    val line = signInLine(source, state)
    if (!source.signedIn) {
        Group("Account") {
            SettingRow(
                Icons.Rounded.AccountCircle, "Not signed in",
                when {
                    state.windowOpen -> "Finish in the sign-in window"
                    state.signingIn -> "Signing in…"
                    // The site the listener said yes to, for this plugin (the core's `host`).
                    else -> "Sign in to ${siteOf(source)} for ${source.name}"
                },
            ) {
                FilledTonalButton(enabled = !state.signingIn, onClick = { WebSignIns.start(source) }) {
                    Text(if (state.signingIn) "Signing in…" else "Sign in…")
                }
            }
        }
        Column(Modifier.padding(start = Edge, end = 16.dp, bottom = 8.dp)) {
            if (line != null) Text(line, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.error)
            if (isGoogle(source)) Text(
                "Google may limit an account that signs in here. A spare account is safer.",
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    } else {
        var askSignOut by remember { mutableStateOf(false) }
        // The account's playlists: how their sync goes (the core's one line), read again while
        // this shows (every few seconds while it syncs), and Sync now.
        val status = source.syncStatus
        val syncing = isSyncingLine(status)
        LaunchedEffect(source.id) {
            while (true) {
                Sources.refresh()
                delay(if (isSyncingLine(Sources.list.value.firstOrNull { it.id == source.id }?.syncStatus.orEmpty())) 3_000 else 15_000)
            }
        }
        Group("Account") {
            SettingRow(Icons.Rounded.AccountCircle, "Signed in", "Home, search and the heart use your account")
            if (source.canEditPlaylists || status.isNotEmpty()) {
                Divider()
                SettingRow(Icons.Rounded.Sync, "Playlists", syncSummary(status).first) {
                    if (source.canEditPlaylists) FilledTonalButton(enabled = !syncing, onClick = { syncPlaylistsNow(source) }) { Text("Sync now") }
                }
            }
            Divider()
            SettingRow(
                Icons.AutoMirrored.Rounded.Logout, "Sign out", "Home and search go back to the plain ones",
                Modifier.clickable(role = androidx.compose.ui.semantics.Role.Button) { askSignOut = true },
                titleColor = MaterialTheme.colorScheme.error,
            )
        }
        syncSummary(status).second?.let { why ->
            Text(why, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(start = Edge, end = 16.dp, bottom = 8.dp))
        }
        if (askSignOut) {
            GlassAlertDialog(
                onDismissRequest = { askSignOut = false },
                title = { Text("Sign out of ${source.name}?") },
                text = { Text("Needle forgets the account. You can sign in again at any time.") },
                confirmButton = {
                    TextButton(onClick = { askSignOut = false; WebSignIns.signOut(source) }) { Text("Sign out", color = MaterialTheme.colorScheme.error) }
                },
                dismissButton = { TextButton(onClick = { askSignOut = false }) { Text("Cancel") } },
            )
        }
    }
}

/**
 * The core's sync line for the Playlists row: the row keeps a short line (two lines at most,
 * SETTINGS-STYLE.md); a failure's reason and when Needle tries again go under the group.
 * "Playlist sync failed: <why>. Needle tries again in 5 min." is ("Playlist sync failed",
 * "<why>. Needle tries again in 5 min.").
 */
internal fun syncSummary(status: String): Pair<String?, String?> {
    if (status.isBlank()) return null to null
    val failed = "Playlist sync failed"
    if (status.startsWith("$failed:")) return failed to status.removePrefix("$failed:").trim().ifEmpty { null }
    return status to null
}

/** Whether the core's sync line says a sync is under way ("Syncing playlists…"). */
internal fun isSyncingLine(status: String): Boolean = status.startsWith("Syncing")

/** Sync now: the core starts it and returns at once; its refusal is its plain line. */
private fun syncPlaylistsNow(source: CatalogueSource) {
    NeedleApp.instance.scope.launch(Dispatchers.Main) {
        withContext(Dispatchers.IO) { runCatching { NeedleApp.instance.core.sourceSyncPlaylists(source.id) } }
            .onFailure { showMessage(it.message?.ifBlank { null } ?: "The playlists of ${source.name} could not sync now.") }
        Sources.refresh()
    }
}

/** The site a source signs in to: the core's `host`, else the cookie site's. */
private fun siteOf(source: CatalogueSource): String {
    val web = source.webSignIn ?: return source.name
    return web.host.ifEmpty { runCatching { Uri.parse(web.cookieSite).host }.getOrNull() ?: source.name }
}

/** A sign-in on Google's pages (the risk line is about Google only). */
private fun isGoogle(source: CatalogueSource): Boolean {
    val web = source.webSignIn ?: return false
    return listOf(web.startUrl, web.cookieSite).any { link ->
        val host = runCatching { Uri.parse(link).host }.getOrNull().orEmpty()
        host == "google.com" || host.endsWith(".google.com") || host == "youtube.com" || host.endsWith(".youtube.com")
    }
}

/** A source's sign-in under way or its account changed: the key that throws away its pages. */
@Composable
fun accountKey(source: String): ULong {
    val list by Sources.list.collectAsState()
    return list.firstOrNull { it.id == source }?.accountChanges ?: 0uL
}

/** All sources' account changes, for what asks every source (Search). */
@Composable
fun accountsKey(): List<Pair<String, ULong>> {
    val list by Sources.list.collectAsState()
    return list.map { it.id to it.accountChanges }
}
