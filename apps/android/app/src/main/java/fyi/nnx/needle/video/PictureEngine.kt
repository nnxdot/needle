package fyi.nnx.needle.video

import android.content.Context
import androidx.core.net.toUri
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.util.Log
import android.view.TextureView
import androidx.annotation.OptIn
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.common.VideoSize
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.DataSource
import androidx.media3.datasource.DataSpec
import androidx.media3.datasource.DefaultHttpDataSource
import androidx.media3.datasource.HttpDataSource
import androidx.media3.datasource.ResolvingDataSource
import androidx.media3.datasource.TransferListener
import androidx.media3.exoplayer.DefaultLoadControl
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.RenderersFactory
import androidx.media3.exoplayer.analytics.AnalyticsListener
import androidx.media3.exoplayer.mediacodec.MediaCodecSelector
import androidx.media3.exoplayer.mediacodec.MediaCodecUtil
import androidx.media3.exoplayer.source.ProgressiveMediaSource
import androidx.media3.exoplayer.upstream.DefaultLoadErrorHandlingPolicy
import androidx.media3.exoplayer.upstream.LoadErrorHandlingPolicy
import androidx.media3.exoplayer.video.MediaCodecVideoRenderer
import androidx.media3.extractor.mp4.FragmentedMp4Extractor
import fyi.nnx.needle.BuildConfig
import fyi.nnx.needle.NeedleApp
import fyi.nnx.needle.core.PictureLink
import fyi.nnx.needle.core.PlaybackClock
import java.util.concurrent.atomic.AtomicLong
import kotlin.concurrent.thread
import kotlin.math.abs

/**
 * A music video's PICTURE on Android: Media3 ExoPlayer with a video renderer only (no audio
 * renderer, so no sound track is ever read or played), reading the picture-only fragmented MP4
 * from its link in byte ranges with the link's headers, and drawing on a TextureView. The SOUND
 * is Needle's own engine's; this never drives it.
 *
 * - Time: ExoPlayer has no outside clock, so it is told each change of Needle's clock (play,
 *   pause, seek, speed) and corrected every 0.5 s: off by more than 0.25 s, a seek to where the
 *   sound is (and a little ahead, the time a seek takes here); 20 ms to 0.25 s, its speed moves
 *   a little (at most 25 %) until it is back, in about a second. Without an audio renderer ExoPlayer runs on the
 *   system clock, so it drifts only through stalls.
 * - A refused link (401, 403, 410): one fresh link from the core (`fresh_picture(true)`), also
 *   while a switch into the video gets ready (the core renews the picture the app shows); a
 *   second refusal ends the picture in its words. A link
 *   past its time: a fresh one before it is read (`fresh_picture(false)`).
 * - A failed read is retried at most twice (1 s, then 2 s apart), then the picture ends with a
 *   plain line: a failure never becomes a run of requests. Every request is counted.
 * - A decoder that cannot start or decode: the software decoder, once; then the line.
 */
@OptIn(UnstableApi::class)
class PictureEngine(
    private val context: Context,
    first: PictureLink,
    answers: Listener,
) {
    interface Listener {
        /** The first frame is drawn, `ms` after the start; `hardware`: the graphics chip decodes. */
        fun firstFrame(ms: Long, hardware: Boolean)
        fun size(width: Int, height: Int)
        /** The picture cannot show (the sound plays on): the line to show. */
        fun failed(line: String, noDecoder: Boolean)
        /** The frame drawn is at the clock's place (false: an old place, until a seek is ready). */
        fun placed(at: Boolean) {}
        /** A frame is drawn on the view now in use (after each new view: until then it is blank). */
        fun drawn() {}
    }

    /**
     * The engine's own thread (DESIGN part 17): ExoPlayer is made, driven and released there, so
     * its start and its stop (about 150 ms on the emulator) never hold the thread that draws.
     * Its answers come back to the main thread.
     */
    private val work = Handler(workThread.looper)
    private val main = Handler(Looper.getMainLooper())
    private val listener: Listener = object : Listener {
        override fun firstFrame(ms: Long, hardware: Boolean) { main.post { if (!released) answers.firstFrame(ms, hardware) } }
        override fun size(width: Int, height: Int) { main.post { if (!released) answers.size(width, height) } }
        override fun failed(line: String, noDecoder: Boolean) { main.post { if (!released) answers.failed(line, noDecoder) } }
        override fun placed(at: Boolean) { main.post { if (!released) answers.placed(at) } }
        override fun drawn() { main.post { if (!released) answers.drawn() } }
    }

    /** The link now (a fresh one replaces it), and every link this engine has read. */
    @Volatile
    private var link = first
    val urls: MutableSet<String> = java.util.Collections.synchronizedSet(mutableSetOf(first.url))
    private var player: ExoPlayer? = null
    @Volatile
    private var view: TextureView? = null
    private var software = false
    @Volatile
    private var released = false
    /** During a switch into this video: held at its first frame, the clock is still the song's. */
    @Volatile
    var holding = false
        set(value) {
            val letGo = field && !value
            field = value
            work.post {
                // Let go (the clock is now this video's): where it is now is looked at at once;
                // a small gap is caught up by speed (part 17: a seek here asked for the same
                // piece again and put the first frame 0.7 s later).
                if (letGo) { lastClock = null; afterHold = true; holdEndedAt = SystemClock.elapsedRealtime() }
                follow(VideoClock.clock)
            }
        }
    private val began = SystemClock.elapsedRealtime()
    private var firstShown = false
    private var hardware = true
    private var lastSeekAt = 0L
    /** How long the last seek took to be ready again (the lead given to the next one). */
    private var seekTook = 0.35
    private var seekStarted = 0L
    /** The seek on its way was made while it plays (only those measure the lead). */
    private var seekMoving = false
    private var shownRate = 1f
    /** The speed is nudged now (it goes back to the clock's once the picture is close). */
    private var nudging = false
    /** The clock's own rate, last told (a nudge is not undone by the next message). */
    private var clockRate = 1f
    private var stopFollowing: (() -> Unit)? = null
    /**
     * Resting after the player closed (part 17): paused, no surface, no loading, its decoder kept,
     * so neither the close nor a quick reopen pays for freeing or making one. VideoShow frees it
     * a little later, or at once when the app goes to the background or the item changes.
     */
    @Volatile
    var parked = false
        private set

    fun park() {
        parked = true
        work.post { player?.playWhenReady = false }
    }

    fun unpark() {
        parked = false
        work.post {
            lastClock = null
            follow(VideoClock.clock)
        }
    }

    /** The hold just ended: a gap under 1.5 s is not a jump. */
    private var afterHold = false
    private var holdEndedAt = 0L
    /** The clock told last: a new one far from where it would be is a jump (a seek, a new place). */
    private var lastClock: PlaybackClock? = null

    /**
     * The view's drawing surface, made here on the main thread (the only thread that touches the
     * view); the engine's thread gets only the surface (ExoPlayer never sets a view's listener
     * from its thread: Compose measured the view at that moment and fell over).
     */
    @Volatile
    private var surface: android.view.Surface? = null

    fun attach(view: TextureView?) {
        val old = this.view
        if (old === view) return
        // The old view keeps its listener: when Android takes its surface away, the listener
        // keeps it alive until the player has let go of it (else Android frees it at once while
        // the decoder still draws into it, and the drawing thread waits about 150 ms).
        this.view = view
        dropSurface()
        view ?: return
        view.surfaceTextureListener = object : TextureView.SurfaceTextureListener {
            override fun onSurfaceTextureAvailable(texture: android.graphics.SurfaceTexture, width: Int, height: Int) = useSurface(texture)
            override fun onSurfaceTextureSizeChanged(texture: android.graphics.SurfaceTexture, width: Int, height: Int) {}
            override fun onSurfaceTextureDestroyed(texture: android.graphics.SurfaceTexture): Boolean {
                // Released by the engine's thread once the player has let go of it (an old
                // view's surface was let go already; its texture goes after that, in order).
                if (this@PictureEngine.view === view && !released) dropSurface(texture) else work.post { texture.release() }
                return false
            }
            override fun onSurfaceTextureUpdated(texture: android.graphics.SurfaceTexture) { Facts.frameDrawn() }
        }
        view.surfaceTexture?.let(::useSurface)
    }

    private fun useSurface(texture: android.graphics.SurfaceTexture) {
        val next = android.view.Surface(texture)
        surface = next
        work.post {
            if (surface !== next) return@post
            player?.setVideoSurface(next)
            // Paused, a new surface shows the frame of the sound's place again, exactly: the
            // decoder drew its NEXT frame on it (a press on Lyrics stepped a paused picture one
            // frame on, and a frame is under the still picture's 34 ms check).
            val c = VideoClock.clock
            if (!(c.playing && !c.waiting) && player?.playbackState == Player.STATE_READY) {
                Facts.event("new surface while paused: seek to the sound's place ${"%.3f".format(VideoClock.heard())}")
                seek(VideoClock.heard(), false)
            }
        }
    }

    /** The surface goes: the player lets go of it first, on its own thread. */
    private fun dropSurface(texture: android.graphics.SurfaceTexture? = null) {
        val gone = surface ?: run { texture?.let { t -> work.post { t.release() } }; return }
        surface = null
        work.post {
            player?.clearVideoSurface(gone)
            gone.release()
            texture?.release()
        }
    }

    /** Start reading at `at` seconds (where the sound is heard). */
    fun start(at: Double) {
        Facts.started(holding, link)
        stopFollowing = VideoClock.follow { c -> work.post { follow(c) } }
        work.post {
            val expires = link.expiresAt
            if (expires != null && expires < System.currentTimeMillis() / 1000 + 30) fresh(false, at) else build(at)
        }
        work.postDelayed(tick, 500)
    }

    /** Let go: at once for the screen; the player is released on the engine's own thread. */
    fun release() {
        released = true
        stopFollowing?.invoke()
        val last = surface
        surface = null
        work.post {
            work.removeCallbacks(tick)
            val t = System.nanoTime()
            player?.release()
            player = null
            last?.release()
            note("engine released on its own thread in ${(System.nanoTime() - t) / 1_000_000} ms")
        }
    }

    /** What the last frame drawn looked like (kept while the picture is away). */
    fun lastFrame(exact: Boolean = true): android.graphics.Bitmap? = runCatching {
        val v = view ?: return@runCatching null
        // Playing on, the kept frame stands in only a moment: a smaller copy, which costs the
        // thread that draws less (P5). Paused, the exact frame (A3).
        // The raw frame, never with the view's own transform in it: a phone's getBitmap may
        // apply the transform (P6/P7's fill and shift), and the kept frame is drawn again WITH
        // the transform over the picture, so it showed twice moved (paused, it "moved away
        // entirely"). The transform is taken off for the copy and put back at once, in the same
        // turn of the main thread: no frame is drawn without it.
        val placed = v.getTransform(null)
        v.setTransform(null)
        try {
            if (exact || v.width < 4) v.bitmap else v.getBitmap(v.width / 2, v.height / 2)
        } finally {
            v.setTransform(placed)
        }
    }.getOrNull()

    /**
     * A small copy of the frame shown now (`width` px wide), for the video glow: copied from
     * the picture's surface by the system (PixelCopy), never on the thread that draws; null when
     * there is none.
     */
    fun smallFrame(width: Int, height: Int, done: (android.graphics.Bitmap?) -> Unit) {
        val s = surface
        if (s == null || !s.isValid || released) return done(null)
        val bitmap = android.graphics.Bitmap.createBitmap(width, height, android.graphics.Bitmap.Config.ARGB_8888)
        runCatching {
            android.view.PixelCopy.request(s, bitmap, { result -> done(if (result == android.view.PixelCopy.SUCCESS) bitmap else null) }, work)
        }.onFailure { done(null) }
    }

    private fun build(at: Double) {
        if (released) return
        player?.release()
        val selector = if (software) {
            MediaCodecSelector { mime, secure, tunneling ->
                MediaCodecUtil.getDecoderInfos(mime, secure, tunneling).sortedBy { !it.softwareOnly }
            }
        } else MediaCodecSelector.DEFAULT
        val renderers = RenderersFactory { handler, video, _, _, _ ->
            @Suppress("DEPRECATION")
            arrayOf(MediaCodecVideoRenderer(context, selector, 0, handler, video, 50))
        }
        val headers = link.headers.associate { it.name to it.value }
        val http = DefaultHttpDataSource.Factory()
            .setDefaultRequestProperties(headers)
            .setConnectTimeoutMs(8000)
            .setReadTimeoutMs(8000)
            .setTransferListener(Counter)
        // Every request goes to the link now (a fresh one after a refusal or its end). The file's
        // head and index may already be in the small cache (read before the press, `warm`):
        // read from there, never written by playing.
        val resolving = ResolvingDataSource.Factory(http) { spec ->
            // Debug and test builds: a hard stop for a live check (the file `picture-cap`).
            pictureCap?.let { cap -> if (requests.get() >= cap) throw java.io.IOException("REQUEST CAP reached ($cap): a picture part was not asked") }
            spec.withUri(link.url.toUri())
        }
        // The picture in BOUNDED parts (PartedDataSource): an open-ended range is slowed by the
        // service. Debug builds only: the file `picture-open-ended` reads it the old way, for the
        // numbers before.
        val openEnded = BuildConfig.DEBUG && java.io.File(context.filesDir, "picture-open-ended").exists()
        note("picture read ${if (openEnded) "open-ended (the old way)" else "in parts of ${PartedDataSource.PART / 1024} KB, ${PartedDataSource.AHEAD} ahead"}")
        val source = androidx.media3.datasource.cache.CacheDataSource.Factory()
            .setCache(heads(context))
            .setUpstreamDataSourceFactory(if (openEnded) resolving else PartedDataSource.Factory(resolving))
            .setCacheWriteDataSinkFactory(null)
        val media = ProgressiveMediaSource.Factory(source, androidx.media3.extractor.ExtractorsFactory { arrayOf(FragmentedMp4Extractor()) })
            .setLoadErrorHandlingPolicy(Policy)
            .createMediaSource(MediaItem.fromUri(link.url))
        val p = ExoPlayer.Builder(context, renderers)
            .setLooper(work.looper)
            // A few seconds ahead: about a 2 s fragment more than is shown.
            .setLoadControl(Parkable { parked })
            .build()
        p.volume = 0f
        surface?.let { p.setVideoSurface(it) }
        p.addListener(object : Player.Listener {
            override fun onRenderedFirstFrame() {
                errorTries = 0
                listener.drawn()
                if (!firstShown) {
                    firstShown = true
                    Facts.firstFrame(SystemClock.elapsedRealtime() - began)
                    listener.firstFrame(SystemClock.elapsedRealtime() - began, hardware)
                }
            }

            override fun onVideoSizeChanged(size: VideoSize) {
                if (size.width > 0 && size.height > 0) Facts.size(size.width, size.height)
                if (size.width > 0 && size.height > 0) listener.size(size.width, size.height)
            }

            override fun onPlaybackStateChanged(state: Int) {
                // The picture waits for its data while the sound goes on (part 19: two in 30 s
                // step Auto down): one call for one stall, not at a seek, a hold or a rest.
                if (state == Player.STATE_BUFFERING && wasReady && seekStarted == 0L && !holding && !parked && VideoClock.clock.playing) {
                    note("picture stalled")
                    runCatching { NeedleApp.instance.core.pictureStalled() }
                }
                wasReady = state == Player.STATE_READY
                if (state == Player.STATE_READY && seekStarted > 0) {
                    listener.placed(true)
                    val took = (SystemClock.elapsedRealtime() - seekStarted) / 1000.0
                    note("seek ready in ${(took * 1000).toInt()} ms")
                    // The next lead: what a seek while playing took here lately (at most 0.7 s).
                    if (seekMoving) seekTook = (seekTook * 0.5 + took.coerceIn(0.1, 1.5) * 0.5)
                    seekStarted = 0
                }
            }

            override fun onPlayerError(error: PlaybackException) = failedWith(error)
        })
        p.addAnalyticsListener(object : AnalyticsListener {
            override fun onDroppedVideoFrames(eventTime: AnalyticsListener.EventTime, droppedFrames: Int, elapsedMs: Long) {
                note("dropped $droppedFrames frames")
                Facts.dropped(droppedFrames)
            }

            override fun onVideoDecoderInitialized(eventTime: AnalyticsListener.EventTime, decoderName: String, initializedTimestampMs: Long, initializationDurationMs: Long) {
                hardware = !(decoderName.startsWith("c2.android.") || decoderName.startsWith("OMX.google."))
                Facts.decoder(decoderName, hardware)
                note("decoder $decoderName hardware=$hardware")
            }
        })
        p.setMediaSource(media, (at.coerceAtLeast(0.0) * 1000).toLong())
        p.prepare()
        player = p
        follow(VideoClock.clock)
    }

    /** One change of Needle's clock. */
    private fun follow(c: PlaybackClock) {
        val p = player ?: return
        val moving = c.playing && !c.waiting && !holding && !parked
        val rate = c.rate.toFloat().coerceIn(0.25f, 4f)
        if (rate != clockRate) {
            clockRate = rate
            shownRate = rate
            p.setPlaybackSpeed(rate)
        }
        // Only a jump of the clock seeks here (a seek, a switch's new place, a new item); a picture
        // that is just behind is the 0.5 s check's (one seek at most each 1.5 s).
        val before = lastClock
        lastClock = c
        val jumped = before == null || abs(c.position - VideoClock.at(before, c.atNs.toLong())) > 0.3
        val small = afterHold && abs(p.currentPosition / 1000.0 - VideoClock.heard()) < 1.5
        if (!holding) afterHold = false
        if (!holding && jumped && !small) {
            val target = VideoClock.heard()
            if (abs(p.currentPosition / 1000.0 - target) > 0.3) {
                // The frame drawn is of another place: it does not show until the seek is ready.
                listener.placed(false)
                seek(target, moving)
            }
        }
        p.playWhenReady = moving
    }

    private fun seek(target: Double, moving: Boolean, correcting: Boolean = false) {
        val p = player ?: return
        if (correcting) Facts.seek()
        val lead = if (moving) seekTook else 0.0
        lastSeekAt = SystemClock.elapsedRealtime()
        seekStarted = lastSeekAt
        seekMoving = moving
        note("seek to ${"%.3f".format(target + lead)} (lead ${(lead * 1000).toInt()} ms)")
        p.seekTo(((target + lead).coerceAtLeast(0.0) * 1000).toLong())
    }

    /** Every 0.5 s: where the picture is against the sound. */
    private var ticks = 0
    private val tick = object : Runnable {
        override fun run() {
            if (released) return
            if (++ticks % 20 == 0) note("picture so far: ${requests.get()} requests, ${bytes.get() / 1024} KB, ${(SystemClock.elapsedRealtime() - began) / 1000} s since the start")
            correct()
            work.postDelayed(this, 500)
        }
    }

    private fun correct() {
        val p = player ?: return
        if (holding || parked || p.playbackState != Player.STATE_READY || seekStarted > 0) return
        val c = VideoClock.clock
        val target = VideoClock.heard()
        val drift = p.currentPosition / 1000.0 - target
        val moving = c.playing && !c.waiting
        val now = SystemClock.elapsedRealtime()
        Drift.add(drift, moving)
        if (moving) Facts.drift(drift)
        note("drift ${"%+.3f".format(drift)} at ${"%.3f".format(target)} rate ${c.rate} ${if (moving) "playing" else "still"}")
        if (!moving) {
            // Still: the right frame, once it is more than a frame off.
            if (abs(drift) > 0.034 && now - lastSeekAt > 300) seek(target, false)
            return
        }
        val rate = c.rate.toFloat().coerceIn(0.25f, 4f)
        // P5 (a real phone): each seek stalls the picture, and a seek that takes longer than its
        // lead leaves it off again, so seeks could follow each other. Now speed does the work: a
        // seek only when the picture is more than a second off, and never more than one in 5 s;
        // the speed changes only from 40 ms off, and goes back to the clock's under 15 ms.
        when {
            abs(drift) > 1.0 && now - lastSeekAt > 5000 && !(now - holdEndedAt < 6000 && abs(drift) < 1.5) -> seek(target, true, correcting = true)
            abs(drift) > 0.04 || (nudging && abs(drift) > 0.015) -> {
                // Back in about a second: ahead, a little slower; behind, a little faster (at
                // most a quarter).
                val nudged = (rate * (1.0 - drift.coerceIn(-0.25, 0.25))).toFloat()
                if (!nudging) Facts.speed()
                nudging = true
                shownRate = nudged
                p.setPlaybackSpeed(nudged)
            }
            shownRate != rate -> {
                nudging = false
                shownRate = rate
                p.setPlaybackSpeed(rate)
            }
            else -> nudging = false
        }
    }

    /** When a fresh link was last asked for this engine (part 18: never faster than one in 10 s). */
    private var lastFresh = 0L
    /** The player was ready (a stall is a ready picture that waits again). */
    private var wasReady = false
    /** Failed reads in a row (their waits grow); none again once a frame is drawn. */
    private var errorTries = 0

    private fun failedWith(error: PlaybackException) {
        val http = generateSequence(error as Throwable) { it.cause }
            .filterIsInstance<HttpDataSource.InvalidResponseCodeException>().firstOrNull()
        note("error ${error.errorCodeName} http=${http?.responseCode}")
        val at = VideoClock.heard()
        when {
            // A refused link (a changed network: part 18): a fresh one from the core, at most one
            // in 10 s for this item, and the read goes on from the sound's place.
            http != null && http.responseCode in Refusals -> {
                val wait = (lastFresh + 10_000 - SystemClock.elapsedRealtime()).coerceAtLeast(0)
                note("refused (${http.responseCode}): a fresh link${if (wait > 0) " in ${wait} ms" else ""}")
                work.postDelayed({ if (!released) { lastFresh = SystemClock.elapsedRealtime(); fresh(true, VideoClock.heard()) } }, wait)
            }
            error.errorCode in DecoderErrors && !software -> {
                // Once: the software decoder.
                software = true
                note("trying the software decoder")
                build(at)
            }
            error.errorCode in DecoderErrors -> listener.failed("This phone cannot show this video. The sound plays.", true)
            // No network (part 18): never the end of the picture; it is read again when the
            // network is back or has changed (the last frame stands in meanwhile).
            error.errorCode in NetworkErrors || error.errorCode == PlaybackException.ERROR_CODE_IO_UNSPECIFIED -> {
                val seen = NetworkWatch.generation
                note("no network for the picture: read again when the network changes")
                val wait = NetworkWatch.backoff(errorTries++)
                kotlin.concurrent.thread(name = "needle-picture-wait") {
                    NetworkWatch.waitChange(seen, wait)
                    work.post { if (!released) build(VideoClock.heard()) }
                }
            }
            else -> listener.failed("The video's picture cannot be shown now; its sound plays on.", false)
        }
    }

    /** A fresh link from the core, off the main thread; then read on from where the sound is. */
    private fun fresh(refused: Boolean, at: Double) {
        player?.release()
        player = null
        thread(name = "needle-picture-link") {
            val answer = runCatching { NeedleApp.instance.core.freshPicture(refused) }
            work.post {
                if (released) return@post
                val next = answer.getOrNull()
                when {
                    next != null -> {
                        note("fresh link (refused=$refused)")
                        link = next
                        urls += next.url
                        build(if (refused) VideoClock.heard() else at)
                    }
                    answer.isFailure -> listener.failed(answer.exceptionOrNull()?.message?.takeIf { it.isNotBlank() } ?: "The video's picture cannot be shown now; its sound plays on.", false)
                    else -> listener.failed("The video's picture cannot be shown now; its sound plays on.", false)
                }
            }
        }
    }

    /** The load control, with no loading at all while the engine rests (no request out of view). */
    // ExoPlayer's own load control (a few seconds ahead: about a 2 s fragment more than is
    // shown), asked first whether the engine rests. Every call of the current interface is passed
    // on by hand (Kotlin's `by` does not pass on Java's default methods).
    private class Parkable(private val resting: () -> Boolean) : androidx.media3.exoplayer.LoadControl {
        private val inner = DefaultLoadControl.Builder().setBufferDurationsMs(8_000, 20_000, 400, 800).build()
        override fun onPrepared(playerId: androidx.media3.exoplayer.analytics.PlayerId) = inner.onPrepared(playerId)
        override fun onTracksSelected(
            parameters: androidx.media3.exoplayer.LoadControl.Parameters,
            trackGroups: androidx.media3.exoplayer.source.TrackGroupArray,
            trackSelections: Array<out androidx.media3.exoplayer.trackselection.ExoTrackSelection?>,
        ) = inner.onTracksSelected(parameters, trackGroups, trackSelections)
        override fun onStopped(playerId: androidx.media3.exoplayer.analytics.PlayerId) = inner.onStopped(playerId)
        override fun onReleased(playerId: androidx.media3.exoplayer.analytics.PlayerId) = inner.onReleased(playerId)
        override fun getAllocator(playerId: androidx.media3.exoplayer.analytics.PlayerId) = inner.getAllocator(playerId)
        override fun getBackBufferDurationUs(playerId: androidx.media3.exoplayer.analytics.PlayerId) = inner.getBackBufferDurationUs(playerId)
        override fun retainBackBufferFromKeyframe(playerId: androidx.media3.exoplayer.analytics.PlayerId) = inner.retainBackBufferFromKeyframe(playerId)
        override fun shouldContinueLoading(parameters: androidx.media3.exoplayer.LoadControl.Parameters) =
            !resting() && inner.shouldContinueLoading(parameters)
        override fun shouldContinuePreloading(
            playerId: androidx.media3.exoplayer.analytics.PlayerId,
            timeline: androidx.media3.common.Timeline,
            mediaPeriodId: androidx.media3.exoplayer.source.MediaSource.MediaPeriodId,
            bufferedDurationUs: Long,
        ) = !resting() && inner.shouldContinuePreloading(playerId, timeline, mediaPeriodId, bufferedDurationUs)
        override fun shouldStartPlayback(parameters: androidx.media3.exoplayer.LoadControl.Parameters) = inner.shouldStartPlayback(parameters)
    }

    /** Failed reads: at most twice more, then the picture ends (never a run of requests). */
    private object Policy : DefaultLoadErrorHandlingPolicy(2) {
        override fun getRetryDelayMsFor(info: LoadErrorHandlingPolicy.LoadErrorInfo): Long {
            val http = info.exception as? HttpDataSource.InvalidResponseCodeException
            if (http != null && http.responseCode in Refusals + 404) return C.TIME_UNSET
            return if (info.errorCount > 2) C.TIME_UNSET else 1000L * info.errorCount
        }

        override fun getMinimumLoadableRetryCount(dataType: Int) = 2
    }

    /** Each request for the picture (each connection opened), for the test run's count. */
    private object Counter : TransferListener {
        /** Each open request: when it started and its bytes so far. */
        private val open = java.util.Collections.synchronizedMap(java.util.IdentityHashMap<DataSource, LongArray>())
        override fun onTransferInitializing(source: DataSource, dataSpec: DataSpec, isNetwork: Boolean) {}
        override fun onTransferStart(source: DataSource, dataSpec: DataSpec, isNetwork: Boolean) {
            if (!isNetwork) return
            val n = requests.incrementAndGet()
            open[source] = longArrayOf(SystemClock.elapsedRealtime(), 0)
            note("request $n from ${dataSpec.position} length ${dataSpec.length}")
        }
        override fun onBytesTransferred(source: DataSource, dataSpec: DataSpec, isNetwork: Boolean, bytesTransferred: Int) {
            if (!isNetwork) return
            bytes.addAndGet(bytesTransferred.toLong())
            Facts.firstByte()
            open[source]?.let { it[1] += bytesTransferred }
        }
        override fun onTransferEnd(source: DataSource, dataSpec: DataSpec, isNetwork: Boolean) {
            val done = open.remove(source) ?: return
            val ms = (SystemClock.elapsedRealtime() - done[0]).coerceAtLeast(1)
            note("request done: ${done[1] / 1024} KB in $ms ms (${done[1] * 1000 / ms / 1024} KB/s)")
            // A whole part's speed, for the core's Auto quality (part 19); a small read says little.
            if (done[1] >= 256 * 1024) {
                val now = done[1] * 1000 / ms
                speed = if (speed == 0L) now else (speed * 2 + now) / 3
                VideoShow.pictureSpeed(speed)
            }
        }
    }

    /**
     * The video's facts for the owner (P5b; shown only in test builds): the decoder, the size and
     * frame rate, frames dropped, the corrections of the last minute, the distance from the clock,
     * the output delay in use, and the first frames of the last start and the last switch.
     */
    object Facts {
        @Volatile private var decoderName = "not known yet"
        @Volatile private var hardware = true
        @Volatile private var width = 0
        @Volatile private var height = 0
        @Volatile private var fps = 0.0
        @Volatile private var linkSize = ""
        @Volatile private var droppedTotal = 0L
        @Volatile private var driftNow = 0.0
        @Volatile private var lastStartFirst = -1L
        @Volatile private var lastSwitchFirst = -1L
        @Volatile private var startIsSwitch = false
        private val seeks = ArrayDeque<Long>()
        private val speeds = ArrayDeque<Long>()
        private val drifts = ArrayDeque<Pair<Long, Double>>()

        /**
         * The picture's last 12 events, for the owner's phone (test builds): a panel shown or
         * hidden, each placement (the view's bounds on the screen, its alpha and visibility, the
         * transform, the sizes, filled or normal), paused or playing, the sound's place, and how
         * long ago the last frame was drawn.
         */
        private val events = ArrayDeque<String>()
        @Volatile private var lastFrameAt = 0L

        fun frameDrawn() { lastFrameAt = SystemClock.elapsedRealtime() }
        fun sinceFrame(): String = if (lastFrameAt == 0L) "no frame yet" else "last frame ${SystemClock.elapsedRealtime() - lastFrameAt} ms ago"

        fun event(line: String) {
            if (!BuildConfig.TEST_LOG) return
            val c = VideoClock.clock
            val stamp = "%.1f".format(SystemClock.elapsedRealtime() / 1000.0)
            val state = "${if (c.playing && !c.waiting) "playing" else "paused"} at ${"%.2f".format(VideoClock.heard())}, ${sinceFrame()}"
            synchronized(events) {
                events.addLast("$stamp $line; $state")
                while (events.size > 12) events.removeFirst()
            }
            note("event: $line; $state")
        }

        private fun eventsText(): String = synchronized(events) {
            if (events.isEmpty()) "Picture events: none yet" else "Picture events (the last ${events.size}, newest last):\n" + events.joinToString("\n") { "  $it" }
        }

        /**
         * The last switch to the video, as only the app sees it (ms after the press; -1: not
         * seen): the picture link in the app, the engine's start, the first part's first byte,
         * the first frame. Each step counts once, within a minute of the press.
         */
        @Volatile private var pressedAt = 0L
        private val steps = longArrayOf(-1, -1, -1, -1)

        fun switchPressed() = synchronized(steps) { pressedAt = SystemClock.elapsedRealtime(); steps.fill(-1) }
        fun linkCame() = step(0)
        fun engineStarted() = step(1)
        fun firstByte() = step(2)
        private fun step(i: Int) = synchronized(steps) {
            val since = SystemClock.elapsedRealtime() - pressedAt
            if (pressedAt > 0 && steps[i] < 0 && since < 60_000) steps[i] = since
        }
        private fun switchText(): String = synchronized(steps) {
            fun at(v: Long) = if (v < 0) "not seen" else "+$v ms"
            if (pressedAt == 0L) "Last switch: none yet"
            else "Last switch, from the press: picture link ${at(steps[0])}, engine start ${at(steps[1])}, first byte ${at(steps[2])}, first frame ${at(steps[3])}"
        }

        /**
         * The core's wait-free text (`plugin_call_facts`): the last 40 plugin calls and the
         * core's steps of the last switch.
         */
        private fun pluginCalls(): String =
            runCatching { NeedleApp.instance.core.pluginCallFacts() }.getOrElse { "(not given: ${it.message})" }

        fun started(holding: Boolean, link: PictureLink) {
            startIsSwitch = holding
            fps = link.fps
            linkSize = "${link.width}x${link.height}"
        }
        fun firstFrame(ms: Long) {
            if (startIsSwitch) lastSwitchFirst = ms else lastStartFirst = ms
            step(3)
        }
        fun size(w: Int, h: Int) { width = w; height = h }
        fun dropped(n: Int) { droppedTotal += n }
        fun decoder(name: String, onChip: Boolean) { decoderName = name; hardware = onChip }
        fun seek() = synchronized(this) { seeks.addLast(SystemClock.elapsedRealtime()); trim() }
        fun speed() = synchronized(this) { speeds.addLast(SystemClock.elapsedRealtime()); trim() }
        fun drift(d: Double) = synchronized(this) { driftNow = d; drifts.addLast(SystemClock.elapsedRealtime() to d); trim() }

        private fun trim() {
            val since = SystemClock.elapsedRealtime() - 60_000
            while (seeks.firstOrNull()?.let { it < since } == true) seeks.removeFirst()
            while (speeds.firstOrNull()?.let { it < since } == true) speeds.removeFirst()
            while (drifts.firstOrNull()?.let { it.first < since } == true) drifts.removeFirst()
        }

        fun text(): String = synchronized(this) {
            trim()
            val worst = drifts.maxOfOrNull { abs(it.second) } ?: 0.0
            val delay = OutputDelay.told
            fun ms(v: Long) = if (v < 0) "none yet" else "$v ms"
            listOf(
                "Needle ${BuildConfig.VERSION_NAME} (${BuildConfig.BUILD_TYPE}), Android ${android.os.Build.VERSION.RELEASE}, ${android.os.Build.MANUFACTURER} ${android.os.Build.MODEL}",
                "Decoder: $decoderName (${if (hardware) "hardware" else "software"})",
                "Video: ${width}x$height (link $linkSize) at ${"%.2f".format(fps)} fps",
                "Frames dropped: $droppedTotal",
                "Corrections in the last minute: ${seeks.size} by seek, ${speeds.size} by speed",
                "Picture from the clock: now ${"%+.3f".format(driftNow)} s, worst ${"%.3f".format(worst)} s (last minute)",
                "Output delay: ${delay?.let { (route, s) -> "$route ${s?.let { v -> "%.3f s".format(v) } ?: "not measured (the core's own)"}" } ?: "not measured yet"}",
                "First frame: last start ${ms(lastStartFirst)}, last switch ${ms(lastSwitchFirst)}",
                "Picture requests since start: ${requests.get()} (${bytes.get() / 1024} KB)",
                "Network changes told to the core: ${NetworkWatch.tellings} since start",
                FrameWatch.text(fyi.nnx.needle.ui.TrueGlass.on.value && fyi.nnx.needle.ui.TrueGlass.full),
                switchText(),
                eventsText(),
                "Plugin calls:",
                pluginCalls(),
            ).joinToString("\n")
        }
    }

    /** How far the picture was from the sound (debug builds: for the test run's numbers). */
    object Drift {
        private val moving = mutableListOf<Double>()
        fun add(drift: Double, playing: Boolean) {
            if (!BuildConfig.DEBUG || !playing) return
            synchronized(moving) { moving += drift; if (moving.size > 2000) moving.removeAt(0) }
        }
    }

    companion object {
        /** How much of a picture file "its head and index" is: the moov and the sidx, with room. */
        private const val HEAD_BYTES = 128L * 1024

        /** The files' heads read before a press, by their link (a few MB at most). */
        @Volatile
        private var cache: androidx.media3.datasource.cache.SimpleCache? = null

        private fun heads(context: Context): androidx.media3.datasource.cache.SimpleCache = cache ?: synchronized(this) {
            cache ?: androidx.media3.datasource.cache.SimpleCache(
                java.io.File(context.cacheDir, "picture-heads"),
                androidx.media3.datasource.cache.LeastRecentlyUsedCacheEvictor(8L * 1024 * 1024),
                androidx.media3.database.StandaloneDatabaseProvider(context),
            ).also { cache = it }
        }

        /** The item whose head was read (once for each playing item). */
        @Volatile
        private var warmed: String? = null

        /**
         * Before a press (DESIGN part 17): the other version's picture file's head and index, read
         * once for each playing item, in ONE bounded request (no frame decoded), on the engine's
         * thread. Only while the full player is in view (the caller says so).
         */
        fun warm(context: Context, item: String, link: PictureLink) {
            if (warmed == item) return
            warmed = item
            Handler(workThread.looper).post {
                val t = SystemClock.elapsedRealtime()
                runCatching {
                    val http = DefaultHttpDataSource.Factory()
                        .setDefaultRequestProperties(link.headers.associate { it.name to it.value })
                        .setConnectTimeoutMs(8000).setReadTimeoutMs(8000)
                        .setTransferListener(Counter)
                    val writing = androidx.media3.datasource.cache.CacheDataSource.Factory()
                        .setCache(heads(context))
                        .setUpstreamDataSourceFactory(http)
                        .createDataSource()
                    androidx.media3.datasource.cache.CacheWriter(writing, DataSpec(link.url.toUri(), 0, HEAD_BYTES), null, null).cache()
                }.onSuccess { note("warm: head and index read in ${SystemClock.elapsedRealtime() - t} ms") }
                    .onFailure { note("warm: not read (${it.message})") }
            }
        }

        /** The one thread every picture engine runs on. */
        private val workThread by lazy { android.os.HandlerThread("needle-picture").apply { start() } }
        /** The parts' speed lately, bytes a second (0 before a measure). */
        @Volatile var speed = 0L

        /** Requests for picture parts since the app started, and their bytes. */
        val requests = AtomicLong()
        val bytes = AtomicLong()

        /** Debug and test builds: at most this many picture requests (the file `picture-cap`). */
        private val pictureCap: Long? by lazy {
            if (!BuildConfig.TEST_LOG) null
            else runCatching { java.io.File(NeedleApp.instance.filesDir, "picture-cap").readText().trim().toLong() }.getOrNull()
        }
        private val Refusals = setOf(401, 403, 410)
        private val DecoderErrors = setOf(
            PlaybackException.ERROR_CODE_DECODER_INIT_FAILED,
            PlaybackException.ERROR_CODE_DECODER_QUERY_FAILED,
            PlaybackException.ERROR_CODE_DECODING_FAILED,
            PlaybackException.ERROR_CODE_DECODING_FORMAT_EXCEEDS_CAPABILITIES,
            PlaybackException.ERROR_CODE_DECODING_FORMAT_UNSUPPORTED,
        )
        private val NetworkErrors = setOf(
            PlaybackException.ERROR_CODE_IO_NETWORK_CONNECTION_FAILED,
            PlaybackException.ERROR_CODE_IO_NETWORK_CONNECTION_TIMEOUT,
            PlaybackException.ERROR_CODE_TIMEOUT,
        )

        /** Debug builds: one line to the log (`adb logcat -s NeedleVideo`). */
        fun note(line: String) {
            if (BuildConfig.TEST_LOG) Log.i("NeedleVideo", line)
        }
    }
}
