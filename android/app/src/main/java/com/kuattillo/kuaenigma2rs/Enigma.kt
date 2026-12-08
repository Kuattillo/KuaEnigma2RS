package com.kuattillo.kuaenigma2rs

import android.util.Xml
import okhttp3.Credentials
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import org.xmlpull.v1.XmlPullParser
import java.io.IOException
import java.io.InputStream
import java.util.concurrent.TimeUnit

data class Channel(
    val id: String,
    val name: String,
    val category: String,
    val bouquet: String
) {
    val piconName: String get() = id.replace(Regex("[^0-9A-Za-z]+"), "_").trim('_')
}

data class DecoInfo(
    val model: String = "",
    val image: String = "",
    val imageVersion: String = "",
    val webif: String = ""
)

data class NowNext(
    val reference: String,
    val name: String,
    val start: Long,
    val end: Long,
    val title: String,
    val desc: String
)

data class Programme(val start: Long, val end: Long, val title: String, val desc: String)

data class BouquetInfo(val name: String, val count: Int)

data class TimerInfo(
    val reference: String,
    val name: String,
    val begin: Long,
    val end: Long,
    val state: String,
    val disabled: Boolean
)

data class Movie(
    val title: String,
    val description: String,
    val service: String,
    val time: String,
    val length: String,
    val size: String,
    val file: String,
    val reference: String
)

data class MoviesPage(val dir: String, val dirs: List<String>, val movies: List<Movie>)

class EnigmaClient(val profile: Profile, val connection: Connection) {
    private val base = connection.base.trimEnd('/')
    private val client = OkHttpClient.Builder()
        .connectTimeout(5, TimeUnit.SECONDS)
        .readTimeout(20, TimeUnit.SECONDS)
        .build()

    private fun request(path: String, params: Map<String, String> = emptyMap()): XNode {
        val parsed = base.toHttpUrlOrNull() ?: throw IOException("Dirección no válida: $base")
        val builder = parsed.newBuilder().addPathSegments(path.trimStart('/'))
        params.forEach { (k, v) -> builder.addQueryParameter(k, v) }
        val req = Request.Builder().url(builder.build()).get().apply {
            if (profile.user.isNotBlank()) header("Authorization", Credentials.basic(profile.user, profile.password))
        }.build()
        client.newCall(req).execute().use { response ->
            if (!response.isSuccessful) throw IOException("El deco respondió HTTP ${response.code}")
            val body = response.body ?: throw IOException("Respuesta vacía del deco")
            return XmlTree.parse(body.byteStream())
        }
    }

    fun about(): DecoInfo {
        val root = request("/web/about")
        val node = root.child("e2about") ?: root
        return DecoInfo(
            model = node.textOf("e2model"),
            image = node.textOf("e2distroversion"),
            imageVersion = node.textOf("e2imageversion"),
            webif = node.textOf("e2webifversion")
        )
    }

    private var bouquetRef: String = ""

    fun bouquets(): List<BouquetInfo> {
        val root = request("/web/getallservices")
        val list = root.children("e2bouquet").ifEmpty { root.descendants("e2bouquet") }
        return list.mapNotNull { bouquet ->
            val name = bouquet.textOf("e2servicename")
            if (name.isBlank()) return@mapNotNull null
            val count = bouquet.descendants("e2service").count {
                val ref = it.textOf("e2servicereference")
                ref.contains(':') && !ref.startsWith("1:64:")
            }
            BouquetInfo(name, count)
        }
    }

    fun testConnection(): Pair<DecoInfo, List<BouquetInfo>> = about() to bouquets()

    fun channels(): List<Channel> {
        val root = request("/web/getallservices")
        val all = root.children("e2bouquet").ifEmpty { root.descendants("e2bouquet") }
        val wanted = profile.bouquet.trim().lowercase()
        var groups = if (wanted.isEmpty()) all else all.filter { it.textOf("e2servicename").lowercase() == wanted }
        if (groups.isEmpty() && wanted.isNotEmpty()) {
            groups = all.filter { it.textOf("e2servicename").lowercase().contains(wanted) }
        }
        if (groups.isEmpty() && wanted.isNotEmpty()) throw IOException("El deco no tiene el bouquet «${profile.bouquet}»")
        bouquetRef = groups.firstOrNull()?.textOf("e2servicereference") ?: ""

        val out = mutableListOf<Channel>()
        val seen = mutableSetOf<String>()
        for (bouquet in groups) {
            val bouquetName = bouquet.textOf("e2servicename")
            var section = ""
            val services = bouquet.descendants("e2service")
            for (service in services) {
                val ref = service.textOf("e2servicereference")
                val name = service.textOf("e2servicename")
                if (ref.startsWith("1:64:")) {
                    section = name.trim('-', ' ').trim()
                    continue
                }
                if (ref.isBlank() || !ref.contains(':') || name.isBlank() || !seen.add(ref)) continue
                out.add(Channel(ref, name, section.ifBlank { bouquetName }, bouquetName))
            }
        }
        return out
    }

    fun epg(reference: String): List<Programme> {
        val root = request("/web/epgservice", mapOf("sRef" to reference))
        val out = mutableListOf<Programme>()
        for (event in root.descendants("e2event")) {
            val start = event.textOf("e2eventstart").toLongOrNull() ?: continue
            val duration = event.textOf("e2eventduration").toLongOrNull() ?: continue
            if (duration <= 0) continue
            val title = event.textOf("e2eventtitle").ifBlank { event.textOf("e2eventname") }
            if (title.isBlank()) continue
            out.add(Programme(start, start + duration, title, event.textOf("e2eventdescription")))
        }
        return out.sortedBy { it.start }
    }

    /** Ahora y después de todos los canales del bouquet, en una sola petición al deco. */
    fun epgNowNext(): List<NowNext> {
        if (bouquetRef.isBlank()) {
            val root = request("/web/getallservices")
            bouquetRef = root.children("e2bouquet").firstOrNull()?.textOf("e2servicereference") ?: ""
        }
        if (bouquetRef.isBlank()) return emptyList()
        val root = request("/web/epgnownext", mapOf("bRef" to bouquetRef))
        return root.descendants("e2event").mapNotNull { event ->
            val ref = event.textOf("e2eventservicereference")
            val start = event.textOf("e2eventstart").toLongOrNull() ?: return@mapNotNull null
            val duration = event.textOf("e2eventduration").toLongOrNull() ?: return@mapNotNull null
            val title = event.textOf("e2eventtitle")
            if (ref.isBlank() || duration <= 0 || title.isBlank() || title == "N/A") return@mapNotNull null
            NowNext(
                reference = ref,
                name = event.textOf("e2eventservicename"),
                start = start,
                end = start + duration,
                title = title,
                desc = event.textOf("e2eventdescription")
            )
        }.sortedWith(compareBy({ it.name.lowercase() }, { it.start }))
    }

    fun timers(): List<TimerInfo> {
        val root = request("/web/timerlist")
        return root.descendants("e2timer").map {
            TimerInfo(
                reference = it.textOf("e2servicereference"),
                name = it.textOf("e2name"),
                begin = it.textOf("e2timebegin").toLongOrNull() ?: 0,
                end = it.textOf("e2timeend").toLongOrNull() ?: 0,
                state = it.textOf("e2state"),
                disabled = it.textOf("e2disabled") in setOf("1", "true", "True")
            )
        }
    }

    fun addTimer(reference: String, begin: Long, end: Long, name: String, description: String) {
        val root = request(
            "/web/timeradd",
            mapOf(
                "sRef" to reference, "begin" to begin.toString(), "end" to end.toString(),
                "name" to name.take(100), "description" to description.take(200),
                "eventId" to "0", "justplay" to "0", "disabled" to "0", "repeated" to "0"
            )
        )
        if (root.textOf("e2state").lowercase() != "true") {
            throw IOException(root.textOf("e2statetext").ifBlank { "El deco no aceptó el temporizador" })
        }
    }

    fun deleteTimer(reference: String, begin: Long, end: Long) {
        val root = request(
            "/web/timerdelete",
            mapOf("sRef" to reference, "begin" to begin.toString(), "end" to end.toString())
        )
        if (root.textOf("e2state").lowercase() != "true") {
            throw IOException(root.textOf("e2statetext").ifBlank { "El deco no borró el temporizador" })
        }
    }

    fun movies(dir: String = ""): MoviesPage {
        val root = if (dir.isBlank()) request("/web/movielist") else request("/web/movielist", mapOf("dirname" to dir))
        val dirs = root.child("e2locations")?.children("e2location")?.map { it.text.toString().trim() }
            ?.filter { it.isNotBlank() && !it.contains("trash", true) && !it.contains("lost+found", true) }
            ?: emptyList()
        val movies = root.children("e2movie").map {
            Movie(
                title = it.textOf("e2title"),
                description = it.textOf("e2descriptionextended").ifBlank { it.textOf("e2description") },
                service = it.textOf("e2servicename"),
                time = it.textOf("e2time"),
                length = it.textOf("e2length"),
                size = it.textOf("e2filesize"),
                file = it.textOf("e2filename"),
                reference = it.textOf("e2servicereference")
            )
        }
        return MoviesPage(dir, dirs, movies)
    }

    fun piconUrl(channel: Channel): String = "http://${connection.streamHost}:${profile.webifPort}/picon/${channel.piconName}.png"

    fun streamUrls(reference: String): List<String> {
        val ref = reference.replace(" ", "%20")
        val host = connection.streamHost
        return listOf(
            "http://$host:${profile.streamPort}/$ref",
            "http://$host:8001/$ref",
            "http://$host:8002/$ref"
        ).distinct()
    }

    fun recordingUrl(reference: String): String {
        val ref = reference.replace(" ", "%20")
        return "http://${connection.streamHost}:8001/$ref"
    }

    fun test(): String {
        val info = about()
        val list = channels()
        val model = info.model.ifBlank { "Deco" }
        val image = listOf(info.image, info.imageVersion).filter { it.isNotBlank() }.joinToString(" ")
        return "$model${if (image.isBlank()) "" else " · $image"} · ${list.size} canales"
    }
}

class XNode(val name: String) {
    val text = StringBuilder()
    val children = mutableListOf<XNode>()
    fun child(name: String): XNode? = children.firstOrNull { it.name == name }
    fun children(name: String): List<XNode> = children.filter { it.name == name }
    fun textOf(name: String): String = child(name)?.text?.toString()?.trim() ?: ""
    fun descendants(name: String): List<XNode> {
        val out = mutableListOf<XNode>()
        fun walk(node: XNode) {
            for (child in node.children) {
                if (child.name == name) out.add(child)
                walk(child)
            }
        }
        walk(this)
        return out
    }
}

object XmlTree {
    fun parse(input: InputStream): XNode {
        val parser = Xml.newPullParser()
        parser.setFeature(XmlPullParser.FEATURE_PROCESS_NAMESPACES, false)
        parser.setInput(input, null)
        val root = XNode("root")
        val stack = ArrayDeque<XNode>()
        stack.addLast(root)
        var event = parser.eventType
        while (event != XmlPullParser.END_DOCUMENT) {
            when (event) {
                XmlPullParser.START_TAG -> {
                    val node = XNode(parser.name)
                    stack.last().children.add(node)
                    stack.addLast(node)
                }
                XmlPullParser.TEXT, XmlPullParser.CDSECT -> stack.last().text.append(parser.text ?: "")
                XmlPullParser.END_TAG -> if (stack.size > 1) stack.removeLast()
            }
            event = parser.next()
        }
        // El documento real, no el nodo artificial: así `children("e2bouquet")` funciona.
        return root.children.firstOrNull() ?: root
    }
}
