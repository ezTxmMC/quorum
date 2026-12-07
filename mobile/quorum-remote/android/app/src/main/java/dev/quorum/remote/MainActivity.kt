package dev.quorum.remote

import android.annotation.SuppressLint
import android.app.Activity
import android.content.ClipData
import android.content.Intent
import android.content.pm.PackageInfo
import android.content.pm.PackageManager
import android.graphics.Color
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.Settings
import android.view.View
import android.view.WindowInsets
import android.webkit.JavascriptInterface
import android.webkit.WebResourceRequest
import android.webkit.WebSettings
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.FrameLayout
import android.widget.TextView
import java.io.File
import java.security.MessageDigest

class MainActivity : Activity() {
    private var webView: WebView? = null
    private var pendingApkFileName: String? = null
    private var appVersionName: String = "1.0.0"
    private var appVersionCode: Int = 1

    @SuppressLint("SetJavaScriptEnabled")
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        readInstalledVersion()

        val background = Color.parseColor("#171A21")
        val root = FrameLayout(this).apply {
            setBackgroundColor(background)
        }

        // Apply system bar and IME insets once at the native root so the WebView never adds double top padding.
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            root.setOnApplyWindowInsetsListener { view, insets ->
                val bars = insets.getInsets(WindowInsets.Type.systemBars() or WindowInsets.Type.ime())
                view.setPadding(bars.left, bars.top, bars.right, bars.bottom)
                insets
            }
        }

        val bridgeUrl = runCatching {
            NativeBridge.start(filesDir.absolutePath, appVersionName, appVersionCode)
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
            addJavascriptInterface(AndroidBridge(), "QuorumAndroid")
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

    override fun onResume() {
        super.onResume()
        val pending = pendingApkFileName ?: return
        if (packageManager.canRequestPackageInstalls()) {
            pendingApkFileName = null
            launchApkInstaller(pending)
        }
    }

    @Deprecated("Deprecated in Java")
    override fun onBackPressed() {
        val view = webView
        if (view != null) {
            view.evaluateJavascript(
                "(function(){ return window.__quorumHandleBack ? window.__quorumHandleBack() : false; })()",
            ) { result ->
                if (result != "true") {
                    runOnUiThread {
                        if (view.canGoBack()) {
                            view.goBack()
                        } else {
                            finish()
                        }
                    }
                }
            }
            return
        }
        super.onBackPressed()
    }

    override fun onDestroy() {
        webView?.destroy()
        webView = null
        super.onDestroy()
    }

    private fun readInstalledVersion() {
        runCatching {
            val info = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                packageManager.getPackageInfo(
                    packageName,
                    android.content.pm.PackageManager.PackageInfoFlags.of(0),
                )
            } else {
                @Suppress("DEPRECATION")
                packageManager.getPackageInfo(packageName, 0)
            }
            appVersionName = info.versionName ?: "1.0.0"
            appVersionCode = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
                info.longVersionCode.toInt()
            } else {
                @Suppress("DEPRECATION")
                info.versionCode
            }
        }
    }

    private fun readSigningDigests(info: PackageInfo?): Set<String> {
        if (info == null) return emptySet()
        val signatures = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            val signingInfo = info.signingInfo ?: return emptySet()
            if (signingInfo.hasMultipleSigners()) {
                signingInfo.apkContentsSigners
            } else {
                signingInfo.signingCertificateHistory
            }
        } else {
            @Suppress("DEPRECATION")
            info.signatures
        } ?: return emptySet()

        val md = MessageDigest.getInstance("SHA-256")
        return signatures.map { sig ->
            md.digest(sig.toByteArray()).joinToString("") { byte -> "%02x".format(byte) }
        }.toSet()
    }

    private fun validateUpdateApk(apkFile: File): String? {
        val archiveInfo = runCatching {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                packageManager.getPackageArchiveInfo(
                    apkFile.absolutePath,
                    PackageManager.PackageInfoFlags.of(PackageManager.GET_SIGNING_CERTIFICATES.toLong()),
                )
            } else if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
                @Suppress("DEPRECATION")
                packageManager.getPackageArchiveInfo(apkFile.absolutePath, PackageManager.GET_SIGNING_CERTIFICATES)
            } else {
                @Suppress("DEPRECATION")
                packageManager.getPackageArchiveInfo(apkFile.absolutePath, PackageManager.GET_SIGNATURES)
            }
        }.getOrNull() ?: return "error:Die heruntergeladene APK-Datei konnte nicht gelesen werden."

        if (archiveInfo.packageName != packageName) {
            return "error:Ungültige Paket-ID in der APK (${archiveInfo.packageName})."
        }

        val archiveVersionCode = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            archiveInfo.longVersionCode
        } else {
            @Suppress("DEPRECATION")
            archiveInfo.versionCode.toLong()
        }
        if (archiveVersionCode < appVersionCode.toLong()) {
            return "error:Update-Build ($archiveVersionCode) ist älter als die installierte Version ($appVersionCode)."
        }

        val installedInfo = runCatching {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                packageManager.getPackageInfo(
                    packageName,
                    PackageManager.PackageInfoFlags.of(PackageManager.GET_SIGNING_CERTIFICATES.toLong()),
                )
            } else if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
                @Suppress("DEPRECATION")
                packageManager.getPackageInfo(packageName, PackageManager.GET_SIGNING_CERTIFICATES)
            } else {
                @Suppress("DEPRECATION")
                packageManager.getPackageInfo(packageName, PackageManager.GET_SIGNATURES)
            }
        }.getOrNull()

        val installedDigests = readSigningDigests(installedInfo)
        val archiveDigests = readSigningDigests(archiveInfo)
        if (installedDigests.isNotEmpty() && archiveDigests.isNotEmpty() && installedDigests.intersect(archiveDigests).isEmpty()) {
            return "signature:Die Signatur des Updates weicht von der installierten App ab. Bitte Quorum Remote einmal deinstallieren und das neue Release direkt von GitHub installieren."
        }
        return null
    }

    private fun launchApkInstaller(fileName: String): String {
        val clean = File(fileName).name
        if (!clean.endsWith(".apk")) {
            return "error:Ungültiger APK-Dateiname."
        }
        val apkFile = File(File(filesDir, "updates"), clean)
        if (!apkFile.isFile) {
            return "error:Update-Datei wurde nicht gefunden."
        }
        validateUpdateApk(apkFile)?.let { return it }

        if (!packageManager.canRequestPackageInstalls()) {
            pendingApkFileName = clean
            val permIntent = Intent(
                Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,
                Uri.parse("package:$packageName"),
            ).apply {
                addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            }
            runCatching { startActivity(permIntent) }
            return "permission"
        }

        val apkUri = Uri.parse("content://$packageName.apkprovider/$clean")
        val installIntent = Intent(Intent.ACTION_VIEW).apply {
            setDataAndType(apkUri, "application/vnd.android.package-archive")
            clipData = ClipData.newRawUri("apk", apkUri)
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        }
        return runCatching {
            startActivity(installIntent)
            "ok"
        }.getOrElse { error ->
            "error:${error.message ?: error.javaClass.simpleName}"
        }
    }

    private inner class AndroidBridge {
        @JavascriptInterface
        fun installApk(fileName: String): String {
            var outcome = "ok"
            val latch = java.util.concurrent.CountDownLatch(1)
            runOnUiThread {
                outcome = launchApkInstaller(fileName)
                latch.countDown()
            }
            latch.await()
            return outcome
        }

        @JavascriptInterface
        fun openUrl(url: String) {
            runOnUiThread {
                runCatching {
                    startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url)))
                }
            }
        }

        @JavascriptInterface
        fun isAndroid(): Boolean = true
    }
}
