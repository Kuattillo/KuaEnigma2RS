package com.kuattillo.kuaenigma2rs

import android.annotation.SuppressLint
import android.content.Context
import android.content.SharedPreferences
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.net.wifi.WifiManager
import okhttp3.OkHttpClient
import okhttp3.Request
import java.util.concurrent.TimeUnit

enum class ConnMode { AUTO, LOCAL, WAN }

data class Profile(
    val mode: ConnMode = ConnMode.AUTO,
    val localHost: String = "",
    val wanHost: String = "",
    // sin valores por defecto: el propietario del deco decide sus puertos
    val webifPort: Int = 0,
    val streamPort: Int = 0,
    val user: String = "",
    val password: String = "",
    val bouquet: String = "Movistar+ IPLUSHD",
    val homeSsid: String = ""
) {
    val configured: Boolean get() = localHost.isNotBlank() || wanHost.isNotBlank()
}

class Prefs(context: Context) {
    private val sp: SharedPreferences = context.getSharedPreferences("kua_rs", Context.MODE_PRIVATE)

    fun profile() = Profile(
        mode = runCatching { ConnMode.valueOf(sp.getString("mode", "AUTO")!!) }.getOrDefault(ConnMode.AUTO),
        localHost = sp.getString("localHost", "")!!,
        wanHost = sp.getString("wanHost", "")!!,
        webifPort = sp.getInt("webifPort", 0),
        streamPort = sp.getInt("streamPort", 0),
        user = sp.getString("user", "")!!,
        password = sp.getString("password", "")!!,
        bouquet = sp.getString("bouquet", "Movistar+ IPLUSHD")!!,
        homeSsid = sp.getString("homeSsid", "")!!
    )

    fun save(p: Profile) {
        sp.edit()
            .putString("mode", p.mode.name)
            .putString("localHost", p.localHost.trim())
            .putString("wanHost", p.wanHost.trim())
            .putInt("webifPort", p.webifPort)
            .putInt("streamPort", p.streamPort)
            .putString("user", p.user)
            .putString("password", p.password)
            .putString("bouquet", p.bouquet)
            .putString("homeSsid", p.homeSsid)
            .apply()
    }

    fun favorites(): Set<String> = sp.getStringSet("favorites", emptySet())?.toSet() ?: emptySet()

    fun saveFavorites(ids: Set<String>) { sp.edit().putStringSet("favorites", ids).apply() }

    fun clear() = sp.edit().clear().apply()
}

data class Connection(val base: String, val streamHost: String, val local: Boolean)

class NetworkInfo(private val context: Context) {
    private val cm = context.getSystemService(Context.CONNECTIVITY_SERVICE) as ConnectivityManager

    fun isVpn(): Boolean = cm.getNetworkCapabilities(cm.activeNetwork)?.hasTransport(NetworkCapabilities.TRANSPORT_VPN) == true
    fun isWifi(): Boolean = cm.getNetworkCapabilities(cm.activeNetwork)?.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) == true

    @SuppressLint("MissingPermission")
    fun ssid(): String? = runCatching {
        val wm = context.applicationContext.getSystemService(Context.WIFI_SERVICE) as WifiManager
        wm.connectionInfo.ssid?.trim('"')?.takeIf { it.isNotEmpty() && it != "<unknown ssid>" }
    }.getOrNull()
}

object Resolver {
    private val client = OkHttpClient.Builder()
        .connectTimeout(2, TimeUnit.SECONDS)
        .readTimeout(2, TimeUnit.SECONDS)
        .build()

    private fun clean(host: String): String {
        val h = host.trim().trimEnd('/')
        if (h.isBlank()) return ""
        return if (h.startsWith("http://") || h.startsWith("https://")) h else "http://$h"
    }

    private fun base(host: String, port: Int): String {
        val cleanHost = clean(host)
        if (cleanHost.isBlank()) return ""
        return if (port > 0) "$cleanHost:$port" else cleanHost
    }

    fun localBase(p: Profile) = base(p.localHost, p.webifPort)
    fun wanBase(p: Profile) = base(p.wanHost, p.webifPort)

    fun probe(base: String, user: String, password: String): Boolean {
        if (base.isBlank()) return false
        return runCatching {
            val builder = Request.Builder().url("$base/web/about").get()
            if (user.isNotBlank()) builder.header("Authorization", okhttp3.Credentials.basic(user, password))
            client.newCall(builder.build()).execute().use { it.isSuccessful }
        }.getOrDefault(false)
    }

    fun resolve(p: Profile, vpn: Boolean, wifi: Boolean, ssid: String?, probeLocal: Boolean = true): Connection {
        val local = localBase(p)
        val wan = wanBase(p)
        val homeWifi = p.homeSsid.isNotBlank() && ssid != null && ssid.equals(p.homeSsid, ignoreCase = true)
        val preferLocal = p.mode == ConnMode.LOCAL || (p.mode == ConnMode.AUTO && (vpn || wifi || homeWifi) && local.isNotBlank())
        if (preferLocal && (!probeLocal || probe(local, p.user, p.password))) {
            return Connection(local, hostOf(local), true)
        }
        if (p.mode == ConnMode.LOCAL && local.isNotBlank() && !probeLocal) return Connection(local, hostOf(local), true)
        if (wan.isNotBlank()) return Connection(wan, hostOf(wan), false)
        return Connection(local, hostOf(local), true)
    }

    private fun hostOf(base: String): String = runCatching { java.net.URI(base).host ?: "" }.getOrDefault("")
}
