package com.wansaw.netapp.desktop

import com.wansaw.netapp.Prefs
import java.io.File
import java.util.Properties

/** Settings in `~/.config/netspot/settings.properties` (Linux) or `%APPDATA%\\NetSpot\\settings.properties` (Windows). */
class FilePrefs(private val file: File) : Prefs {
    private val props = Properties().apply { if (file.exists()) file.inputStream().use { load(it) } }

    @Synchronized override fun get(key: String, default: String): String = props.getProperty(key, default)

    @Synchronized override fun put(key: String, value: String) {
        props.setProperty(key, value)
        file.parentFile?.mkdirs()
        val tmp = File(file.path + ".tmp")
        tmp.outputStream().use { props.store(it, "NetSpot settings") }
        tmp.renameTo(file)
    }
}
