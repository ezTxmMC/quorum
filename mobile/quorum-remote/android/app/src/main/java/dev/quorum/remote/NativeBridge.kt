package dev.quorum.remote

object NativeBridge {
    init {
        System.loadLibrary("quorum_remote")
    }

    @JvmStatic
    external fun start(dataDir: String, appVersion: String, versionCode: Int): String
}
