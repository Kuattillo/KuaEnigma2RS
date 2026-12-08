package com.kuattillo.kuaenigma2rs

import android.content.Context
import android.graphics.Bitmap
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.view.View
import android.view.ViewGroup
import org.videolan.libvlc.LibVLC
import org.videolan.libvlc.Media
import org.videolan.libvlc.MediaPlayer
import org.videolan.libvlc.util.VLCVideoLayout
import java.io.File

class PlayerController(context: Context) {
    private val libVlc = LibVLC(
        context.applicationContext,
        arrayListOf("--no-drop-late-frames", "--no-skip-frames", "--audio-time-stretch")
    )
    private var player: MediaPlayer? = null
    private var layout: VLCVideoLayout? = null
    private var pending: List<String> = emptyList()
    private var index = 0
    private var generation = 0
    private var user = ""
    private var password = ""
    private var program: Int? = null
    var onError: ((String) -> Unit)? = null
    var onPlaying: (() -> Unit)? = null
    private val handler = Handler(Looper.getMainLooper())
    private var playing = false

    private fun ensurePlayer(): MediaPlayer {
        player?.let { return it }
        val p = MediaPlayer(libVlc)
        p.setEventListener { event ->
            when (event.type) {
                MediaPlayer.Event.Playing -> {
                    playing = true
                    handler.removeCallbacksAndMessages(null)
                    onPlaying?.invoke()
                }
                MediaPlayer.Event.EncounteredError -> {
                    val gen = generation
                    if (gen == generation) {
                        if (index + 1 < pending.size) {
                            index += 1
                            open(pending[index])
                        } else {
                            onError?.invoke("No se pudo abrir el canal en el deco")
                        }
                    }
                }
            }
        }
        player = p
        return p
    }

    fun attach(videoLayout: VLCVideoLayout) {
        layout = videoLayout
        ensurePlayer().attachViews(videoLayout, null, true, true)
        if (pending.isNotEmpty() && !playing) open(pending[index])
    }

    fun detach() {
        runCatching { player?.detachViews() }
    }

    fun play(urls: List<String>, user: String, password: String, program: Int? = null, startAt: Long = 0) {
        if (urls.isEmpty()) return
        this.user = user
        this.password = password
        this.program = program
        pending = urls
        index = 0
        generation += 1
        playing = false
        handler.removeCallbacksAndMessages(null)
        ensurePlayer()
        if (layout == null) return
        open(urls.first(), startAt)
        scheduleWatchdog()
    }

    private fun scheduleWatchdog() {
        val gen = generation
        handler.removeCallbacksAndMessages(null)
        handler.postDelayed({
            if (gen == generation && !playing && index + 1 < pending.size) {
                index += 1
                open(pending[index])
                scheduleWatchdog()
            }
        }, 10000)
    }

    private fun open(url: String, startAt: Long = 0) {
        val p = ensurePlayer()
        playing = false
        runCatching {
            val media = Media(libVlc, Uri.parse(url))
            media.addOption(":network-caching=1500")
            media.addOption(":live-caching=1500")
            if (user.isNotBlank()) {
                media.addOption(":http-user=$user")
                media.addOption(":http-pwd=$password")
            }
            if (startAt > 0) media.addOption(":start-time=$startAt")
            program?.let { media.addOption(":program=$it") }
            p.media = media
            media.release()
            p.play()
        }.onFailure { onError?.invoke(it.message ?: "Error de reproducción") }
    }

    fun audioTracks(): List<Pair<Int, String>> =
        runCatching { player?.audioTracks?.map { it.id to (it.name?.takeIf { n -> n.isNotBlank() } ?: "Pista ${it.id}") } ?: emptyList() }
            .getOrDefault(emptyList())

    fun setAudioTrack(id: Int) {
        runCatching { player?.setAudioTrack(id) }
    }

    fun snapshot(context: Context): File? {
        val root = layout ?: return null
        val texture = findTexture(root) ?: return null
        val bitmap: Bitmap = texture.bitmap ?: return null
        val dir = File(context.cacheDir, "capturas").apply { mkdirs() }
        val file = File(dir, "kua-${System.currentTimeMillis()}.png")
        return runCatching {
            java.io.FileOutputStream(file).use { out -> bitmap.compress(Bitmap.CompressFormat.PNG, 100, out) }
            bitmap.recycle()
            file
        }.getOrNull()
    }

    private fun findTexture(view: View): android.view.TextureView? {
        if (view is android.view.TextureView) return view
        if (view is ViewGroup) {
            for (i in 0 until view.childCount) {
                findTexture(view.getChildAt(i))?.let { return it }
            }
        }
        return null
    }

    fun aspect(ratio: String?) {
        runCatching { player?.setAspectRatio(ratio ?: "") }
    }

    fun pause() { runCatching { player?.pause() } }
    fun resume() { runCatching { player?.play() } }
    fun isPlaying(): Boolean = runCatching { player?.isPlaying == true }.getOrDefault(false)

    fun stop() {
        generation += 1
        playing = false
        pending = emptyList()
        handler.removeCallbacksAndMessages(null)
        runCatching { player?.stop() }
    }

    fun release() {
        stop()
        runCatching { player?.detachViews() }
        runCatching { player?.release() }
        player = null
        runCatching { libVlc.release() }
    }
}
