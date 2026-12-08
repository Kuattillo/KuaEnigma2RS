package com.kuattillo.kuaenigma2rs

import android.util.Xml
import okhttp3.OkHttpClient
import okhttp3.Request
import org.xmlpull.v1.XmlPullParser
import java.io.ByteArrayInputStream
import java.io.IOException
import java.io.InputStream
import java.time.LocalDateTime
import java.time.ZoneOffset
import java.util.concurrent.TimeUnit
import java.util.zip.GZIPInputStream
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** Guía Koala de 7 días descargada directamente por la app. */
data class EpgData(
    val byRef: Map<String, List<Programme>>,
    val byName: Map<String, List<Programme>>,
    val updated: Long
)

object KoalaEpg {
    private const val GUIDE_URL = "http://tropical.jungle-team.online/epg/koala7.xml.gz"
    private const val MAP_URL = "http://tropical.jungle-team.online/epg/koala7.channels.xml.gz"
    private const val CACHE_SECONDS = 6 * 3600L
    private const val DESC_LIMIT = 350

    private val client = OkHttpClient.Builder()
        .connectTimeout(8, TimeUnit.SECONDS)
        .readTimeout(90, TimeUnit.SECONDS)
        .build()

    @Volatile private var cache: EpgData? = null
    @Volatile private var cachedAt = 0L

    suspend fun load(force: Boolean = false): EpgData = withContext(Dispatchers.IO) {
        val now = System.currentTimeMillis() / 1000
        val hit = cache
        if (!force && hit != null && now - cachedAt < CACHE_SECONDS) return@withContext hit

        val mapping = parseMap(open(MAP_URL))
        val (nameToId, programmes) = parseGuide(open(GUIDE_URL), now)
        val byRef = mapping.mapValues { (_, id) -> programmes[id].orEmpty() }
        // Canales sin referencia en el mapa: se intenta por nombre de la guía.
        val byName = nameToId.mapValues { (_, id) -> programmes[id].orEmpty() }
        val data = EpgData(byRef, byName, now)
        cache = data
        cachedAt = now
        return@withContext data
    }

    private fun open(url: String): InputStream {
        val response = client.newCall(Request.Builder().url(url).build()).execute()
        if (!response.isSuccessful) throw IOException("La guía respondió HTTP ${response.code}")
        val body = response.body ?: throw IOException("La guía vino vacía")
        val bytes = body.bytes()
        return if (bytes.size > 2 && bytes[0] == 0x1f.toByte() && bytes[1] == 0x8b.toByte()) {
            GZIPInputStream(ByteArrayInputStream(bytes))
        } else {
            ByteArrayInputStream(bytes)
        }
    }

    private fun parser(input: InputStream): XmlPullParser {
        val p = Xml.newPullParser()
        p.setFeature(XmlPullParser.FEATURE_PROCESS_NAMESPACES, false)
        p.setInput(input, null)
        return p
    }

    private fun attr(p: XmlPullParser, name: String): String {
        for (i in 0 until p.attributeCount) {
            if (p.getAttributeName(i) == name) return p.getAttributeValue(i) ?: ""
        }
        return ""
    }

    /** `<channel id="LA 1 HD">1:0:1:…</channel>` → referencia -> id de guía. */
    private fun parseMap(input: InputStream): Map<String, String> {
        val p = parser(input)
        val out = HashMap<String, String>()
        var currentId = ""
        var event = p.eventType
        while (event != XmlPullParser.END_DOCUMENT) {
            when (event) {
                XmlPullParser.START_TAG -> if (p.name == "channel") currentId = attr(p, "id")
                XmlPullParser.TEXT, XmlPullParser.CDSECT -> {
                    val ref = p.text?.trim().orEmpty()
                    if (currentId.isNotBlank() && ref.contains(':')) out[ref] = currentId
                }
                XmlPullParser.END_TAG -> if (p.name == "channel") currentId = ""
            }
            event = p.next()
        }
        return out
    }

    private data class ParsedGuide(val ids: Map<String, String>, val programmes: Map<String, List<Programme>>)

    private fun parseGuide(input: InputStream, now: Long): ParsedGuide {
        val p = parser(input)
        val names = HashMap<String, String>() // id de guía -> display-name
        val list = HashMap<String, MutableList<Programme>>()
        var channel = ""
        var start = 0L
        var stop = 0L
        var title = StringBuilder()
        var desc = StringBuilder()
        var field = ""
        var inProgramme = false
        var event = p.eventType
        while (event != XmlPullParser.END_DOCUMENT) {
            when (event) {
                XmlPullParser.START_TAG -> when (p.name) {
                    "channel" -> channel = attr(p, "id")
                    "display-name" -> if (channel.isNotBlank()) field = "name"
                    "programme" -> {
                        channel = attr(p, "channel")
                        start = parseXmltv(attr(p, "start")) ?: 0
                        stop = parseXmltv(attr(p, "stop")) ?: 0
                        title = StringBuilder()
                        desc = StringBuilder()
                        inProgramme = true
                    }
                    "title" -> if (inProgramme) field = "title"
                    "desc" -> if (inProgramme) field = "desc"
                }
                XmlPullParser.TEXT, XmlPullParser.CDSECT -> {
                    val text = p.text ?: ""
                    if (field == "name" && channel.isNotBlank()) names.putIfAbsent(channel, text.trim())
                    else if (inProgramme && field == "title") title.append(text)
                    else if (inProgramme && field == "desc" && desc.length < DESC_LIMIT) desc.append(text)
                }
                XmlPullParser.END_TAG -> when (p.name) {
                    "display-name", "title", "desc" -> field = ""
                    "programme" -> {
                        if (inProgramme && channel.isNotBlank() && start > 0 && stop > start && stop > now - 86_400 && title.isNotBlank()) {
                            list.getOrPut(channel) { mutableListOf() }
                                .add(Programme(start, stop, title.toString().trim(), desc.toString().trim().take(DESC_LIMIT)))
                        }
                        inProgramme = false
                    }
                }
            }
            event = p.next()
        }
        for (items in list.values) items.sortBy { it.start }
        val ids = names.entries.associate { (id, name) -> normalize(name) to id }
        return ParsedGuide(ids, list)
    }

    private fun parseXmltv(value: String): Long? {
        val text = value.trim()
        if (text.length < 14) return null
        return runCatching {
            val year = text.substring(0, 4).toInt()
            val month = text.substring(4, 6).toInt()
            val day = text.substring(6, 8).toInt()
            val hour = text.substring(8, 10).toInt()
            val minute = text.substring(10, 12).toInt()
            val second = text.substring(12, 14).toInt()
            val base = LocalDateTime.of(year, month, day, hour, minute, second).toEpochSecond(ZoneOffset.UTC)
            val rest = text.substring(14).trim()
            var offset = 0L
            if (rest.length >= 5 && (rest[0] == '+' || rest[0] == '-')) {
                val hh = rest.substring(1, 3).toLongOrNull() ?: 0
                val mm = rest.substring(3, 5).toLongOrNull() ?: 0
                offset = (if (rest[0] == '-') -1 else 1) * (hh * 3600 + mm * 60)
            }
            base - offset
        }.getOrNull()
    }

    fun normalize(name: String): String {
        val out = StringBuilder()
        for (c in name.lowercase()) {
            when (c) {
                'á', 'à', 'ä', 'â' -> out.append('a')
                'é', 'è', 'ë', 'ê' -> out.append('e')
                'í', 'ì', 'ï', 'î' -> out.append('i')
                'ó', 'ò', 'ö', 'ô' -> out.append('o')
                'ú', 'ù', 'ü', 'û' -> out.append('u')
                'ñ' -> out.append('n')
                'ç' -> out.append('c')
                else -> if (c.isLetterOrDigit()) out.append(c)
            }
        }
        return out.toString()
    }
}
