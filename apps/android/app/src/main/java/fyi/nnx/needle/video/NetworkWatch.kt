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
                /** The current network's addresses, as last seen ("another address" is a change). */
                private var addresses: Set<String> = emptySet()
                private var first = true

                override fun onAvailable(network: Network) {
                    val other = current != null && current != network
                    current = network
                    addresses = manager.getLinkProperties(network)?.linkAddresses?.map { it.address.hostAddress ?: "" }?.toSet() ?: emptySet()
                    // The first network at start is no change: its metered value only (a network
                    // that comes after none at start is "back").
                    val atStart = first && online
                    first = false
                    if (atStart) {
                        online = true
                        offlineSince = 0L
                        metered(manager.isActiveNetworkMetered)
                        PictureEngine.note("network there at start")
                        return
                    }
                    told(true, if (other) "changed" else "back")
                }

                override fun onCapabilitiesChanged(network: Network, caps: NetworkCapabilities) {
                    // Signal, speed estimate and the other capabilities change often on mobile
                    // data: never a change of the network (DESIGN part 18, late). Only a network
                    // that was lost and is validated again is "back" (once: told sets online).
                    if (network == current && !online && caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_VALIDATED)) told(true, "back")
                }

                override fun onLinkPropertiesChanged(network: Network, link: android.net.LinkProperties) {
                    if (network != current) return
                    val now = link.linkAddresses.map { it.address.hostAddress ?: "" }.toSet()
                    if (now == addresses) return
                    val before = addresses
                    addresses = now
                    // Another address on the same network (a new one, not only one more or less
                    // of the same kind kept): a real change.
                    if (before.isNotEmpty() && (now - before).isNotEmpty()) told(true, "changed address")
                }

                override fun onLost(network: Network) {
                    if (current != network) return
                    current = null
                    addresses = emptySet()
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
        if (up) {
            val manager = fyi.nnx.needle.NeedleApp.instance.getSystemService(ConnectivityManager::class.java)
            tell(manager?.isActiveNetworkMetered ?: false)
        }
        lock.withLock {
            generation++
            changed.signalAll()
        }
    }

    /** Debug builds' test only (src/debug VideoTest): tell at each capability change, as before. */
    @Volatile
    var tellEachForTest = false

    /** The metered value last told to the core (null: none yet). */
    private var toldMetered: Boolean? = null
    /** How many times the core was told, since start (Video facts). */
    @Volatile
    var tellings = 0
        private set

    /**
     * A metered value seen on the same network (each capability change): told to the core only
     * when it is another one than the last told (rare). True when it was told.
     */
    fun metered(value: Boolean): Boolean {
        synchronized(this) { if (toldMetered == value && !tellEachForTest) return false }
        tell(value)
        return true
    }

    /** Tells the core: "the network changed", with its metered value. */
    private fun tell(value: Boolean) {
        synchronized(this) { toldMetered = value; tellings++ }
        PictureEngine.note("core told: network changed (metered=$value)")
        runCatching { fyi.nnx.needle.NeedleApp.instance.core.setMetered(value) }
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
