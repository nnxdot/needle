package fyi.nnx.needle.video

import android.content.Context
import android.media.AudioAttributes
import android.media.AudioDeviceCallback
import android.media.AudioDeviceInfo
import android.media.AudioFormat
import android.media.AudioManager
import android.media.AudioTimestamp
import android.media.AudioTrack
import android.os.Handler
import android.os.Looper
import fyi.nnx.needle.NeedleApp
import kotlin.concurrent.thread

/**
 * How far behind the clock the ear hears the sound on the route in use (the phone's speaker,
 * wired, Bluetooth, USB), told to the core (`set_output_latency`), so a video's picture shows the
 * frame the listener hears, not one ahead of it. Measured again when the route changes.
 *
 * Android has no public number for a route's delay (`AudioTrack.getLatency` and
 * `AudioManager.getOutputLatency` are hidden). Its own report of when a sound reaches the
 * device is public: `AudioTrack.getTimestamp` (the frame the device plays at a host time; for
 * Bluetooth it holds the headphones' delay on Android 9 and newer, as the system reports it).
 * So a short SILENT track (volume 0, zeros) plays for about a second on the same route and
 * usage as Needle's music, and the delay is the frames that left the track
 * (`playbackHeadPosition`) but have not reached the device yet, at that moment: the mixer, the
 * driver and, on Bluetooth, the headphones. The core's own output buffer before Android is not
 * in it (the core's sound stream is its own, not this track).
 *
 * Needle's own USB driver (it takes the DAC from Android) gives the core its own delay: nothing
 * is passed for it.
 *
 * No trustworthy number (no timestamp in time, a value under 0 or over 1 s): nothing is passed,
 * and the core's own value stands.
 */
object OutputDelay {
    private val main = Handler(Looper.getMainLooper())
    private var started = false
    /** The last value told (seconds), and the route it was for, for the log and the test run. */
    @Volatile
    var told: Pair<String, Double?>? = null
        private set

    fun start(context: Context) {
        if (started) return
        started = true
        val audio = context.getSystemService(AudioManager::class.java) ?: return
        audio.registerAudioDeviceCallback(object : AudioDeviceCallback() {
            override fun onAudioDevicesAdded(added: Array<out AudioDeviceInfo>) = later(audio)
            override fun onAudioDevicesRemoved(removed: Array<out AudioDeviceInfo>) = later(audio)
        }, main)
        later(audio)
    }

    /** USB taken by Needle's driver, or given back: measured again. */
    fun again() {
        val audio = NeedleApp.instance.getSystemService(AudioManager::class.java) ?: return
        later(audio)
    }

    /** A moment after a change, when the route has settled. */
    private fun later(audio: AudioManager) {
        main.removeCallbacksAndMessages(this)
        main.postAtTime({ measure(audio) }, this, android.os.SystemClock.uptimeMillis() + 800)
    }

    private fun measure(audio: AudioManager) {
        // Never measured again while a video plays (P5: the picture would chase a new clock in
        // the middle); a route change waits for the video's end or a pause.
        val now = NeedleApp.instance.playback.value
        if (now?.playing == true && now.current?.isVideo == true && told != null) {
            main.postAtTime({ measure(audio) }, this, android.os.SystemClock.uptimeMillis() + 5_000)
            return
        }
        val route = routeName(audio)
        // Needle's own USB driver gives the core its own delay (it wins while that output
        // plays): nothing from here.
        if (fyi.nnx.needle.UsbDriver.state.value is fyi.nnx.needle.UsbDriver.State.Driving) {
            told = "usb driver" to null
            PictureEngine.note("output delay: Needle's USB driver gives its own")
            return
        }
        thread(name = "needle-output-delay") {
            val seconds = runCatching { measured() }.getOrNull()
            main.post { tell(route, seconds) }
        }
    }

    private fun tell(route: String, seconds: Double?) {
        told = route to seconds
        PictureEngine.note("output delay on $route: ${seconds?.let { "%.3f s".format(it) } ?: "not known (the core's own value stands)"}")
        // Below 0: back to the core's own value.
        runCatching { NeedleApp.instance.core.setOutputLatency(seconds ?: -1.0) }
    }

    /** The route Needle's music goes to now, in a word. */
    private fun routeName(audio: AudioManager): String {
        val outputs = audio.getDevices(AudioManager.GET_DEVICES_OUTPUTS).map { it.type }
        return when {
            outputs.any { it == AudioDeviceInfo.TYPE_BLUETOOTH_A2DP || it == 26 /* BLE headset */ || it == 27 /* BLE speaker */ } -> "bluetooth"
            outputs.any { it == AudioDeviceInfo.TYPE_USB_HEADSET || it == AudioDeviceInfo.TYPE_USB_DEVICE } -> "usb"
            outputs.any { it == AudioDeviceInfo.TYPE_WIRED_HEADPHONES || it == AudioDeviceInfo.TYPE_WIRED_HEADSET } -> "wired"
            else -> "speaker"
        }
    }

    /** About a second of silence on a track of Needle's kind; the delay Android's timestamps give. */
    private fun measured(): Double? {
        val rate = 48_000
        val format = AudioFormat.Builder().setEncoding(AudioFormat.ENCODING_PCM_16BIT).setSampleRate(rate).setChannelMask(AudioFormat.CHANNEL_OUT_STEREO).build()
        val least = AudioTrack.getMinBufferSize(rate, AudioFormat.CHANNEL_OUT_STEREO, AudioFormat.ENCODING_PCM_16BIT)
        val track = AudioTrack.Builder()
            .setAudioAttributes(AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA).setContentType(AudioAttributes.CONTENT_TYPE_MUSIC).build())
            .setAudioFormat(format)
            .setTransferMode(AudioTrack.MODE_STREAM)
            .setBufferSizeInBytes(least * 2)
            .build()
        try {
            track.setVolume(0f)
            val silence = ShortArray(rate / 50 * 2) // 20 ms, stereo
            track.play()
            val stamp = AudioTimestamp()
            val found = mutableListOf<Double>()
            val until = System.nanoTime() + 1_200_000_000L
            while (System.nanoTime() < until) {
                track.write(silence, 0, silence.size)
                if (!track.getTimestamp(stamp) || stamp.framePosition <= 0) continue
                val now = System.nanoTime()
                // Only a fresh stamp (a stuck one is no report of the route).
                if (now - stamp.nanoTime > 200_000_000L) continue
                // The frame the device plays now, by Android's own stamp.
                val atDevice = stamp.framePosition + (now - stamp.nanoTime) * rate / 1e9
                val left = track.playbackHeadPosition.toLong() and 0xFFFFFFFFL
                found += (left - atDevice) / rate
            }
            // The steady part (the first stamps come before the route has started).
            val steady = found.drop(found.size / 2).sorted()
            PictureEngine.note("output delay: ${found.size} stamps, steady ${steady.firstOrNull()?.let { "%.3f".format(it) }} to ${steady.lastOrNull()?.let { "%.3f".format(it) }} s")
            val middle = steady.getOrNull(steady.size / 2) ?: return null
            // Bounded (P5): a phone's route is 0 to 0.5 s; a spread of more than 0.1 s is no steady
            // report. Else nothing, and the core's own value stands.
            val spread = (steady.lastOrNull() ?: middle) - (steady.firstOrNull() ?: middle)
            return middle.takeIf { it in 0.0..0.5 && spread <= 0.1 }
        } finally {
            runCatching { track.stop() }
            track.release()
        }
    }
}
