package fyi.nnx.needle

import android.app.Application
import fyi.nnx.needle.core.AppSettings
import fyi.nnx.needle.core.Needle
import fyi.nnx.needle.core.OtherVersion
import fyi.nnx.needle.core.Playback
import fyi.nnx.needle.core.ScanStatus
import fyi.nnx.needle.core.Song
import fyi.nnx.needle.core.SongAbilities
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import fyi.nnx.needle.ui.asPlayback
import java.io.File

private fun Playback.hasPicture() = picture != null || switchPicture != null || otherVersion?.picture != null

/** Follow every tick with a picture and the first tick after it ends. */
internal fun Playback.followVideoAfter(previous: Playback?): Boolean =
    previous == null || hasPicture() || previous.hasPicture() ||
        current?.id != previous.current?.id || current?.isVideo != previous.current?.isVideo ||
        playing != previous.playing || switchState != previous.switchState

internal fun Playback.widgetsChangedSince(previous: Playback?): Boolean =
    previous == null || playing != previous.playing || current?.id != previous.current?.id

/** Only the local notification poll supplies samples, never the displayed computer state. */
internal class LocalSample(val playback: Playback, val readAt: Long) {
    fun fresh(now: Long, backgroundIdle: Boolean, remote: Boolean): Playback? =
        playback.takeIf { backgroundIdle && !remote && now - readAt in 0L..500L }

    fun changedSince(previous: LocalSample?): Boolean =
        previous == null || playback.widgetsChangedSince(previous.playback) ||
            playback.queueVersion != previous.playback.queueVersion ||
            playback.error != previous.playback.error || playback.loading != previous.playback.loading ||
            playback.switchState != previous.playback.switchState
}

/** Holds Needle's core for the whole app: the screens and the background player share it. */
class NeedleApp : Application() {
    lateinit var core: Needle
        private set

    /** Work that outlives any one screen. */
    val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)

    private val _playback = MutableStateFlow<Playback?>(null)
    /**
     * What plays, read from the core a few times a second; or what the computer plays, while
     * the phone shows that (see [remoteShown]).
     */
    val playback: StateFlow<Playback?> = _playback

    /**
     * The song playing, changing only when the song does: lists mark it without redrawing at
     * every tick of the playing position.
     */
    val playingId: StateFlow<String?> = _playback
        .map { it?.current?.id }
        .distinctUntilChanged()
        .stateIn(scope, SharingStarted.Eagerly, null)

    /** Whether music plays (not paused), changing only when that does, as [playingId]. */
    /** A press from outside the app (a widget): the loop below looks at once, and closely for a moment. */
    private val wakeUp = kotlinx.coroutines.channels.Channel<Unit>(kotlinx.coroutines.channels.Channel.CONFLATED)
    @Volatile private var wokeAt = 0L
    @Volatile private var notificationSample: LocalSample? = null

    internal fun notificationRead(local: Playback?, readAt: Long) {
        val previous = notificationSample
        val sample = local?.let { LocalSample(it, readAt) }
        notificationSample = sample
        if (sample != null && sample.changedSince(previous) && backgroundIdle) wakeUp.trySend(Unit)
    }

    fun wake() {
        wokeAt = android.os.SystemClock.uptimeMillis()
        notificationSample = null
        wakeUp.trySend(Unit)
    }

    val isPlaying: StateFlow<Boolean> = _playback
        .map { it?.playing == true }
        .distinctUntilChanged()
        .stateIn(scope, SharingStarted.Eagerly, false)

    /** The playing song, changing only when the song changes (not on position ticks). */
    val currentSong: StateFlow<Song?> = _playback
        .map { it?.current }
        .distinctUntilChanged()
        .stateIn(scope, SharingStarted.Eagerly, null)

    /** The playing song's other version (video/song), changing only when that changes. */
    val otherVersion: StateFlow<OtherVersion?> = _playback
        .map { it?.otherVersion }
        .distinctUntilChanged()
        .stateIn(scope, SharingStarted.Eagerly, null)

    /** The playing song's abilities and source name for tool rest notes (not on position ticks). */
    val restSource: StateFlow<Pair<SongAbilities?, String>?> = _playback
        .map { p -> p?.let { it.current?.abilities to fyi.nnx.needle.ui.playingFrom(it) } }
        .distinctUntilChanged()
        .stateIn(scope, SharingStarted.Eagerly, null)

    private val _remote = MutableStateFlow<fyi.nnx.needle.core.PcState?>(null)
    /** What Needle on the computer plays, while the phone is connected to it. */
    val remote: StateFlow<fyi.nnx.needle.core.PcState?> = _remote

    private val _remoteShown = MutableStateFlow(false)
    /**
     * The phone shows the computer's player: the phone is not playing, and the computer is
     * (or the phone has nothing of its own to show).
     */
    val remoteShown: StateFlow<Boolean> = _remoteShown

    private val _scan = MutableStateFlow(ScanStatus(false, 0u, 0u, "", null))
    val scan: StateFlow<ScanStatus> = _scan

    /** How many of Needle's screens are on view (0 when it is in the background). */
    @Volatile private var visible = 0
    internal val backgroundIdle: Boolean
        get() = visible == 0 && android.os.SystemClock.uptimeMillis() - wokeAt >= 2000

    /**
     * Done when someone first opens Needle. A start with no screen (the phone's restart, a
     * widget, the tile, an alarm) reads nothing and fetches nothing until then.
     */
    private val opened = kotlinx.coroutines.CompletableDeferred<Unit>()

    /** Changes whenever the library may have changed (a scan finished), so lists load again. */
    val libraryVersion = MutableStateFlow(0)

    /** A rating can change Favorites, but leaves the Songs index in the same order. */
    val songOrderVersion = MutableStateFlow(0)
    data class RatingChange(val revision: Long, val id: String?)
    val ratingChange = MutableStateFlow(RatingChange(0L, null))
    fun ratingChanged(song: Song) {
        // A video's heart may belong to another row. Refresh the visible page in that case.
        ratingChange.update { RatingChange(it.revision + 1, song.id.takeUnless { song.isVideo }) }
        libraryVersion.update { it + 1 }
        wake()
    }

    /** The library changed: pages read it again. Safe from any thread (none is lost). */
    fun libraryChanged() {
        fyi.nnx.needle.ui.invalidateFileStamps()
        songOrderVersion.update { it + 1 }
        libraryVersion.update { it + 1 }
    }
    val themeVersion = MutableStateFlow(0)

    private val _app = MutableStateFlow(
        AppSettings(
            coverBackdrop = true, wallpaperColors = false, reduceMotion = false, liveLyrics = true,
            haptics = true, openPlayerOnPlay = false, keepScreenOnLyrics = false, theme = "night",
            coverColors = true, ambientColors = false, movingBackdrop = true, backdropBlur = 70f,
            seekStyle = "shape", miniPlayerColored = true, miniPlayerLyrics = false, coverShape = "square",
            titleFont = "flex", textScale = 1f, density = "comfortable", accentColor = "", grain = 0f,
            controlStyle = "expressive", sideButtons = "skip", volumeSlider = false, swipeCover = true, welcomed = false,
        ),
    )
    /** The app's own look and behaviour (Settings › Appearance). */
    val app: StateFlow<AppSettings> = _app

    // A stand-in, shown only until the saved choices are read (onCreate). It is never saved:
    // a LibraryChoices made from nothing has an empty pill (`player_tools`), so saving it would
    // empty the pill on every app (see updateMore).
    private val _more = MutableStateFlow(
        fyi.nnx.needle.core.LibraryChoices(
            displayFont = "poster", textFont = "system",
            playerButtons = listOf("shuffle", "previous", "play", "next", "repeat", "favorite", "lyrics", "queue", "speakers"),
            artistOrder = "name", albumArtistsOnly = false, artistPictures = true, smartMix = true,
            playerTools = listOf("lyrics", "queue", "speakers", "sleep"), playerHeart = true,
        ),
    )
    /** The saved choices have been read into [more]: only then is it the base of a change saved. */
    @Volatile private var moreRead = false
    /**
     * Needle 2.0's library choices, kept with the computer's settings (the same names on every
     * system): the fonts, the player's buttons, the pill's tools and the heart, the artists'
     * order, Artist pictures, Smart mixes.
     */
    val more: StateFlow<fyi.nnx.needle.core.LibraryChoices> = _more

    fun updateMore(change: (fyi.nnx.needle.core.LibraryChoices) -> fyi.nnx.needle.core.LibraryChoices) {
        val overSaved = moreRead
        val before = _more.value
        val next = change(before)
        _more.value = next
        scope.launch(saves) {
            // Always over the saved choices, never over the stand-in: a change made before they
            // were read is made again over them once they are (and kept unsaved if they cannot be).
            val (base, saving) = if (overSaved) before to next else {
                if (!moreRead) {
                    val saved = runCatching { core.libraryChoices() }.getOrNull() ?: return@launch
                    _more.value = saved
                    moreRead = true
                }
                val read = _more.value
                read to change(read).also { _more.value = it }
            }
            runCatching { core.setLibraryChoices(saving) }
            // A new rule for albums moves songs between albums, and the artists the core leaves
            // out change: the lists are read again, once the choice is saved.
            if (saving.albumGrouping != base.albumGrouping || saving.compilationsVarious != base.compilationsVarious ||
                saving.hideCompilationArtists != base.hideCompilationArtists
            ) libraryChanged()
        }
    }

    /**
     * Tells the core whether the background search for artists' pictures may look now: online
     * lookups and Artist pictures on, on Wi-Fi (or another network that is not metered), no
     * library being read, and Needle opened. Asked again when any of those change.
     */
    fun artistPicturesAllowed() {
        scope.launch(kotlinx.coroutines.Dispatchers.IO) {
            val online = runCatching { core.playbackSettings().onlineMedia }.getOrDefault(false)
            val connectivity = getSystemService(android.net.ConnectivityManager::class.java)
            val unmetered = connectivity?.activeNetwork != null && connectivity.isActiveNetworkMetered == false
            // On mobile data too, when Fewer lookups on metered connections is turned off.
            val network = unmetered || (connectivity?.activeNetwork != null && !_more.value.fewerLookupsOnMetered)
            val allowed = opened.isCompleted && online && _more.value.artistPictures && network && !scan.value.running
            runCatching { core.allowPictureSweep(allowed) }
        }
    }

    /** Asks the screens to open the full player (when a song is chosen, if that is on). */
    val openPlayer = MutableSharedFlow<Unit>(extraBufferCapacity = 1)

    /**
     * Where settings are saved: one at a time, in the order they were made, so two quick
     * changes cannot be written the wrong way round (the older last).
     */
    @OptIn(kotlinx.coroutines.ExperimentalCoroutinesApi::class)
    val saves = kotlinx.coroutines.Dispatchers.IO.limitedParallelism(1)

    fun updateApp(change: (AppSettings) -> AppSettings) {
        val next = change(_app.value)
        _app.value = next
        scope.launch(saves) { runCatching { core.setAppSettings(next) } }
    }

    override fun onCreate() {
        super.onCreate()
        instance = this
        // Crashes in the app's own code become crash reports too (see CrashCatcher).
        CrashCatcher.install(this, File(filesDir, "needle"))
        NativeBridge.initAndroid(this)
        core = Needle.newQuiet(File(filesDir, "needle").absolutePath)
        _app.value = core.appSettings()
        runCatching { core.libraryChoices() }.getOrNull()?.let { _more.value = it; moreRead = true }
        // The title font chosen before 2.0 (the app's own setting) moves to the library's
        // choices once; the app's is left empty after.
        _app.value.titleFont.takeIf { it.isNotEmpty() }?.let { old ->
            if (_more.value.displayFont == "system") updateMore { it.copy(displayFont = fyi.nnx.needle.ui.titleFontId(old)) }
            updateApp { it.copy(titleFont = "") }
        }
        // A Wear OS watch, when one is paired: what plays goes to it.
        runCatching { WearLink.start(this) }
        // Shake to add 10 minutes to a running sleep timer, when that is on.
        runCatching { fyi.nnx.needle.ui.SleepShake.start(this) }
        // The background search for artists' pictures follows the network and the settings.
        getSystemService(android.net.ConnectivityManager::class.java)?.registerDefaultNetworkCallback(object : android.net.ConnectivityManager.NetworkCallback() {
            override fun onCapabilitiesChanged(network: android.net.Network, capabilities: android.net.NetworkCapabilities) {
                // The core's own background lookups wait on a metered network (Settings). On
                // mobile data this is called at each change of signal or speed estimate: only a
                // new metered value is told (DESIGN part 18, late: the core takes each telling as
                // "the network changed"). The real changes are told by NetworkWatch.
                if (fyi.nnx.needle.video.NetworkWatch.metered(!capabilities.hasCapability(android.net.NetworkCapabilities.NET_CAPABILITY_NOT_METERED))) artistPicturesAllowed()
            }
            override fun onLost(network: android.net.Network) = artistPicturesAllowed()
        })
        core.setDecoder(File(applicationInfo.nativeLibraryDir, "libneedle_ffmpeg.so").absolutePath)
        // The phone's real memory, for the plugins' heavy work (refused under 3 GB).
        runCatching {
            val memory = android.app.ActivityManager.MemoryInfo()
            getSystemService(android.app.ActivityManager::class.java).getMemoryInfo(memory)
            core.setDeviceMemory(memory.totalMem.toULong())
        }
        // Debug builds only: made-up sources for pictures and tests, when asked for (src/debug).
        if (BuildConfig.DEBUG) runCatching {
            Class.forName("fyi.nnx.needle.debug.DemoSources").getMethod("install", android.app.Application::class.java).invoke(null, this)
        }
        startAppleMusic()
        // Music videos: what this device can do with a picture, and the clock it follows (a TV
        // has no video screens yet: its videos play as sound).
        fyi.nnx.needle.video.VideoClock.start(core, packageManager.hasSystemFeature(android.content.pm.PackageManager.FEATURE_LEANBACK))
        // Needle's USB driver taking the DAC or giving it back changes the route's delay.
        if (fyi.nnx.needle.video.VideoClock.offered()) scope.launch {
            UsbDriver.state.collect { kotlinx.coroutines.withContext(Dispatchers.Main) { fyi.nnx.needle.video.OutputDelay.again() } }
        }
        // Which sources are on, and the marks of library albums and artists, follow the library.
        scope.launch { fyi.nnx.needle.ui.followSources() }
        // The Discord status, when this build can show it and Discord is on the phone: once
        // Needle is opened or plays.
        Discord.load(this)
        if (Discord.available && Discord.installed(this)) {
            scope.launch(Dispatchers.IO) {
                while (!opened.isCompleted && _playback.value?.playing != true) delay(1000)
                core.startDiscord()
            }
        }
        // A USB DAC's bit-perfect mixer, followed as it comes and goes.
        fyi.nnx.needle.ui.followUsbMixer(this)
        // A reading notice left from a run that was closed mid-read.
        ScanNotice.hide(this)
        registerActivityLifecycleCallbacks(object : ActivityLifecycleCallbacks {
            override fun onActivityStarted(activity: android.app.Activity) {
                visible++
                wake()
                fyi.nnx.needle.video.VideoShow.foreground(true)
                opened.complete(Unit)
            }
            override fun onActivityStopped(activity: android.app.Activity) {
                visible--
                // Out of sight (the background, the screen off): a video's picture stops.
                if (visible <= 0) fyi.nnx.needle.video.VideoShow.foreground(false)
            }
            override fun onActivityCreated(activity: android.app.Activity, state: android.os.Bundle?) {}
            override fun onActivityResumed(activity: android.app.Activity) {}
            override fun onActivityPaused(activity: android.app.Activity) {}
            override fun onActivitySaveInstanceState(activity: android.app.Activity, state: android.os.Bundle) {}
            override fun onActivityDestroyed(activity: android.app.Activity) {}
        })
        scope.launch {
            var wasScanning = false
            // The core's last playback error: each new one is said once, as on the computer.
            var error: String? = null
            // Video follows the phone even while the widgets show the computer.
            var previousLocal: Playback? = null
            while (isActive) {
                val pc = _remote.value
                val local = notificationSample?.fresh(
                    android.os.SystemClock.uptimeMillis(), backgroundIdle && !wasScanning, pc != null || _remoteShown.value,
                ) ?: core.playback()
                // Once shown, the computer's player stays while nothing plays here, so pausing
                // the computer does not swap it for the phone's paused song.
                val showPc = pc?.current != null && !local.playing &&
                    (pc.playing || local.current == null || _remoteShown.value)
                _remoteShown.value = showPc
                val playback = if (showPc) fyi.nnx.needle.ui.Live.shape(pc!!).asPlayback() else local
                // A source's song plays with the cover its source gave (a link).
                val previousShown = _playback.value
                _playback.value = playback
                // A music video's picture follows the playing item (on the main thread),
                // skipping idle Main dispatches when no video or switch is active and unchanged.
                // The Song view still preloads the paired video's first frame.
                if (local.followVideoAfter(previousLocal)) {
                    launch(Dispatchers.Main) { fyi.nnx.needle.video.VideoShow.follow(local) }
                }
                previousLocal = local
                if (local.error != error) {
                    error = local.error
                    error?.let { fyi.nnx.needle.ui.showMessage(it) }
                }
                // The widgets follow the song and play or pause.
                if (playback.widgetsChangedSince(previousShown)) {
                    launch { updateWidgets(this@NeedleApp, recent = false) }
                }
                val scan = core.scanStatus()
                _scan.value = scan
                if (scan.running) ScanNotice.show(this@NeedleApp, scan)
                if (wasScanning && !scan.running) {
                    libraryChanged()
                    ScanNotice.hide(this@NeedleApp)
                    launch { updateWidgets(this@NeedleApp) }
                }
                if (wasScanning != scan.running) artistPicturesAllowed()
                wasScanning = scan.running
                // Out of sight, one look a second is enough for the widgets and a watch.
                // Just after a widget's press too, so the widget shows it at once.
                val wait = when {
                    !backgroundIdle || scan.running -> 200L
                    playback.playing -> 1000L
                    else -> 2000L
                }
                kotlinx.coroutines.withTimeoutOrNull(wait) { wakeUp.receive() }
            }
        }
        // Needle on the computer, once a second while connected to it; slower while backgrounded and idle.
        scope.launch(Dispatchers.IO) {
            while (isActive) {
                val heard = if (core.pcConnected()) runCatching { core.pcState() }.getOrNull() else null
                if (heard != null) fyi.nnx.needle.ui.Live.heardAt = android.os.SystemClock.uptimeMillis()
                _remote.value = heard
                val wait = when {
                    _remoteShown.value -> 700L
                    visible > 0 || heard != null -> 1500L
                    else -> 5000L
                }
                delay(wait)
            }
        }
        // A newer Needle, asked about once a day when that is on (Settings › About). Never in
        // the Play build: Google Play updates it, and Needle asks nobody. Never in Needle M3E: a
        // test build beside Needle, it must never offer the normal Needle.
        if (!BuildConfig.PLAY && !BuildConfig.M3E) scope.launch(Dispatchers.IO) {
            val prefs = getSharedPreferences("needle", MODE_PRIVATE)
            val last = prefs.getLong("lastUpdateCheck", 0L)
            val now = System.currentTimeMillis()
            val on = runCatching { core.playbackSettings().checkUpdates }.getOrDefault(false)
            if (on && now - last > 24 * 3600 * 1000L) {
                delay(8000)
                // Started without a screen (a widget, a car): the news waits for one, as a
                // message with nobody to see it would be lost, and not asked again for a day.
                while (visible == 0) delay(5000)
                runCatching { core.checkUpdate() }.onSuccess { found ->
                    prefs.edit().putLong("lastUpdateCheck", now).apply()
                    if (found != null) fyi.nnx.needle.ui.showMessage("Needle ${found.version} is out. Get it in Settings › About.")
                }
            }
        }
        // The first time someone opens Needle in this run, and only then: a start with no screen
        // (the phone's restart, a widget, the tile, an alarm) leaves all of this for later.
        scope.launch(Dispatchers.IO) {
            opened.await()
            NeedleLog.info("Opened: reading the music folders again")
            WakeAlarm.followBoot(this@NeedleApp)
            // The songs' own lyrics, slowly, for Search.
            runCatching { core.startReadingLyrics() }
            // The background search for artists' pictures may start now.
            artistPicturesAllowed()
            // Crash reports from earlier runs, when that is on; never from an emulator (a test run
            // on a PC: its reports stay in its own folder, so the bucket holds the listeners' only).
            if (!CrashCatcher.emulator) runCatching { core.sendCrashReports() }
            // Read the music folders again, for songs added since.
            if (runCatching { core.folders() }.getOrDefault(emptyList()).isNotEmpty()) {
                core.rescan()
                // A quick scan can begin and end between two looks of the loop above: the lists
                // are read again once it has ended, whatever the loop saw.
                delay(500)
                while (runCatching { core.scanStatus().running }.getOrDefault(false)) delay(500)
                libraryChanged()
            }
        }
    }

    /**
     * Apple Music: its source in the core and the kept sign-in. Apple's pass is asked for only
     * while the listener is signed in (or signing in): with no sign-in, Apple is sent nothing.
     */
    private fun startAppleMusic() {
        if (fyi.nnx.needle.applemusic.AppleMusicHost.stand != null) return
        fyi.nnx.needle.applemusic.AppleMusicToken.gate.signedIn = runCatching { core.appleMusicUserToken() != null }.getOrDefault(false)
        fyi.nnx.needle.ui.Sources.appleSignedIn.value = fyi.nnx.needle.applemusic.AppleMusicToken.gate.signedIn
        runCatching {
            core.appleMusicStart(object : fyi.nnx.needle.core.AppleMusicTokens {
                override fun developerToken(refused: Boolean): String? = fyi.nnx.needle.applemusic.AppleMusicToken.developerToken(refused)
            })
        }
    }

    companion object {
        lateinit var instance: NeedleApp
            private set
    }
}
