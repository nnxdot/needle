package fyi.nnx.needle.applemusic

import android.content.Context
import android.content.Intent
import android.content.MutableContextWrapper
import android.graphics.Color
import android.os.Bundle
import android.util.TypedValue
import android.view.Gravity
import android.view.ViewGroup
import android.webkit.WebView
import android.widget.Button
import android.widget.LinearLayout
import android.widget.TextView
import androidx.activity.ComponentActivity
import androidx.activity.OnBackPressedCallback
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import java.lang.ref.WeakReference

/**
 * Apple's sign-in window: the popup web view MusicKit opens, shown only for the sign-in. It
 * closes when Apple's page calls `window.close()` ([AppleMusicWebPlayer] then calls [dismiss]),
 * or when the listener taps Close or goes back. Started by [AppleMusicWebPlayer] only.
 */
class AppleMusicSignInActivity : ComponentActivity() {
    companion object {
        // Main thread only. The sign-in web view, between its making and its window; let go
        // when the window closes (its context is the application's, or this window's).
        @android.annotation.SuppressLint("StaticFieldLeak")
        private var child: WebView? = null
        private var onClosed: (() -> Unit)? = null
        private var current: WeakReference<AppleMusicSignInActivity>? = null

        internal fun show(context: Context, webView: WebView, closedByListener: () -> Unit) {
            child = webView
            onClosed = closedByListener
            val intent = Intent(context, AppleMusicSignInActivity::class.java)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_NO_ANIMATION)
            runCatching { context.startActivity(intent) }.onFailure {
                child = null
                onClosed = null
                closedByListener()
            }
        }

        /** The window for [webView] was made (it may be behind another app now). */
        internal fun isShowing(webView: WebView) = child === webView && current?.get() != null

        /** Apple is done (or the player stops): the window goes. */
        internal fun dismiss(webView: WebView) {
            if (child !== webView) return
            child = null
            onClosed = null
            current?.get()?.let { a ->
                (webView.parent as? ViewGroup)?.removeView(webView)
                a.finish()
            }
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val w = child
        if (w == null) {
            // Nothing to show (a window from before Needle was restarted).
            finish()
            return
        }
        current = WeakReference(this)
        (w.context as? MutableContextWrapper)?.baseContext = this
        (w.parent as? ViewGroup)?.removeView(w)

        val dark = (resources.configuration.uiMode and android.content.res.Configuration.UI_MODE_NIGHT_MASK) ==
            android.content.res.Configuration.UI_MODE_NIGHT_YES
        val background = if (dark) Color.rgb(0x20, 0x1E, 0x1D) else Color.WHITE
        val text = if (dark) Color.WHITE else Color.BLACK
        val dp = { v: Int -> TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_DIP, v.toFloat(), resources.displayMetrics).toInt() }

        val title = TextView(this).apply {
            setText(fyi.nnx.needle.R.string.apple_music_sign_in)
            setTextColor(text)
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 18f)
            gravity = Gravity.CENTER_VERTICAL
        }
        val close = Button(this).apply {
            setText(fyi.nnx.needle.R.string.apple_music_sign_in_close)
            setOnClickListener { finish() }
        }
        val bar = LinearLayout(this).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(dp(16), dp(4), dp(8), dp(4))
            addView(title, LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f))
            addView(close, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT))
        }
        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(background)
            addView(bar, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
            addView(w, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f))
        }
        // Clear of the system bars, and of the keyboard while Apple's form is typed in.
        ViewCompat.setOnApplyWindowInsetsListener(root) { v, insets ->
            val i = insets.getInsets(WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.ime() or WindowInsetsCompat.Type.displayCutout())
            v.setPadding(i.left, i.top, i.right, i.bottom)
            WindowInsetsCompat.CONSUMED
        }
        setContentView(root)
        w.requestFocus()

        onBackPressedDispatcher.addCallback(this, object : OnBackPressedCallback(true) {
            override fun handleOnBackPressed() {
                val web = child
                if (web != null && web.canGoBack()) web.goBack() else finish()
            }
        })
    }

    override fun onDestroy() {
        if (current?.get() === this) current = null
        val w = child
        if (w != null) (w.parent as? ViewGroup)?.removeView(w)
        if (isFinishing && w != null) {
            // Closed by the listener before Apple was done: MusicKit sees the window closed.
            val closed = onClosed
            child = null
            onClosed = null
            (w.context as? MutableContextWrapper)?.baseContext = applicationContext
            closed?.invoke()
        }
        super.onDestroy()
    }
}
