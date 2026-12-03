package fyi.nnx.needle.applemusic

import org.json.JSONObject
import java.net.HttpURLConnection
import java.net.URL

/*
 * Apple Music's developer pass ("developer token"), as the computer gets it (crates/needle
 * am_token.rs): from Needle's token service at run time, kept in memory only (never on disk,
 * never in a log), asked again when under 30 minutes are left or when Apple refused it, and at
 * most once a minute. No pass is ever put in the app or its build.
 *
 * The pass is asked for only while the listener is signed in to Apple Music, or is signing in
 * ([AppleMusicGate]): with no sign-in, Needle sends Apple nothing and asks for no pass.
 */

/** How getting the pass went, for the Apple Music row in Settings. */
sealed interface TokenState {
    /** Not asked yet. */
    data object Unknown : TokenState
    data object Ready : TokenState
    /** The service has no key (503): "Apple Music is not set up in this build." */
    data object NotSetUp : TokenState
    /** The service could not be reached. */
    data object NoNetwork : TokenState
    /** Anything else, in plain words (for the row; never the pass itself). */
    data class Failed(val why: String) : TokenState
}

/** What one ask of the service gave. */
sealed interface TokenAnswer {
    /** The pass and when it ends (Unix seconds). */
    class Token(val token: String, val expires: Long) : TokenAnswer {
        override fun toString() = "Token(expires=$expires, token=<hidden>)"
    }
    data object NotSetUp : TokenAnswer
    data object NoNetwork : TokenAnswer
    data class Failed(val why: String) : TokenAnswer
}

/**
 * The kept pass and the last ask, apart from the network and the clock so it can be tested.
 * `now` is Unix seconds; `clock` is a monotonic time in milliseconds.
 */
class TokenCache {
    private var token: Pair<String, Long>? = null
    private var askedAt: Long? = null

    var state: TokenState = TokenState.Unknown
        private set

    /** How many times the service was asked (for tests). */
    var asks = 0
        private set

    @Synchronized
    fun get(refused: Boolean, now: Long, clock: Long, ask: () -> TokenAnswer): String? {
        if (refused) token = null
        token?.let { (t, expires) -> if (expires - now > RENEW_BEFORE_S) return t }
        val mayAsk = askedAt.let { it == null || clock - it >= ASK_EVERY_MS }
        if (mayAsk) {
            askedAt = clock
            asks++
            when (val answer = ask()) {
                is TokenAnswer.Token -> if (answer.token.isNotBlank()) {
                    token = answer.token.trim() to answer.expires
                    state = TokenState.Ready
                } else {
                    state = TokenState.Failed("the service gave an empty key")
                }
                TokenAnswer.NotSetUp -> state = TokenState.NotSetUp
                TokenAnswer.NoNetwork -> state = TokenState.NoNetwork
                is TokenAnswer.Failed -> state = TokenState.Failed(answer.why)
            }
        }
        // A pass near its end still works until it ends, while the service cannot be asked.
        return token?.takeIf { it.second > now }?.first
    }

    @Synchronized
    fun forget() {
        token = null
        askedAt = null
    }

    companion object {
        /** A pass with less than this left is asked for again. */
        const val RENEW_BEFORE_S = 30 * 60L

        /** The service is asked at most once in this time. */
        const val ASK_EVERY_MS = 60_000L
    }
}

/**
 * When Needle may ask Apple anything: the listener is signed in, or is signing in now. Closed,
 * the pass is never asked for and so no request reaches Apple (the core's client sends
 * nothing without a pass).
 */
class AppleMusicGate {
    @Volatile var signedIn = false
    @Volatile var signingIn = false
    val open: Boolean get() = signedIn || signingIn
}

/** Needle's token service: the one place its address is written in the app. */
object AppleMusicToken {
    const val SERVICE = "https://needle.nnx.fyi/api/apple-music-token"

    val gate = AppleMusicGate()
    private val cache = TokenCache()

    /** Debug builds only: a stand-in for the service (made-up data; see the debug demo). */
    @Volatile internal var ask: (() -> TokenAnswer)? = null

    /** The pass now, or null. Blocks on the network: never on the main thread. */
    fun developerToken(refused: Boolean): String? {
        if (!gate.open) return null
        return cache.get(refused, System.currentTimeMillis() / 1000, android.os.SystemClock.elapsedRealtime(), ask ?: ::askService)
    }

    val state: TokenState get() = cache.state

    /** "Try again" after no network: the next ask goes at once. */
    fun again() = cache.forget()

    /** One GET to the service. The pass never goes into an error or a log line. */
    private fun askService(): TokenAnswer {
        val connection = try {
            (URL(SERVICE).openConnection() as HttpURLConnection).apply {
                connectTimeout = 15_000
                readTimeout = 15_000
                setRequestProperty("User-Agent", "Needle/${fyi.nnx.needle.BuildConfig.VERSION_NAME}")
            }
        } catch (_: Exception) {
            return TokenAnswer.Failed("Needle could not make a web request")
        }
        return try {
            val status = try {
                connection.responseCode
            } catch (_: java.io.IOException) {
                return TokenAnswer.NoNetwork
            }
            when (status) {
                503 -> TokenAnswer.NotSetUp
                200 -> {
                    val body = connection.inputStream.bufferedReader().use { it.readText() }
                    readAnswer(body)
                }
                else -> TokenAnswer.Failed("the key service answered $status")
            }
        } catch (_: Exception) {
            TokenAnswer.Failed("the key service's answer could not be read")
        } finally {
            connection.disconnect()
        }
    }

    /** `{ "token": "…", "expires": <unix seconds> }`. */
    internal fun readAnswer(body: String): TokenAnswer {
        val o = runCatching { JSONObject(body) }.getOrNull() ?: return TokenAnswer.Failed("the key service's answer could not be read")
        val token = o.optString("token")
        val expires = o.optLong("expires", 0L)
        if (token.isBlank() || expires <= 0L) return TokenAnswer.Failed("the key service's answer could not be read")
        return TokenAnswer.Token(token, expires)
    }
}
