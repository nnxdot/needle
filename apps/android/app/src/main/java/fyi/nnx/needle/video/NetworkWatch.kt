package fyi.nnx.needle.video

import android.content.Context
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.os.SystemClock
import java.util.concurrent.locks.ReentrantLock
import kotlin.concurrent.withLock

/**
 * The network as the system sees it (DESIGN part 18): whether there is one, since when there is
 * none, and each change (back, lost, Wi-Fi to mobile data and back). A read that failed waits
 * here with growing waits and wakes at once when the network is back or has changed.
 */
object NetworkWatch {
    private val lock = ReentrantLock()
    private val changed = lock.newCondition()

    /** Grows with each change of the network (a new one, back, lost, another address). */
    @Volatile
    var generation = 0L
        private set

    @Volatile
    var online = true
        private set

    /** When the network went away (elapsedRealtime), 0 while there is one. */
    @Volatile
    var offlineSince = 0L
        private set

    private var started = false

    fun start(context: Context) {
        if (started) return
        started = true
        val manager = context.getSystemService(ConnectivityManager::class.java) ?: return
        online = manager.activeNetwork != null
        if (!online) offlineSince = SystemClock.elapsedRealtime()
        runCatching {
            manager.registerDefaultNetworkCallback(object : ConnectivityManager.NetworkCallback() {
                private var current: Network? = null

                override fun onAvailable(network: Network) {
                    val other = current != null && current != network
                    current = network
                    told(true, if (other) "changed" else "back")
                }

                override fun onCapabilitiesChanged(network: Network, caps: NetworkCapabilities) {
                    // Validated now (a captive or a slow start): try again at once.
                    if (caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_VALIDATED) && !online) told(true, "back")
                }

                override fun onLost(network: Network) {
                    if (current == network) current = null
                    told(false, "lost")
                }
            })
        }
    }

    private fun told(up: Boolean, what: String) {
        online = up
        offlineSince = if (up) 0L else (offlineSince.takeIf { it > 0 } ?: SystemClock.elapsedRealtime())
        PictureEngine.note("network $what (online=$up)")
        // The core (part 18, the sound's side): a network back or changed is told with its
        // metered value, and the core tries the waiting sound again at once.
        if (up) runCatching {
            val manager = fyi.nnx.needle.NeedleApp.instance.getSystemService(ConnectivityManager::class.java)
            fyi.nnx.needle.NeedleApp.instance.core.setMetered(manager?.isActiveNetworkMetered ?: false)
        }
        lock.withLock {
            generation++
            changed.signalAll()
        }
    }

    /**
     * Waits up to `ms` for a change of the network after `seen` (a generation); true when the
     * network changed (try again at once), false when the time is up.
     */
    fun waitChange(seen: Long, ms: Long): Boolean = lock.withLock {
        var left = java.util.concurrent.TimeUnit.MILLISECONDS.toNanos(ms)
        while (generation == seen && left > 0) left = changed.awaitNanos(left)
        generation != seen
    }

    /** The waits between tries (part 18): about 1, 2, 4, 8 s, then every 15 s. */
    fun backoff(tries: Int): Long = when (tries) {
        0 -> 1_000
        1 -> 2_000
        2 -> 4_000
        3 -> 8_000
        else -> 15_000
    }
}
