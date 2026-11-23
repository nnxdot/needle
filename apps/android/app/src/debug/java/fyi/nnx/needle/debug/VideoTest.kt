package fyi.nnx.needle.debug

import android.app.Application
import android.os.Handler
import android.os.Looper
import android.util.Log
import fyi.nnx.needle.NeedleApp
import java.io.File
import kotlin.concurrent.thread

/**
 * Debug builds only (src/debug): one short live check of a music video's picture, with no tap
 * (the file `files/video-test`: line 1 the plugin's id, line 2 what to search, line 3 how many
 * seconds to play). The plugin must already be in the app's plugins folder. It is turned on, the
 * search is asked once, the first video plays and the full player opens on it; after the time,
 * the music stops and the video's facts go to the log (`adb logcat -s NeedleVideo`). Every
 * request of the picture is counted (and capped by `files/picture-cap`).
 */
object VideoTest {
    private const val TAG = "NeedleVideo"

    fun maybe(app: Application) {
        val lines = File(app.filesDir, "video-test").takeIf { it.isFile }?.readLines()?.map { it.trim() }?.filter { it.isNotEmpty() } ?: return
        val plugin = lines.getOrNull(0) ?: return
        val query = lines.getOrNull(1) ?: return
        val seconds = lines.getOrNull(2)?.toLongOrNull() ?: 60
        val core = NeedleApp.instance.core
        val main = Handler(Looper.getMainLooper())
        thread(name = "needle-video-test") {
            runCatching {
                Thread.sleep(3000)
                core.setPluginEnabled(plugin, true)
                val source = (1..30).firstNotNullOfOrNull {
                    core.catalogueSources().firstOrNull { it.id == plugin } ?: run { Thread.sleep(500); null }
                } ?: error("the plugin $plugin is not there")
                Log.i(TAG, "video test: searching ${source.name} for \"$query\"")
                val group = core.catalogueSearchSource(source.id, query, 0u)
                group.error?.let { error("the search failed: $it") }
                val video = group.videos.firstOrNull() ?: error("the search gave no video")
                Log.i(TAG, "video test: playing \"${video.title}\" (${group.videos.size} videos found)")
                val started = android.os.SystemClock.elapsedRealtime()
                main.post { core.playCatalogueVideos(listOf(video), 0u) }
                Thread.sleep(1500)
                main.post { fyi.nnx.needle.ui.Ui.showPlayer.tryEmit(Unit) }
                Thread.sleep(seconds * 1000)
                main.post { runCatching { if (core.playback().playing) core.toggle() } }
                Log.i(TAG, "video test: done after ${(android.os.SystemClock.elapsedRealtime() - started) / 1000} s\n" + fyi.nnx.needle.video.PictureEngine.Facts.text())
            }.onFailure { Log.i(TAG, "video test: stopped: ${it.message}") }
        }
    }
}
