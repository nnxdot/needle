package fyi.nnx.needle.applemusic

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** The messages of assets/apple-music-player/PROTOCOL.md, both ways, and the page guards. */
class AppleMusicProtocolTest {
    @Test
    fun readsThePagesMessages() {
        assertEquals(
            AppleMusicEvent.Ready(false, "us", "com.widevine.alpha", "3.2526.0", "android"),
            AppleMusicProtocol.parse("""{"type":"ready","authorized":false,"storefront":"us","keySystem":"com.widevine.alpha","musicKitVersion":"3.2526.0","host":"android"}"""),
        )
        assertEquals(
            AppleMusicEvent.State(AppleMusicPlayState.FAILED, "6781024437", AppleMusicErrorCode.NOT_SIGNED_IN, false),
            AppleMusicProtocol.parse("""{"type":"state","state":"failed","id":"6781024437","reason":"not-signed-in"}"""),
        )
        assertEquals(
            AppleMusicEvent.State(AppleMusicPlayState.PLAYING, "1", null, true),
            AppleMusicProtocol.parse("""{"type":"state","state":"playing","id":"1","preview":true}"""),
        )
        assertEquals(AppleMusicEvent.Time(12.5, 200.0), AppleMusicProtocol.parse("""{"type":"time","position":12.5,"duration":200}"""))
        assertEquals(
            AppleMusicEvent.Error(AppleMusicErrorCode.PROTECTION_FAILED, "x", "MEDIA_LICENSE"),
            AppleMusicProtocol.parse("""{"type":"error","code":"protection-failed","plain":"x","detail":"MEDIA_LICENSE"}"""),
        )
        assertEquals(AppleMusicEvent.SignedOut, AppleMusicProtocol.parse("""{"type":"signedOut"}"""))
    }

    @Test
    fun readsTheVolumeInForceAndTheKeySystem() {
        assertEquals(
            AppleMusicEvent.Time(3.0, 30.0, AppleMusicVolume(0.5, true)),
            AppleMusicProtocol.parse("""{"type":"time","position":3,"duration":30,"volume":0.5,"volumeApplied":true}"""),
        )
        assertEquals(
            AppleMusicEvent.State(AppleMusicPlayState.PLAYING, "1", null, false, "com.apple.fps.1_0", AppleMusicVolume(1.0, false)),
            AppleMusicProtocol.parse("""{"type":"state","state":"playing","id":"1","keySystem":"com.apple.fps.1_0","volume":1,"volumeApplied":false}"""),
        )
        // Only one of the two: not told.
        assertEquals(AppleMusicEvent.Time(1.0, 2.0, null), AppleMusicProtocol.parse("""{"type":"time","position":1,"duration":2,"volume":0.5}"""))
    }

    @Test
    fun unknownThingsAreSafe() {
        assertNull(AppleMusicProtocol.parse("not json"))
        assertNull(AppleMusicProtocol.parse("""{"type":"later"}"""))
        assertNull(AppleMusicProtocol.parse("""{"type":"state","state":"flying","id":"1"}"""))
        val e = AppleMusicProtocol.parse("""{"type":"error","code":"new-code","plain":"p"}""") as AppleMusicEvent.Error
        assertEquals(AppleMusicErrorCode.UNKNOWN, e.code)
        assertNull(e.detail)
    }

    @Test
    fun theUserTokenNeverPrints() {
        val a = AppleMusicProtocol.parse("""{"type":"authorized","userToken":"SECRET-123","storefront":"gb"}""") as AppleMusicEvent.Authorized
        assertEquals("SECRET-123", a.userToken)
        assertFalse(a.toString().contains("SECRET"))
    }

    @Test
    fun writesTheHostsMessages() {
        val c = JSONObject(AppleMusicProtocol.configure("dev", null, "", "Needle", "2.0.7"))
        assertEquals("configure", c.getString("type"))
        assertEquals("dev", c.getString("developerToken"))
        assertFalse(c.has("userToken"))
        assertFalse(c.has("storefront"))
        val l = JSONObject(AppleMusicProtocol.load("i.abc", AppleMusicSongKind.LIBRARY_SONG, 30.0, false))
        assertEquals("library-song", l.getString("kind"))
        assertEquals(30.0, l.getDouble("startAt"), 0.0)
        assertFalse(l.has("allowPreview"))
        assertFalse(JSONObject(AppleMusicProtocol.load("1", AppleMusicSongKind.SONG, null, false)).has("startAt"))
        assertEquals(1.0, JSONObject(AppleMusicProtocol.volume(3.0)).getDouble("value"), 0.0)
        assertEquals(0.0, JSONObject(AppleMusicProtocol.seek(-4.0)).getDouble("seconds"), 0.0)
        assertEquals("volume", JSONObject(AppleMusicProtocol.volume(0.5)).getString("type"))
    }

    @Test
    fun theScriptPassesOneString() {
        val s = AppleMusicProtocol.script(AppleMusicProtocol.load("1\"); alert(1); (\"", AppleMusicSongKind.SONG, null, false))
        assertTrue(s.startsWith("window.needleReceive&&window.needleReceive(\""))
        assertTrue(s.endsWith("\")"))
        // The id cannot end the string: every quote inside is escaped.
        val inner = s.removePrefix("window.needleReceive&&window.needleReceive(").removeSuffix(")")
        assertFalse(Regex("(?<!\\\\)\"").findAll(inner.drop(1).dropLast(1)).any())
    }

    @Test
    fun onlyApplesHttpsPagesMayOpen() {
        assertTrue(AppleMusicProtocol.isAppleSignIn("https://authorize.music.apple.com/woa?a=1"))
        assertTrue(AppleMusicProtocol.isAppleSignIn("https://idmsa.apple.com/"))
        assertTrue(AppleMusicProtocol.isAppleSignIn("https://apple.com/"))
        assertFalse(AppleMusicProtocol.isAppleSignIn("http://authorize.music.apple.com/"))
        assertFalse(AppleMusicProtocol.isAppleSignIn("https://apple.com.evil.example/"))
        assertFalse(AppleMusicProtocol.isAppleSignIn("https://evilapple.com/"))
        assertFalse(AppleMusicProtocol.isAppleSignIn("https://user@evil.example/"))
        assertFalse(AppleMusicProtocol.isAppleSignIn("javascript:alert(1)"))
        assertFalse(AppleMusicProtocol.isAppleSignIn(null))
    }

    @Test
    fun thePlayerPageIsOnlyNeedlesOrigin() {
        assertTrue(AppleMusicProtocol.isPlayerPage("https://needle.localhost/index.html"))
        assertTrue(AppleMusicProtocol.isPlayerPage("https://needle.localhost"))
        assertFalse(AppleMusicProtocol.isPlayerPage("http://needle.localhost/index.html"))
        assertFalse(AppleMusicProtocol.isPlayerPage("https://needle.localhost:8443/"))
        assertFalse(AppleMusicProtocol.isPlayerPage("https://needle.localhost.evil.example/"))
        assertEquals("authorize.music.apple.com", AppleMusicProtocol.hostOf("https://authorize.music.apple.com/woa?a=secret"))
    }
}
