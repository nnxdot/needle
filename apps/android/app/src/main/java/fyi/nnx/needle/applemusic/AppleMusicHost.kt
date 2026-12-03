package fyi.nnx.needle.applemusic

import android.content.Context
import android.os.Handler
import android.os.Looper
import fyi.nnx.needle.BuildConfig
import fyi.nnx.needle.NeedleApp
import fyi.nnx.needle.NeedleLog
import fyi.nnx.needle.core.OutsideCan
import fyi.nnx.needle.core.OutsidePlayerHost
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** What the Apple Music row in Settings shows besides the core's own status. */
data class AppleMusicView(
    /** A sign-in is under way: Apple's window is open, or about to open. */
    val signingIn: Boolean = false,
    /** Apple's sign-in window is on the screen (before it, the page and the pass load). */
    val windowOpen: Boolean = false,
    /** The player could not start, in plain words. */
    val problem: String? = null,
)

/**
 * Apple Music's player in Needle (DESIGN parts 4 and 5): the hidden player page
 * ([AppleMusicWebPlayer]) and its audio focus ([AppleMusicFocus]), registered with the core as
 * the outside player "apple-music". The core drives it (load, play, pause, seek, volume, stop);
 * this passes the page's states and times back, so the notification, the lock screen, the
 * widgets, the watch and a car show and steer an Apple Music song as any other song.
 *
 * [PlaybackService] owns it: [start] when the service starts, [release] when it ends. The web
 * view itself starts only when a song needs it or the listener signs in. Every page load is
 * configured again (after a crash too), and registered again so a song goes on where it was.
 * Nothing in Needle may call `WebView.pauseTimers` (it stops every web view of the app).
 */
// It holds the application's context only (never an activity's), for the life of the app.
@android.annotation.SuppressLint("StaticFieldLeak")
object AppleMusicHost : OutsidePlayerHost {
    const val PLAYER = "apple-music"

    private val main = Handler(Looper.getMainLooper())
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)

    private var context: Context? = null
    private var player: AppleMusicWebPlayer? = null
    private var focus: AppleMusicFocus? = null
    private var events: Job? = null

    /** The page has said `ready` after the last `configure`: messages may go. */
    private var ready = false

    /** Calls made before the page was ready, in order (main thread only). */
    private val waiting = ArrayList<(AppleMusicWebPlayer, AppleMusicFocus) -> Unit>()

    /** The song asked for while the page starts (to fail it if the start fails). */
    private var loading: String? = null

    /** How many times the page loaded (configured again after the first). */
    private var loads = 0

    /** The page's last own sentence for an error, for the next `failed`. */
    private var lastPlain: String? = null

    /** The page sets its own volume (what it said last; true until it says otherwise). */
    @Volatile private var volumeWorks = true

    /** Registered with the core. */
    @Volatile private var registered = false

    /**
     * The playback service ended during a sign-in: the player goes when the sign-in has ended.
     * Apple's window covers Needle, so Needle's screen lets the service go, and with nothing
     * playing Android ends it: the player (and the sign-in window it holds) must outlive it.
     */
    private var releaseAfterSignIn = false

    /** The sign-in under way (its number), for its time limit. */
    private var signInRound = 0

    private val _view = MutableStateFlow(AppleMusicView())
    val view: StateFlow<AppleMusicView> = _view.asStateFlow()

    /** Debug builds only: a stand-in for this host with made-up data (the demo). */
    @Volatile internal var stand: OutsidePlayerHost? = null

    private fun core() = NeedleApp.instance.core

    /** The playback service started: the core may send Apple Music songs here. */
    fun start(context: Context) = onMain {
        this.context = context.applicationContext
        if (stand != null) return@onMain
        releaseAfterSignIn = false
        if (!registered) {
            registered = true
            runCatching { core().registerOutsidePlayer(PLAYER, this) }
        }
    }

    /** The playback service ends: no Apple Music player any more; the web view goes. */
    fun release() = onMain {
        if (stand != null) return@onMain
        if (registered) {
            registered = false
            runCatching { core().unregisterOutsidePlayer(PLAYER) }
        }
        // A sign-in under way keeps its player and window (see releaseAfterSignIn).
        if (_view.value.signingIn && player != null) {
            releaseAfterSignIn = true
            return@onMain
        }
        stopPlayer()
    }

    /** The sign-in has ended (taken, refused, closed): the player goes if its service did. */
    private fun signInEnded() {
        if (!releaseAfterSignIn) return
        releaseAfterSignIn = false
        if (!registered) stopPlayer()
    }

    /** A sign-in that ends with no answer: the row is "Sign in…" again, with why. */
    private fun signInFailed(why: String) {
        if (!_view.value.signingIn) return
        _view.update { it.copy(signingIn = false, windowOpen = false, problem = why) }
        AppleMusicToken.gate.signingIn = false
        signInEnded()
    }

    private fun stopPlayer() {
        // The player and its window go: a sign-in under way ends here, said in words (its
        // events are not heard after this).
        signInFailed("Apple's window closed before the sign-in was done.")
        events?.cancel()
        events = null
        focus?.release()
        player?.release()
        focus = null
        player = null
        ready = false
        waiting.clear()
        loads = 0
    }

    /** Runs `job` on the page once it is ready, starting it first if needed. Main thread. */
    private fun run(job: (AppleMusicWebPlayer, AppleMusicFocus) -> Unit) {
        val p = player
        val f = focus
        if (p != null && f != null && ready) {
            job(p, f)
            return
        }
        waiting += job
        if (p == null) startPlayer()
    }

    private fun startPlayer() {
        val ctx = context ?: NeedleApp.instance
        val p = AppleMusicWebPlayer(ctx)
        val f = AppleMusicFocus(ctx, p)
        player = p
        focus = f
        ready = false
        loads = 0
        events = scope.launch { p.events.collect { received(p, it) } }
        f.start()
        p.start()
    }

    /** The page's messages, to the core and to the sign-in. Main thread. */
    private fun received(p: AppleMusicWebPlayer, event: AppleMusicEvent) {
        if (p !== player) return
        when (event) {
            AppleMusicEvent.PageLoaded -> {
                loads++
                ready = false
                configure(p, again = loads > 1)
            }
            is AppleMusicEvent.Ready -> {
                ready = true
                _view.update { it.copy(problem = null) }
                val f = focus ?: return
                val jobs = waiting.toList()
                waiting.clear()
                loading = null
                jobs.forEach { it(p, f) }
            }
            is AppleMusicEvent.Authorized -> {
                val signingIn = _view.value.signingIn
                _view.update { it.copy(signingIn = false, windowOpen = false) }
                AppleMusicToken.gate.signingIn = false
                signInEnded()
                // Only a sign-in the listener asked for, or one Needle already keeps, is taken.
                if (signingIn || AppleMusicToken.gate.signedIn) {
                    val token = event.userToken
                    val storefront = event.storefront.ifEmpty { null }
                    scope.launch(Dispatchers.IO) {
                        runCatching { core().appleMusicSignIn(token, storefront) }
                            .onSuccess { AppleMusicToken.gate.signedIn = true }
                            .onFailure { e -> _view.update { it.copy(problem = e.message ?: "Could not sign in to Apple Music.") } }
                    }
                }
            }
            AppleMusicEvent.SignedOut -> Unit
            is AppleMusicEvent.SignInWindow -> if (event.open) {
                _view.update { it.copy(windowOpen = true) }
            } else {
                // Apple's answer comes just before or just after its window closes: a closed
                // window with no answer a moment later is a sign-in that was not done.
                _view.update { it.copy(windowOpen = false) }
                val round = signInRound
                main.postDelayed({
                    if (round == signInRound) signInFailed(lastPlain?.let { "Apple Music: $it" } ?: "Apple's window closed before the sign-in was done.")
                }, 2000)
            }
            is AppleMusicEvent.State -> {
                event.volume?.let { volumeWorks = it.applied || p.status.value.volumeAsked >= 0.99 }
                val plain = if (event.state == AppleMusicPlayState.FAILED) lastPlain.also { lastPlain = null } else null
                runCatching { core().outsidePlayerState(PLAYER, event.id, event.state.wire, event.reason?.wire, plain) }
                NeedleApp.instance.wake()
            }
            is AppleMusicEvent.Time -> {
                event.volume?.let { volumeWorks = it.applied || p.status.value.volumeAsked >= 0.99 }
                runCatching { core().outsidePlayerTime(PLAYER, event.position, event.duration) }
            }
            is AppleMusicEvent.Error -> lastPlain = event.plain.ifBlank { null }
            is AppleMusicEvent.PageGone -> NeedleLog.info("Apple Music player: the page's process ${if (event.crashed) "crashed" else "was stopped"}; it loads again")
            is AppleMusicEvent.Refused -> NeedleLog.info("Apple Music player: refused a page on ${event.host}")
            is AppleMusicEvent.NoWebView -> failStart(
                AppleMusicErrorCode.UNKNOWN,
                "Apple Music needs Android System WebView, which did not start.",
            )
        }
    }

    /** Needle's pass, then the page's `configure` (off the main thread for the pass). */
    private fun configure(p: AppleMusicWebPlayer, again: Boolean) {
        scope.launch {
            val token = withContext(Dispatchers.IO) { AppleMusicToken.developerToken(false) }
            if (p !== player) return@launch
            if (token == null) {
                val state = AppleMusicToken.state
                if (state == TokenState.NoNetwork) failStart(AppleMusicErrorCode.NETWORK, null)
                else failStart(AppleMusicErrorCode.UNKNOWN, "Apple Music is not set up in this build.")
                return@launch
            }
            val user = withContext(Dispatchers.IO) { runCatching { core().appleMusicUserToken() }.getOrNull() }
            val storefront = withContext(Dispatchers.IO) { runCatching { core().appleMusicStatus().storefront }.getOrNull() }?.ifEmpty { null }
            p.configure(token, user, storefront, "Needle", BuildConfig.VERSION_NAME)
            // A page loaded again forgot its song: registered again, the core gives it again
            // at its place.
            if (again && registered) runCatching { core().registerOutsidePlayer(PLAYER, this@AppleMusicHost) }
        }
    }

    /** The page could not start: the song asked for fails with the reason; the sign-in ends. */
    private fun failStart(code: AppleMusicErrorCode, plain: String?) {
        _view.update { it.copy(signingIn = false, windowOpen = false, problem = plain ?: "Apple Music cannot be reached. Check the network.") }
        AppleMusicToken.gate.signingIn = false
        releaseAfterSignIn = false
        waiting.clear()
        loading?.let { id -> runCatching { core().outsidePlayerState(PLAYER, id, "failed", code.wire, plain) } }
        loading = null
        stopPlayer()
    }

    /**
     * "Sign in…" in Settings: Apple's sign-in window, through the page. Only from a screen in
     * front (Android does not open a window for an app in the background).
     */
    fun signIn() = onMain {
        stand?.let { return@onMain }
        AppleMusicToken.gate.signingIn = true
        lastPlain = null
        _view.update { it.copy(signingIn = true, windowOpen = false, problem = null) }
        run { p, _ -> p.authorize() }
        // No window in a minute (the page or the pass did not load, Apple did not answer):
        // the sign-in ends, said in words, and can be tried again.
        val round = ++signInRound
        main.postDelayed({
            if (round == signInRound && !_view.value.windowOpen) signInFailed("Apple's window did not open. Try again.")
        }, 60_000)
    }

    /** "Sign out": Needle forgets the sign-in (its songs are marked missing), the page Apple's. */
    fun signOut(done: (Throwable?) -> Unit) {
        scope.launch {
            val result = withContext(Dispatchers.IO) { runCatching { core().appleMusicSignOut() } }
            AppleMusicToken.gate.signedIn = false
            if (ready) player?.unauthorize()
            done(result.exceptionOrNull())
        }
    }

    // ---- The core's outside player (calls come on Needle's playback thread) ----------------

    override fun load(id: String, kind: String, startAt: Double) {
        stand?.let { return it.load(id, kind, startAt) }
        val songKind = when (kind) {
            "song" -> AppleMusicSongKind.SONG
            "library-song" -> AppleMusicSongKind.LIBRARY_SONG
            else -> {
                runCatching { core().outsidePlayerState(PLAYER, id, "failed", AppleMusicErrorCode.NOT_IN_CATALOGUE.wire, null) }
                return
            }
        }
        onMain {
            if (player == null || !ready) loading = id
            run { p, _ -> p.load(id, songKind, startAt.takeIf { it > 0 }) }
        }
    }

    override fun play() {
        stand?.let { return it.play() }
        onMain { run { _, f -> f.play() } }
    }

    override fun pause() {
        stand?.let { return it.pause() }
        onMain { if (player != null) run { _, f -> f.pause() } }
    }

    override fun seek(seconds: Double) {
        stand?.let { return it.seek(seconds) }
        onMain { if (player != null) run { p, _ -> p.seek(seconds) } }
    }

    override fun setVolume(volume: Float) {
        stand?.let { return it.setVolume(volume) }
        // Before the first song there is nothing to set; the core sends it again with the song.
        onMain { if (player != null) run { p, _ -> p.setVolume(volume.toDouble()) } }
    }

    override fun setRate(rate: Float) {
        // The page cannot change the speed (can().rate is false): nothing to do.
    }

    override fun stop() {
        stand?.let { return it.stop() }
        onMain {
            loading = null
            if (player != null && ready) focus?.stop()
        }
    }

    override fun can(): OutsideCan {
        stand?.let { return it.can() }
        // The page jumps exactly and tells its time 4 times a second; it cannot change the speed
        // or the pitch. Its volume: what the page last said (untested on Android until a device
        // proves it: when the page says it was not applied, Needle's volume rests for the song
        // and the phone's media volume is used).
        return OutsideCan(seek = true, exactTime = true, rate = false, pitch = false, volume = volumeWorks)
    }

    private fun onMain(block: () -> Unit) {
        if (Looper.myLooper() == Looper.getMainLooper()) block() else main.post(block)
    }
}
