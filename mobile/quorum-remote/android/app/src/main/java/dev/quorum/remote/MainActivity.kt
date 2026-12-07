package dev.quorum.remote

import android.annotation.SuppressLint
import android.app.Activity
import android.content.Intent
import android.graphics.Color
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.view.View
import android.view.WindowInsets
import android.webkit.WebResourceRequest
import android.webkit.WebSettings
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.FrameLayout
import android.widget.TextView

class MainActivity : Activity() {
    private var webView: WebView? = null

    @SuppressLint("SetJavaScriptEnabled")
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        val background = Color.parseColor("#111319")
        val root = FrameLayout(this).apply {
            setBackgroundColor(background)
        }

        // Apply system bar and IME insets on Android 11+ so edge-to-edge API 35 never overlaps header or input.
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            root.setOnApplyWindowInsetsListener { view, insets ->
                val bars = insets.getInsets(WindowInsets.Type.systemBars() or WindowInsets.Type.ime())
                view.setPadding(bars.left, bars.top, bars.right, bars.bottom)
                insets
            }
        }

        val bridgeUrl = runCatching {
            NativeBridge.start(filesDir.absolutePath)
        }.getOrElse { error ->
            "error:${error.message ?: error.javaClass.simpleName}"
        }

        if (bridgeUrl.startsWith("error:")) {
            val errorView = TextView(this).apply {
                text = "Quorum Remote konnte nicht gestartet werden:\n${bridgeUrl.removePrefix("error:")}"
                setTextColor(Color.parseColor("#F1F3F9"))
                textSize = 15f
                setPadding(48, 96, 48, 48)
            }
            root.addView(errorView)
            setContentView(root)
            return
        }

        val view = WebView(this).apply {
            setBackgroundColor(background)
            overScrollMode = View.OVER_SCROLL_NEVER
            settings.apply {
                javaScriptEnabled = true
                domStorageEnabled = true
                useWideViewPort = true
                loadWithOverviewMode = true
                mixedContentMode = WebSettings.MIXED_CONTENT_COMPATIBILITY_MODE
            }
            webViewClient = object : WebViewClient() {
                override fun shouldOverrideUrlLoading(
                    view: WebView?,
                    request: WebResourceRequest?,
                ): Boolean {
                    val target = request?.url ?: return false
                    if (target.host == "127.0.0.1" || target.host == "localhost") {
                        return false
                    }
                    runCatching {
                        startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(target.toString())))
                    }
                    return true
                }
            }
            loadUrl(bridgeUrl)
        }

        webView = view
        root.addView(
            view,
            FrameLayout.LayoutParams(
                FrameLayout.LayoutParams.MATCH_PARENT,
                FrameLayout.LayoutParams.MATCH_PARENT,
            ),
        )
        setContentView(root)
    }

    @Deprecated("Deprecated in Java")
    override fun onBackPressed() {
        val view = webView
        if (view != null && view.canGoBack()) {
            view.goBack()
            return
        }
        super.onBackPressed()
    }

    override fun onDestroy() {
        webView?.destroy()
        webView = null
        super.onDestroy()
    }
}
