package fyi.nnx.needle.applemusic

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.net.wifi.WifiManager
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import android.os.SystemClock
import androidx.core.content.ContextCompat
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch

/**
 * The phone's audio for Apple Music's player, by the same rules as Needle's own songs
 * (fyi.nnx.needle.AudioFocus and PlaybackLocks): Needle asks for the audio before it plays;
 * another app's music stops it; a call or another app's short sound pauses it, and it plays
 * again after; Android lowers it by itself for a moment's sound (a map's voice); headphones
 * pulled out pause it. While it plays (or loads) the processor and the Wi-Fi stay awake.
 *
 * Play and pause go through this class ([play], [pause]), not straight to the player, so the
 * audio focus is asked for first.
 *
 * Chromium may also ask Android for the audio itself when the page starts a song. Android then
 * takes it from Needle at once. Needle does not fight it (that would make the page pause):
 * a loss in the first seconds after Needle started the song counts as the web view's own, and
 * [owner] says so. The web view then pauses and plays again around calls by itself.
 */
class AppleMusicFocus(context: Context, private val player: AppleMusicWebPlayer) {
    enum class Owner { NONE, NEEDLE, WEB_VIEW }

    private val app = context.applicationContext
    private val audio = app.getSystemService(AudioManager::class.java)
    private val main = Handler(Looper.getMainLooper())
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)

    private val _owner = MutableStateFlow(Owner.NONE)

    /** Who holds the phone's audio for the song now: for the test screen and the logs. */
    val owner: StateFlow<Owner> = _owner.asStateFlow()

    private var held = false

    /** Paused for a call or another app's short sound: plays again when the audio comes back. */
    private var pausedForOther = false

    /** Asked during a call: plays when Android gives the audio. */
    private var waitingForAudio = false

    /** When Needle last told the page to play. */
    private var playSentAt = 0L

    /** When the page last said "playing". */
    private var playingAt = 0L

    private var running = false

    private val request = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
        .setAudioAttributes(
            AudioAttributes.Builder()
                .setUsage(AudioAttributes.USAGE_MEDIA)
                .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
                .build(),
        )
        .setOnAudioFocusChangeListener(::changed, main)
        .setAcceptsDelayedFocusGain(true)
        .build()

    private val unplugged = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            if (intent.action == AudioManager.ACTION_AUDIO_BECOMING_NOISY && isPlaying()) pause()
        }
    }

    private val wake = app.getSystemService(PowerManager::class.java)
        ?.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "needle:apple-music")
        ?.apply { setReferenceCounted(false) }

    @Suppress("DEPRECATION")
    private val wifi = (app.getSystemService(Context.WIFI_SERVICE) as? WifiManager)
        ?.createWifiLock(WifiManager.WIFI_MODE_FULL_HIGH_PERF, "needle:apple-music")
        ?.apply { setReferenceCounted(false) }

    private fun isPlaying() = player.status.value.state.let { it == AppleMusicPlayState.PLAYING || it == AppleMusicPlayState.LOADING }

    /** Starts following the player (the locks, the headphones). Main thread. */
    fun start() {
        if (running) return
        running = true
        ContextCompat.registerReceiver(
            app,
            unplugged,
            IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY),
            ContextCompat.RECEIVER_NOT_EXPORTED,
        )
        scope.launch {
            player.status.map { it.state }.distinctUntilChanged().collectLatest { state ->
                val busy = state == AppleMusicPlayState.PLAYING || state == AppleMusicPlayState.LOADING
                if (state == AppleMusicPlayState.PLAYING) playingAt = SystemClock.elapsedRealtime()
                when (state) {
                    // Over, failed, or nothing loaded: the audio goes back to the others.
                    AppleMusicPlayState.ENDED, AppleMusicPlayState.FAILED, null -> {
                        pausedForOther = false
                        waitingForAudio = false
                        giveBack()
                    }
                    else -> {}
                }
                runCatching { if (busy) wifi?.acquire() else if (wifi?.isHeld == true) wifi.release() }
                if (!busy) {
                    runCatching { if (wake?.isHeld == true) wake.release() }
                    return@collectLatest
                }
                // Taken for a while at a time and taken again, so it is never held for good.
                while (true) {
                    runCatching { wake?.acquire(10 * 60 * 1000L) }
                    delay(5 * 60 * 1000L)
                }
            }
        }
    }

    /** Asks for the audio, then tells the page to play. */
    fun play() = onMain {
        pausedForOther = false
        waitingForAudio = false
        if (_owner.value == Owner.WEB_VIEW) {
            // The web view holds the audio itself; asking again would make it pause.
            playSentAt = SystemClock.elapsedRealtime()
            player.play()
            return@onMain
        }
        when (audio.requestAudioFocus(request)) {
            AudioManager.AUDIOFOCUS_REQUEST_GRANTED -> {
                held = true
                _owner.value = Owner.NEEDLE
                playSentAt = SystemClock.elapsedRealtime()
                player.play()
            }
            // A call is on: plays when it ends (AUDIOFOCUS_GAIN).
            AudioManager.AUDIOFOCUS_REQUEST_DELAYED -> {
                held = true
                waitingForAudio = true
            }
            // Android said no: nothing plays over the other sound.
            else -> {}
        }
    }

    /** The listener's pause: the page pauses and the audio goes back to the others. */
    fun pause() = onMain {
        pausedForOther = false
        waitingForAudio = false
        player.pause()
        giveBack()
    }

    /** The song stops (or the listener signs out): as [pause], and the page forgets the song. */
    fun stop() = onMain {
        pausedForOther = false
        waitingForAudio = false
        player.stop()
        giveBack()
    }

    private fun giveBack() {
        if (held) audio.abandonAudioFocusRequest(request)
        held = false
        _owner.value = Owner.NONE
    }

    private fun changed(change: Int) {
        when (change) {
            AudioManager.AUDIOFOCUS_LOSS -> {
                // After Needle's play, before the song has played for a few seconds: Chromium
                // asks when the sound really starts (after Apple's licence came).
                val now = SystemClock.elapsedRealtime()
                val justStarted = now - playSentAt < WEB_VIEW_WAIT_MS &&
                    (player.status.value.state != AppleMusicPlayState.PLAYING || now - playingAt < WEB_VIEW_GRACE_MS)
                held = false
                if (justStarted) {
                    // Most likely Chromium's own request for the page's song (see the class);
                    // the page may not have said "playing" yet.
                    _owner.value = Owner.WEB_VIEW
                    return
                }
                _owner.value = Owner.NONE
                pausedForOther = false
                waitingForAudio = false
                if (isPlaying()) player.pause()
            }
            AudioManager.AUDIOFOCUS_LOSS_TRANSIENT -> if (isPlaying()) {
                pausedForOther = true
                player.pause()
            }
            // Android lowers the song by itself (Android 8 and newer), as for Needle's own.
            AudioManager.AUDIOFOCUS_LOSS_TRANSIENT_CAN_DUCK -> {}
            AudioManager.AUDIOFOCUS_GAIN -> {
                held = true
                _owner.value = Owner.NEEDLE
                if (pausedForOther || waitingForAudio) {
                    playSentAt = SystemClock.elapsedRealtime()
                    player.play()
                }
                pausedForOther = false
                waitingForAudio = false
            }
        }
    }

    private fun onMain(block: () -> Unit) {
        if (Looper.myLooper() == Looper.getMainLooper()) block() else main.post(block)
    }

    /** Lets everything go. Main thread. */
    fun release() {
        if (!running) return
        running = false
        scope.cancel()
        runCatching { app.unregisterReceiver(unplugged) }
        giveBack()
        runCatching { if (wake?.isHeld == true) wake.release() }
        runCatching { if (wifi?.isHeld == true) wifi.release() }
    }

    private companion object {
        /** A loss of the audio this soon after Needle's play is taken for the web view's own... */
        const val WEB_VIEW_WAIT_MS = 15_000L

        /** ...when the song has not yet played longer than this. */
        const val WEB_VIEW_GRACE_MS = 3000L
    }
}
