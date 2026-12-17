package fyi.nnx.needle.video

import android.graphics.Bitmap
import android.os.SystemClock
import android.view.TextureView
import fyi.nnx.needle.NeedleApp
import fyi.nnx.needle.core.PictureLink
import fyi.nnx.needle.core.Playback
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow

/**
 * Which music video's picture shows, and its one engine (main thread). The picture plays only
 * while a screen in front holds a place for it (the big player's Video look, full screen): in
 * the background, with the screen off, or with only the mini player in view, the engine is
 * stopped (no decoding, no request) and the sound goes on. Back in front, the picture comes back
 * at the clock's place, with its last frame (or the cover) until then.
 */
// The views are held only while a screen shows them (detach takes each away), and the engine is
// released when none is left: nothing outlives the screen that holds it.
@android.annotation.SuppressLint("StaticFieldLeak")
object VideoShow {
    /** What the screen shows of the picture now. */
    data class Shown(
        /** The link the picture is read from (null: none plays). */
        val url: String? = null,
        /** Its first frame is drawn. */
        val frame: Boolean = false,
        val width: Int = 16,
        val height: Int = 9,
        /** Why it cannot show (the sound plays on), for this item's link. */
        val failure: String? = null,
        val hardware: Boolean = true,
        /** The first frame came this long after the start (debug builds show it in the log). */
        val firstFrameMs: Long = 0,
        /** The frame drawn is at the clock's place (not an old place before a seek is ready). */
        val placed: Boolean = true,
        /** The view in use has a frame on it (a new view is blank, white here, until then). */
        val drawn: Boolean = false,
    )

    private val _shown = MutableStateFlow(Shown())
    val shown: StateFlow<Shown> = _shown

    /** The places on screen for the picture: the newest one draws it. */
    private val views = mutableListOf<TextureView>()
    private var engine: PictureEngine? = null
    private var foreground = true
    private var playback: Playback? = null
    /** The picture whose failure is shown (it is not started again for that link). */
    private var failedUrl: String? = null
    /** A frame kept: its link, the picture, and the clock's place it shows (as heard). */
    class Kept(val url: String, val bitmap: Bitmap, val at: Double, val item: String? = null)

    /**
     * The last frame, kept while the picture is away (the background, the player closed, the
     * engine resting or freed, the way back to the song), by its link and place: paused, the
     * screen shows that exact frame until the video plays again (PORT-1123 A3).
     */
    var kept: Kept? = null
        private set

    private fun keep(e: PictureEngine) {
        val url = e.urls.firstOrNull() ?: return
        // The exact frame only when paused (A3); playing on, a smaller, cheaper copy (P5).
        val paused = playback?.playing != true
        e.lastFrame(exact = paused)?.let { kept = Kept(url, it, VideoClock.heard(), playback?.current?.id) }
    }

    /** A small copy of the frame shown now, for the video glow (off the main thread); null when none. */
    suspend fun smallFrame(): Bitmap? {
        val e = engine ?: return null
        val shown = _shown.value
        val w = 96
        val h = (w * shown.height.toFloat() / shown.width.coerceAtLeast(1)).toInt().coerceIn(16, 160)
        return kotlinx.coroutines.suspendCancellableCoroutine { wait -> e.smallFrame(w, h) { b -> if (wait.isActive) wait.resumeWith(Result.success(b)) } }
    }
    /** The item whose picture the core was told is ready (or will not show). */
    private var told: String? = null
    /** Since when a picture was wanted that no screen holds a place for. */
    private var unheldSince = 0L

    fun attach(view: TextureView) {
        views.remove(view)
        // A new place for the picture (a layout change, a pane, full screen): the frame on the
        // old one is kept first, to stand in the new place until its first live frame.
        if (views.isNotEmpty()) engine?.let(::keep)
        views += view
        PictureEngine.note("view attached (${views.size} now)")
        if (engine != null) _shown.value = _shown.value.copy(drawn = false)
        // A resting engine gets the new view after the player's motion (decide wakes it then).
        if (engine?.parked != true) engine?.attach(view)
        decide()
    }

    /** The player's motion ended (or the player left): an engine that waited may start now. */
    fun settled() {
        if (!fyi.nnx.needle.ui.playerMoving()) decide()
    }

    /** True while the player slides: no engine starts or wakes then. */
    private fun waitsForMotion() = fyi.nnx.needle.ui.playerMoving()

    fun detach(view: TextureView) {
        // Only the view the picture is drawn on matters (2026-11-25, the fold): an older view
        // leaving (a layout's old copy fading out, a pane opening) marked the picture "not
        // drawn" while its newest view had its frame already, and the picture faded out for good.
        val drawnOn = views.lastOrNull() === view
        if (!views.remove(view)) return
        PictureEngine.note("view detached (${views.size} now${if (drawnOn) ", the one drawn on" else ""})")
        if (!drawnOn) return
        if (engine != null) _shown.value = _shown.value.copy(drawn = false)
        // The last view goes (the player closed, after its motion): its last frame is kept, to
        // stand in the picture's place when the player opens again, until a live frame is drawn.
        if (views.isEmpty()) engine?.let(::keep)
        engine?.attach(views.lastOrNull())
        decide()
    }

    fun foreground(on: Boolean) {
        if (foreground == on) return
        foreground = on
        decide()
    }

    /** Each new state of the player (the app's loop and the screens). */
    private var lastSeen: String? = null

    fun follow(playback: Playback?) {
        // Test builds: each change of the item or of the switch, with its time (the numbers).
        if (fyi.nnx.needle.BuildConfig.TEST_LOG) {
            val seen = "${playback?.current?.id}|${playback?.current?.isVideo}|${playback?.switchState}|${playback?.otherVersion?.still?.isNotEmpty()}"
            if (seen != lastSeen) {
                lastSeen = seen
                PictureEngine.note("state: video=${playback?.current?.isVideo} switch=${playback?.switchState} still=${playback?.otherVersion?.still?.isNotEmpty()} playing=${playback?.playing}")
            }
        }
        this.playback = playback
        decide()
    }

    /** The link the screen wants now: a switch's video, or the playing video's own. */
    fun wanted(p: Playback?): Pair<PictureLink, Boolean>? {
        p ?: return null
        val current = p.current
        val currentVideo = current?.isVideo == true && current.abilities?.video == true && p.picture != null
        val switching = p.switchState != "none" && p.switchPicture != null
        return when {
            // Into a video: its picture gets its first frame while the song still plays.
            switching && !currentVideo -> p.switchPicture!! to true
            currentVideo -> p.picture!! to false
            else -> null
        }
    }

    /** How long the engine rests after the player closed before it is freed. */
    private const val PARK_MS = 10_000L

    /** The rest is over: the engine goes (on its own thread), the screen does not move then. */
    private val parkEnd = Runnable {
        val e = engine ?: return@Runnable
        if (e.parked) {
            // The frame it rested on stays (kept when the player closed): nothing new to copy.
            e.release()
            engine = null
            _shown.value = Shown()
            PictureEngine.note("engine freed after its rest")
        }
    }

    /** The way back to the song: the picture's last frame stays a moment, frozen, while it fades. */
    private val main = android.os.Handler(android.os.Looper.getMainLooper())
    private var leaving: Runnable? = null

    private fun decide() {
        if (!VideoClock.offered()) return
        // Before a press: the other version's picture head, while the full player is in view.
        playback?.let { p ->
            val pair = p.otherVersion
            val picture = pair?.picture
            if (pair != null && pair.isVideo && picture != null && foreground && fyi.nnx.needle.ui.playerShowing.value && p.current?.isVideo == false) {
                PictureEngine.warm(NeedleApp.instance, p.current?.id + ":" + picture.url, picture)
            }
        }
        val want = wanted(playback)
        val link = want?.first
        if (link != null) PictureEngine.Facts.linkCame()
        val held = foreground && views.isNotEmpty()
        val running = engine
        if (running != null && link == null && held) {
            // The song plays again where the picture showed: its last frame fades out (the
            // screen's fade, 0.25 s), then the engine goes.
            running.holding = true
            if (leaving == null) {
                leaving = Runnable {
                    leaving = null
                    if (engine === running) {
                        keep(running)
                        views.forEach { it.alpha = 0f; it.visibility = android.view.View.INVISIBLE }
                        running.release()
                        engine = null
                        _shown.value = Shown()
                    }
                }.also { main.postDelayed(it, fyi.nnx.needle.ui.VideoUi.fadeMs(false) + 200L) }
            }
            told = null
            return
        }
        leaving?.let { main.removeCallbacks(it); leaving = null }
        // The picture's link changed while it played (a fresh one): the same engine.
        val same = running != null && link != null && link.url in running.urls
        // Out of view with the same video playing on (the player closed): the engine rests for
        // a while instead of being freed in the motion; freed later, when nothing moves.
        if (running != null && !held && foreground && same) {
            if (!running.parked) {
                running.park()
                PictureEngine.note("engine rests (the player closed)")
                // Kept while this video is the playing item and the app is in front (P5: coming
                // back needed a new decoder and new requests); freed in the background or when the
                // item changes.
                main.removeCallbacks(parkEnd)
            }
        } else if (running != null && (!held || link == null || !same)) {
            main.removeCallbacks(parkEnd)
            val t0 = System.nanoTime()
            keep(running)
            val t1 = System.nanoTime()
            PictureEngine.note("main thread: last frame copy ${(t1 - t0) / 1_000_000} ms")
            // Hidden at once, before the next frame is drawn: a view whose player let go shows
            // white until then. The kept frame stands in its place.
            views.forEach { it.alpha = 0f; it.visibility = android.view.View.INVISIBLE }
            val t2 = System.nanoTime()
            running.release()
            PictureEngine.note("main thread: engine release ${(System.nanoTime() - t2) / 1_000_000} ms")
            engine = null
            _shown.value = Shown()
        }
        if (link == null) {
            told = null
            return
        }
        val item = playback?.current?.id + ":" + link.url
        if (!held) {
            // No screen shows this picture: its sound need not wait for it (after a short
            // grace while a screen is opening on it).
            val now = SystemClock.elapsedRealtime()
            if (unheldSince == 0L) unheldSince = now
            if (told != item && (!foreground || !fyi.nnx.needle.ui.playerShowing.value || now - unheldSince > 800)) tell(item)
            return
        }
        unheldSince = 0L
        if (failedUrl == link.url) return
        // The player slides in: the engine starts (or wakes) at the motion's end. Until then the
        // still or the kept frame shows (DESIGN part 17).
        if (waitsForMotion() && engine?.parked != false) {
            PictureEngine.note("the picture waits for the player's motion")
            return
        }
        if (engine == null) {
            val started = PictureEngine(NeedleApp.instance, link, object : PictureEngine.Listener {
                override fun firstFrame(ms: Long, hardware: Boolean) {
                    PictureEngine.note("first frame in $ms ms (hardware=$hardware)")
                    _shown.value = _shown.value.copy(frame = true, hardware = hardware, firstFrameMs = ms)
                    tell(item)
                }

                override fun drawn() {
                    _shown.value = _shown.value.copy(drawn = true)
                }

                override fun placed(at: Boolean) {
                    _shown.value = _shown.value.copy(placed = at)
                }

                override fun size(width: Int, height: Int) {
                    _shown.value = _shown.value.copy(width = width, height = height)
                }

                override fun failed(line: String, noDecoder: Boolean) {
                    PictureEngine.note("failed: $line")
                    failedUrl = link.url
                    _shown.value = _shown.value.copy(failure = line)
                    tell(item)
                    engine?.release()
                    engine = null
                    if (noDecoder) VideoClock.noDecoder(NeedleApp.instance.core)
                }
            })
            views.forEach { it.alpha = 1f; it.visibility = android.view.View.VISIBLE }
            started.attach(views.lastOrNull())
            started.holding = want.second
            engine = started
            failedUrl = null
            val size = (link.width.toInt() to link.height.toInt()).takeIf { it.first > 0 && it.second > 0 } ?: (16 to 9)
            _shown.value = Shown(url = link.url, width = size.first, height = size.second)
            if (told != item) runCatching { NeedleApp.instance.core.pictureState(false) }
            val t3 = System.nanoTime()
            PictureEngine.Facts.engineStarted()
            started.start(VideoClock.heard())
            PictureEngine.note("main thread: engine start ${(System.nanoTime() - t3) / 1_000_000} ms")
        } else {
            engine?.let { e ->
                if (e.parked) {
                    main.removeCallbacks(parkEnd)
                    e.attach(views.lastOrNull())
                    PictureEngine.Facts.engineStarted()
                    e.unpark()
                    PictureEngine.note("engine wakes (the player opened again)")
                }
                e.holding = want.second
            }
        }
    }

    /**
     * DESIGN part 19: what only the app knows, for the core's Auto quality: the drawn picture's
     * shorter side in pixels, full screen or not, and the parts' measured speed. Told when one
     * changes (the speed: by a fifth or more), never at each frame.
     */
    private var viewLines = 0
    private var viewFull = false
    private var viewSpeed = 0L

    fun pictureView(lines: Int, full: Boolean) {
        if (lines == viewLines && full == viewFull) return
        viewLines = lines
        viewFull = full
        sendView()
    }

    /** The parts' speed, from the reader (bytes a second). */
    fun pictureSpeed(bytesPerSecond: Long) {
        if (viewSpeed > 0 && kotlin.math.abs(bytesPerSecond - viewSpeed) * 5 < viewSpeed) return
        viewSpeed = bytesPerSecond
        main.post { sendView() }
    }

    private fun sendView() {
        if (viewLines <= 0) return
        runCatching { NeedleApp.instance.core.pictureView(viewLines.toUInt(), viewFull, viewSpeed.toULong()) }
    }

    private fun tell(item: String) {
        told = item
        runCatching { NeedleApp.instance.core.pictureState(true) }
    }

    /** A failed picture is tried again (the listener pressed the Video look again). */
    fun again() {
        failedUrl = null
        _shown.value = _shown.value.copy(failure = null)
        decide()
    }
}
