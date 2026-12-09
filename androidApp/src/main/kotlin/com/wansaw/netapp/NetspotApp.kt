package com.wansaw.netapp

import android.app.Application
import android.content.Context

class NetspotApp : Application() {
    lateinit var host: AndroidHost
        private set
    lateinit var prefs: Prefs
        private set

    override fun onCreate() {
        super.onCreate()
        val sp = getSharedPreferences("netspot", Context.MODE_PRIVATE)
        prefs = object : Prefs {
            override fun get(key: String, default: String) = sp.getString(key, default) ?: default
            override fun put(key: String, value: String) { sp.edit().putString(key, value).apply() }
        }
        host = AndroidHost(this)
    }
}
