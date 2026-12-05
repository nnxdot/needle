package fyi.nnx.needle.video

import android.media.MediaCodecList
import android.os.Handler
import android.os.Looper
import fyi.nnx.needle.core.ClockListener
import fyi.nnx.needle.core.Needle
import fyi.nnx.needle.core.PlaybackClock
import java.util.concurrent.CopyOnWriteArrayList

/**
 * Needle's playback clock, which a music video's picture follows (DESIGN part 11). The SOUND of
 * a video plays in Needle's own engine; the core tells each change of its clock (play, pause,
 * seek, speed, a stall, a new item) here, at once, on its playback thread. Host time is
 * `System.nanoTime()` (CLOCK_MONOTONIC), the core's own on Android. ExoPlayer's clock is never
 * the one that counts.
 */
object VideoClock : ClockListener {
    @Volatile
    var clock = PlaybackClock(0.0, 0uL, 1.0, false, false, 0.0, 0uL)
        private set
    private val main = Handler(Looper.getMainLooper())
    private val followers = CopyOnWriteArrayList<(PlaybackClock) -> Unit>()

    /** What this app can do with a picture, as told to the core: "apart" or "none". */
    @Volatile
    var shape = "none"
        private set

    /**
     * At start: a phone or tablet with an H.264 decoder shows pictures ("apart"); a TV (no
     * video screens there yet) or a device with no decoder does not ("none": a video's sound
     * plays alone, and nothing about videos is offered).
     */
    fun start(core: Needle, tv: Boolean) {
        // The network's changes (DESIGN part 18): reads wait for it, the player says it.
        NetworkWatch.start(fyi.nnx.needle.NeedleApp.instance)
        shape = if (!tv && hasAvcDecoder()) "apart" else "none"
        runCatching { core.setVideoShape(shape) }
        // A video's sound waits at its start for the first frame (1.5 s at most).
        runCatching { core.setPictureHold(shape == "apart") }
        if (shape == "apart") runCatching { core.setClockListener(this) }
        // The route's delay (speaker, wired, Bluetooth, Needle's USB driver), told to the core.
        if (shape == "apart") OutputDelay.start(fyi.nnx.needle.NeedleApp.instance)
    }

    /** The picture could not be shown on this device at all: videos rest here. */
    fun noDecoder(core: Needle) {
        shape = "none"
        runCatching { core.setPictureHold(false) }
        runCatching { core.setVideoShape("none") }
    }

    fun offered() = shape == "apart"

    override fun changed(clock: PlaybackClock) {
        this.clock = clock
        main.post { followers.forEach { it(clock) } }
        // The app's state follows at once (a new item, the switch's end).
        runCatching { fyi.nnx.needle.NeedleApp.instance.wake() }
    }

    /** Where the clock is at host time `now` (nanoseconds). */
    fun at(c: PlaybackClock, now: Long = System.nanoTime()): Double = clockAt(c, now)

    /** Where the sound is now, as heard: the frame of this time shows. */
    fun heard(): Double = clock.let { c ->
        // The output's delay is in real seconds: at 2× it holds twice as much of the song.
        val moving = c.playing && !c.waiting
        (at(c) - c.outputLatency * (if (moving) c.rate else 0.0)).coerceAtLeast(0.0)
    }

    fun follow(f: (PlaybackClock) -> Unit): () -> Unit {
        followers += f
        return { followers -= f }
    }

    private fun hasAvcDecoder(): Boolean = runCatching {
        MediaCodecList(MediaCodecList.REGULAR_CODECS).codecInfos.any { info ->
            !info.isEncoder && info.supportedTypes.any { it.equals("video/avc", ignoreCase = true) }
        }
    }.getOrDefault(false)
}

/**
 * Where Needle's clock is at host time `now` (nanoseconds, `System.nanoTime()`): its place at
 * `at_ns`, moved on by the time since at its rate; standing while paused or waiting.
 */
fun clockAt(c: PlaybackClock, now: Long): Double {
    if (!c.playing || c.waiting) return c.position
    val since = (now - c.atNs.toLong()).coerceAtLeast(0L) / 1e9
    return c.position + since * c.rate
}
