package fyi.nnx.needle.applemusic

import org.json.JSONObject
import java.net.URI

/*
 * The messages between Needle and the Apple Music player page
 * (assets/apple-music-player/PROTOCOL.md, the one contract for every system). Plain Kotlin and
 * org.json, so the unit tests read them without a device.
 */

/** The state of the loaded song, as the page tells it. */
enum class AppleMusicPlayState(val wire: String) {
    LOADING("loading"),
    PLAYING("playing"),
    PAUSED("paused"),
    ENDED("ended"),
    FAILED("failed"),
    ;

    companion object {
        fun fromWire(s: String?): AppleMusicPlayState? = entries.firstOrNull { it.wire == s }
    }
}

/** The page's error codes. A code Needle does not know is [UNKNOWN]. */
enum class AppleMusicErrorCode(val wire: String) {
    NOT_SIGNED_IN("not-signed-in"),
    NO_PLAN("no-plan"),
    NOT_IN_CATALOGUE("not-in-catalogue"),
    PROTECTION_FAILED("protection-failed"),
    NETWORK("network"),
    TOKEN_REFUSED("token-refused"),
    UNKNOWN("unknown"),
    ;

    companion object {
        fun fromWire(s: String?): AppleMusicErrorCode = entries.firstOrNull { it.wire == s } ?: UNKNOWN
    }
}

/** What `load` gets: a catalogue song, or a song in the listener's own Apple Music library. */
enum class AppleMusicSongKind(val wire: String) { SONG("song"), LIBRARY_SONG("library-song") }

/**
 * The volume really in force on the page's media element ([inForce], 0 to 1), and whether it is
 * the volume Needle asked for ([applied]). `applied == false` after a volume other than 1:
 * this player cannot set its volume (use the system's media volume).
 */
data class AppleMusicVolume(val inForce: Double, val applied: Boolean)

/** What the player tells: the page's messages, and a few of the host's own. */
sealed interface AppleMusicEvent {
    /** The page finished loading. Send `configure` now (again after [PageGone]). */
    data object PageLoaded : AppleMusicEvent

    /** The page's process died or was killed; a new page loads and forgets everything. */
    data class PageGone(val crashed: Boolean) : AppleMusicEvent

    data class Ready(
        val authorized: Boolean,
        val storefront: String,
        val keySystem: String,
        val musicKitVersion: String,
        val host: String,
        val volume: AppleMusicVolume? = null,
    ) : AppleMusicEvent

    /** Signed in. [userToken] is a secret: the caller keeps it in the credential store. */
    class Authorized(val userToken: String, val storefront: String) : AppleMusicEvent {
        override fun toString() = "Authorized(storefront=$storefront, userToken=<hidden>)"
        override fun equals(other: Any?) = other is Authorized && other.userToken == userToken && other.storefront == storefront
        override fun hashCode() = 31 * userToken.hashCode() + storefront.hashCode()
    }

    data object SignedOut : AppleMusicEvent

    data class State(
        val state: AppleMusicPlayState,
        val id: String,
        val reason: AppleMusicErrorCode?,
        val preview: Boolean,
        /** With `playing`, when known: the copy protection in use. */
        val keySystem: String? = null,
        val volume: AppleMusicVolume? = null,
    ) : AppleMusicEvent

    data class Time(val position: Double, val duration: Double, val volume: AppleMusicVolume? = null) : AppleMusicEvent

    data class Error(val code: AppleMusicErrorCode, val plain: String, val detail: String?) : AppleMusicEvent

    /** The host refused a page or a popup that is not Apple's sign-in. Only the host name. */
    data class Refused(val host: String) : AppleMusicEvent

    /** Apple's sign-in window opened or closed. */
    data class SignInWindow(val open: Boolean) : AppleMusicEvent

    /** The web view could not start (no Android System WebView, or one being updated). */
    data class NoWebView(val reason: String) : AppleMusicEvent
}

internal object AppleMusicProtocol {
    const val HOST = "needle.localhost"
    const val ORIGIN = "https://$HOST"
    const val PAGE = "$ORIGIN/index.html"

    /** One message from the page, or `null` for one Needle does not know (ignored). */
    fun parse(json: String): AppleMusicEvent? {
        val m = runCatching { JSONObject(json) }.getOrNull() ?: return null
        return when (m.optString("type")) {
            "ready" -> AppleMusicEvent.Ready(
                authorized = m.optBoolean("authorized"),
                storefront = m.optString("storefront"),
                keySystem = m.optString("keySystem"),
                musicKitVersion = m.optString("musicKitVersion"),
                host = m.optString("host"),
                volume = volumeOf(m),
            )
            "authorized" -> AppleMusicEvent.Authorized(m.optString("userToken"), m.optString("storefront"))
            "signedOut" -> AppleMusicEvent.SignedOut
            "state" -> {
                val state = AppleMusicPlayState.fromWire(m.optString("state")) ?: return null
                AppleMusicEvent.State(
                    state = state,
                    id = m.optString("id"),
                    reason = if (m.has("reason")) AppleMusicErrorCode.fromWire(m.optString("reason")) else null,
                    preview = m.optBoolean("preview"),
                    keySystem = m.optString("keySystem").ifEmpty { null },
                    volume = volumeOf(m),
                )
            }
            "time" -> AppleMusicEvent.Time(m.optDouble("position", 0.0).finite(), m.optDouble("duration", 0.0).finite(), volumeOf(m))
            "error" -> AppleMusicEvent.Error(
                code = AppleMusicErrorCode.fromWire(m.optString("code")),
                plain = m.optString("plain"),
                detail = if (m.has("detail")) m.optString("detail") else null,
            )
            else -> null
        }
    }

    private fun Double.finite() = if (isFinite()) this else 0.0

    /** The optional `volume` / `volumeApplied` pair; `null` when the page did not tell both. */
    private fun volumeOf(m: JSONObject): AppleMusicVolume? {
        if (!m.has("volume") || !m.has("volumeApplied")) return null
        val v = m.optDouble("volume", Double.NaN)
        if (!v.isFinite()) return null
        return AppleMusicVolume(v.coerceIn(0.0, 1.0), m.optBoolean("volumeApplied"))
    }

    private fun message(type: String, fill: JSONObject.() -> Unit = {}): String =
        JSONObject().put("type", type).apply(fill).toString()

    fun configure(developerToken: String, userToken: String?, storefront: String?, appName: String, appBuild: String) =
        message("configure") {
            put("developerToken", developerToken)
            if (!userToken.isNullOrEmpty()) put("userToken", userToken)
            if (!storefront.isNullOrEmpty()) put("storefront", storefront)
            put("appName", appName)
            put("appBuild", appBuild)
        }

    fun authorize() = message("authorize")
    fun unauthorize() = message("unauthorize")

    fun load(id: String, kind: AppleMusicSongKind, startAt: Double?, allowPreview: Boolean) = message("load") {
        put("id", id)
        put("kind", kind.wire)
        if (startAt != null && startAt > 0 && startAt.isFinite()) put("startAt", startAt)
        if (allowPreview) put("allowPreview", true)
    }

    fun play() = message("play")
    fun pause() = message("pause")
    fun seek(seconds: Double) = message("seek") { put("seconds", if (seconds.isFinite()) seconds.coerceAtLeast(0.0) else 0.0) }
    fun volume(value: Double) = message("volume") { put("value", if (value.isFinite()) value.coerceIn(0.0, 1.0) else 1.0) }
    fun stop() = message("stop")

    /** The script that hands one message to the page (a JSON string, which the page parses). */
    fun script(json: String) = "window.needleReceive&&window.needleReceive(${JSONObject.quote(json)})"

    private fun uri(url: String?): URI? = url?.let { runCatching { URI(it) }.getOrNull() }

    /** Needle's own player page origin: `https://needle.localhost` (any path, no other port). */
    fun isPlayerPage(url: String?): Boolean {
        val u = uri(url) ?: return false
        return u.scheme.equals("https", ignoreCase = true) && u.host.equals(HOST, ignoreCase = true) && u.port == -1
    }

    /** Apple's sign-in pages: `https` on apple.com or one of its subdomains, and nothing else. */
    fun isAppleSignIn(url: String?): Boolean {
        val u = uri(url) ?: return false
        if (!u.scheme.equals("https", ignoreCase = true) || u.userInfo != null) return false
        val host = u.host?.lowercase()?.trimEnd('.') ?: return false
        return host == "apple.com" || host.endsWith(".apple.com")
    }

    /** Only the host of a URL, for a refusal that is shown (a URL can hold a token). */
    fun hostOf(url: String?): String = uri(url)?.host ?: "(no host)"
}
