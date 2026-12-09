package com.wansaw.netapp

/** JNI bridge to `libnetspot_core.so`. The calls block, so keep them off the main thread. */
object NetspotCore {
    init { System.loadLibrary("netspot_core") }

    /** Takes a JSON config, returns a JSON status. */
    external fun start(configJson: String): String
    external fun stop()
    external fun status(): String
    external fun syncLists(cacheDir: String, urlsJson: String): String
}
