package fyi.nnx.needle.debug

import android.app.Application
import android.net.Uri
import android.webkit.WebResourceResponse
import fyi.nnx.needle.ui.WebSignIns
import java.io.ByteArrayInputStream
import java.io.File
import java.net.HttpURLConnection
import java.net.URL

/**
 * Debug builds only: a web sign-in with no real service. When the file `files/test-web-sign-in`
 * holds an address on this PC (`http://10.0.2.2:8097`), the sign-in window's pages on made-up
 * hosts (`*.example.com`, and `127.0.0.1`, a cookie site the core lets a test use) come from there:
 * `https://accounts.example.com/sign-in` is `<address>/accounts.example.com/sign-in`. Its pages
 * set made-up cookies with JavaScript. A release build has none of this.
 */
object WebSignInTest {
    fun maybe(app: Application) {
        val base = File(app.filesDir, "test-web-sign-in").takeIf { it.isFile }?.readText()?.trim()?.ifEmpty { null } ?: return
        WebSignIns.testPages = { uri -> if (uri.host?.endsWith(".example.com") == true || uri.host == "127.0.0.1") fetch(base, uri) else null }
    }

    private fun fetch(base: String, uri: Uri): WebResourceResponse? = runCatching {
        val link = "$base/${uri.host}${uri.encodedPath ?: "/"}" + (uri.encodedQuery?.let { "?$it" } ?: "")
        val c = URL(link).openConnection() as HttpURLConnection
        c.connectTimeout = 3000
        c.readTimeout = 5000
        val code = c.responseCode
        val type = c.contentType?.substringBefore(';')?.trim() ?: "text/html"
        val body = (if (code < 400) c.inputStream else c.errorStream)?.use { it.readBytes() } ?: ByteArray(0)
        WebResourceResponse(type, "utf-8", code, c.responseMessage ?: "OK", emptyMap(), ByteArrayInputStream(body))
    }.getOrNull()
}
