package fyi.nnx.needle.ui

import fyi.nnx.needle.NeedleApp
import fyi.nnx.needle.core.Playback
import fyi.nnx.needle.video.VideoClock

/**
 * The song's place the ear hears now, for the lyrics: the core's clock moved on to this moment
 * (where the app follows it), less what the output still holds. That delay is in real seconds,
 * so at another speed it holds `outputLatency × rate` seconds of the song (at 2× and Bluetooth's
 * 0.2 s: 0.4 s). Not for the computer's song, which has no clock here.
 */
internal fun Playback.heardPlace(): Double {
    val here = !NeedleApp.instance.remoteShown.value
    if (here && VideoClock.offered() && playing) {
        val heard = VideoClock.heard()
        // The clock of this item (a new one's may not be told yet).
        if (kotlin.math.abs(heard - position) < 1.0) return heard
    }
    val moving = here && playing && !loading
    return (position - if (moving) outputLatency * rate else 0.0).coerceAtLeast(0.0)
}

/**
 * How far ahead a lyric line lights, so it lights as it is heard (the line's own fade): 0.2 real
 * seconds, which is twice as much of the song at 2×.
 */
internal fun lineLead(): Double {
    val p = NeedleApp.instance.playback.value
    val rate = if (p != null && p.playing) p.rate.coerceIn(0.25, 4.0) else 1.0
    return 0.2 * rate
}
