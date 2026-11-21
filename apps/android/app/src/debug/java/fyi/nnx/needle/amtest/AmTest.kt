package fyi.nnx.needle.amtest

import android.content.Context
import android.content.Intent
import androidx.core.content.ContextCompat
import fyi.nnx.needle.BuildConfig
import fyi.nnx.needle.applemusic.AppleMusicEvent
import fyi.nnx.needle.applemusic.AppleMusicFocus
import fyi.nnx.needle.applemusic.AppleMusicWebPlayer
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch

/**
 * Debug builds only. The Apple Music test player for the whole app process: made with the
 * application's context, so it lives on when the test screen closes, as the real one will
 * beside Needle's playback service. Main thread only.
 */
internal object AmTest {
    /** The pass comes from Needle's token service when the page loads (none is in the build). */
    const val hasToken = true

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)

    private val _player = MutableStateFlow<Pair<AppleMusicWebPlayer, AppleMusicFocus>?>(null)
    val player: StateFlow<Pair<AppleMusicWebPlayer, AppleMusicFocus>?> = _player.asStateFlow()

    private val _problem = MutableStateFlow("")

    /** The host's own last problem (a refused page, a dead page process, no web view). */
    val problem: StateFlow<String> = _problem.asStateFlow()

    /** The Music User Token, kept in memory only (a test: no credential store). */
    private var userToken: String? = null

    var removeWebViewMark = false
        private set

    private var events: Job? = null

    fun ensure(context: Context): Pair<AppleMusicWebPlayer, AppleMusicFocus> {
        _player.value?.let { return it }
        val app = context.applicationContext
        val p = AppleMusicWebPlayer(app, AppleMusicWebPlayer.Options(removeWebViewMark = removeWebViewMark))
        val f = AppleMusicFocus(app, p)
        events = scope.launch {
            p.events.collect { e ->
                when (e) {
                    // Configured on every new page (after a crash too).
                    AppleMusicEvent.PageLoaded -> scope.launch {
                        // The test screen is a sign-in the owner asked for: the gate opens for it.
                        val pass = kotlinx.coroutines.withContext(Dispatchers.IO) {
                            fyi.nnx.needle.applemusic.AppleMusicToken.gate.signingIn = true
                            fyi.nnx.needle.applemusic.AppleMusicToken.developerToken(false)
                        }
                        if (pass != null) p.configure(pass, userToken, null, "Needle", BuildConfig.VERSION_NAME)
                        else _problem.value = "No pass from Needle's token service."
                    }
                    is AppleMusicEvent.Authorized -> userToken = e.userToken
                    AppleMusicEvent.SignedOut -> userToken = null
                    is AppleMusicEvent.PageGone -> _problem.value = if (e.crashed) "The page's process crashed; it loads again." else "Android stopped the page's process; it loads again."
                    is AppleMusicEvent.Refused -> _problem.value = "Refused a page on ${e.host}"
                    is AppleMusicEvent.NoWebView -> _problem.value = "No web view: ${e.reason}"
                    else -> {}
                }
            }
        }
        f.start()
        p.start()
        return (p to f).also { _player.value = it }
    }

    /** A new player (for the user agent switch). The old one stops. */
    fun restart(context: Context, removeMark: Boolean) {
        _player.value?.let { (p, f) ->
            f.release()
            p.release()
        }
        events?.cancel()
        events = null
        _player.value = null
        _problem.value = ""
        removeWebViewMark = removeMark
        ensure(context)
    }

    fun startService(context: Context) {
        ContextCompat.startForegroundService(context, Intent(context, AmTestService::class.java))
    }

    fun stopService(context: Context) {
        context.stopService(Intent(context, AmTestService::class.java))
    }
}
