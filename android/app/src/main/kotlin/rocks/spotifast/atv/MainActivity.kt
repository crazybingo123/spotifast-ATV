package rocks.spotifast.atv

import android.app.Activity
import android.graphics.Color
import android.graphics.drawable.GradientDrawable
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.util.TypedValue
import android.view.Gravity
import android.view.KeyEvent
import android.view.View
import android.view.WindowManager
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.TextView
import org.json.JSONArray
import org.json.JSONObject
import rocks.spotifast.atv.milkdrop.MilkDropNative
import rocks.spotifast.atv.milkdrop.MilkDropSurfaceView
import java.io.File
import kotlin.concurrent.thread

/**
 * Milestone 1a full-screen MilkDrop + offline Demo Mode activity.
 *
 * Remote controls (Nvidia Shield TV Pro):
 * - DPAD_LEFT / DPAD_RIGHT (HUD hidden): Previous / Next preset (2.7s crossfade)
 * - DPAD_CENTER / ENTER: Toggle auto-hiding HUD (auto-fades after 5s)
 * - DPAD_UP: Download/refresh built-in MilkDrop preset pack ("MilkDrop's own")
 * - DPAD_DOWN: Toggle preset lock (fading confirmation pill)
 * - MEDIA_PLAY_PAUSE / NEXT / PREVIOUS: Always control Demo playback
 * - BACK: Dismiss HUD if shown; otherwise exit
 */
class MainActivity : Activity() {

    private val ui = Handler(Looper.getMainLooper())
    private lateinit var milkDropView: MilkDropSurfaceView
    private lateinit var hudContainer: LinearLayout
    private lateinit var trackTitleView: TextView
    private lateinit var trackArtistView: TextView
    private lateinit var metaView: TextView
    private lateinit var pillView: TextView

    private val presets = mutableListOf<String>()
    private var presetIndex = 0
    private var presetLocked = false
    private var demoPlaying = true
    private var demoMuted = true
    private var downloadingPack = false

    private val presetsDir: File
        get() = File(filesDir, "milkdrop").apply { mkdirs() }

    private val hideHud = Runnable {
        hudContainer.animate().alpha(0f).setDuration(300).withEndAction {
            hudContainer.visibility = View.GONE
        }.start()
    }

    private val hidePill = Runnable {
        pillView.animate().alpha(0f).setDuration(350).withEndAction {
            pillView.visibility = View.GONE
        }.start()
    }

    private val fpsRefresh = object : Runnable {
        override fun run() {
            if (hudContainer.visibility == View.VISIBLE) {
                updateMetaLine()
            }
            ui.postDelayed(this, 500)
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        val root = FrameLayout(this).apply {
            setBackgroundColor(Color.BLACK)
        }

        milkDropView = MilkDropSurfaceView(
            context = this,
            renderWidth = 1920,
            renderHeight = 1080,
            targetFps = 60,
            onWatchdog = { flags, fps ->
                ui.post { handleWatchdog(flags, fps) }
            },
        )
        root.addView(
            milkDropView,
            FrameLayout.LayoutParams(
                FrameLayout.LayoutParams.MATCH_PARENT,
                FrameLayout.LayoutParams.MATCH_PARENT,
            ),
        )

        // Auto-hiding HUD inside 5% TV overscan-safe margins (48dp H / 27dp V approximated as px via dp()).
        hudContainer = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            background = GradientDrawable().apply {
                setColor(Color.argb(185, 16, 16, 20))
                cornerRadius = dp(14).toFloat()
            }
            setPadding(dp(24), dp(18), dp(24), dp(18))
            visibility = View.VISIBLE
            alpha = 1f
        }

        trackTitleView = TextView(this).apply {
            text = "Spotifast TV — Demo Mode"
            setTextColor(Color.WHITE)
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 24f)
        }
        trackArtistView = TextView(this).apply {
            text = "Spotifast Demo Synth"
            setTextColor(Color.parseColor("#B8B8C2"))
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 16f)
        }
        metaView = TextView(this).apply {
            text = "Loading presets..."
            setTextColor(Color.parseColor("#7FE3A2"))
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 13f)
            setPadding(0, dp(8), 0, 0)
        }
        val hintsView = TextView(this).apply {
            text = "◀/▶ Preset   OK HUD   ▲ Download Pack   ▼ Lock   Play/Pause Media"
            setTextColor(Color.parseColor("#9A9AA6"))
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 12f)
            setPadding(0, dp(8), 0, 0)
        }
        hudContainer.addView(trackTitleView)
        hudContainer.addView(trackArtistView)
        hudContainer.addView(metaView)
        hudContainer.addView(hintsView)

        root.addView(
            hudContainer,
            FrameLayout.LayoutParams(
                FrameLayout.LayoutParams.WRAP_CONTENT,
                FrameLayout.LayoutParams.WRAP_CONTENT,
                Gravity.BOTTOM or Gravity.START,
            ).apply {
                leftMargin = dp(48)
                bottomMargin = dp(27)
                rightMargin = dp(48)
            },
        )

        // OLED burn-in-safe fading pill (preset name, lock badge, download status).
        pillView = TextView(this).apply {
            setTextColor(Color.WHITE)
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 15f)
            background = GradientDrawable().apply {
                setColor(Color.argb(190, 16, 16, 20))
                cornerRadius = dp(999).toFloat()
            }
            setPadding(dp(20), dp(10), dp(20), dp(10))
            visibility = View.GONE
            alpha = 0f
        }
        root.addView(
            pillView,
            FrameLayout.LayoutParams(
                FrameLayout.LayoutParams.WRAP_CONTENT,
                FrameLayout.LayoutParams.WRAP_CONTENT,
                Gravity.TOP or Gravity.CENTER_HORIZONTAL,
            ).apply {
                topMargin = dp(27)
            },
        )

        setContentView(root)

        // Start offline Demo Mode synth immediately so MilkDrop dances out of the box.
        NativeBridge.nativeStartDemo(withAudio = false)
        refreshTrackSnapshot()
        updateKeepScreenOn()
        scheduleHudHide()
        ui.postDelayed(fpsRefresh, 500)

        loadPresetListAsync()
    }

    override fun onDestroy() {
        ui.removeCallbacksAndMessages(null)
        NativeBridge.nativeStopDemo()
        super.onDestroy()
    }

    override fun dispatchKeyEvent(event: KeyEvent): Boolean {
        if (event.action != KeyEvent.ACTION_DOWN) {
            return super.dispatchKeyEvent(event)
        }
        when (event.keyCode) {
            KeyEvent.KEYCODE_MEDIA_PLAY_PAUSE -> {
                demoPlaying = NativeBridge.nativeToggleDemoPlay()
                updateKeepScreenOn()
                showPill(if (demoPlaying) "Playing" else "Paused")
                return true
            }
            KeyEvent.KEYCODE_MEDIA_NEXT -> {
                applyTrackJson(NativeBridge.nativeNextDemoTrack())
                showHudBriefly(4000)
                return true
            }
            KeyEvent.KEYCODE_MEDIA_PREVIOUS -> {
                applyTrackJson(NativeBridge.nativePrevDemoTrack())
                showHudBriefly(4000)
                return true
            }
            KeyEvent.KEYCODE_DPAD_CENTER, KeyEvent.KEYCODE_ENTER -> {
                if (hudContainer.visibility == View.VISIBLE) {
                    ui.removeCallbacks(hideHud)
                    hideHud.run()
                } else {
                    showHudBriefly(5000)
                }
                return true
            }
            KeyEvent.KEYCODE_DPAD_RIGHT -> {
                stepPreset(1)
                return true
            }
            KeyEvent.KEYCODE_DPAD_LEFT -> {
                stepPreset(-1)
                return true
            }
            KeyEvent.KEYCODE_DPAD_DOWN -> {
                presetLocked = !presetLocked
                milkDropView.setLocked(presetLocked)
                showPill(if (presetLocked) "Preset locked" else "Preset unlocked")
                return true
            }
            KeyEvent.KEYCODE_DPAD_UP -> {
                downloadBuiltInPack(0)
                return true
            }
            KeyEvent.KEYCODE_BACK -> {
                if (hudContainer.visibility == View.VISIBLE) {
                    ui.removeCallbacks(hideHud)
                    hideHud.run()
                    return true
                }
            }
        }
        return super.dispatchKeyEvent(event)
    }

    private fun handleWatchdog(flags: Int, fps: Float) {
        if ((flags and MilkDropNative.FLAG_PRESET_FAILED) != 0) {
            showPill("Preset failed to compile — skipping")
            stepPreset(1)
        } else if ((flags and MilkDropNative.FLAG_PRESET_SLOW) != 0) {
            showPill("Slow preset (${fps.toInt()} fps) — skipping")
            stepPreset(1)
        }
    }

    private fun stepPreset(delta: Int) {
        if (presets.isEmpty()) {
            showPill("No presets installed — press ▲ to download")
            return
        }
        presetIndex = (presetIndex + delta + presets.size) % presets.size
        val path = presets[presetIndex]
        milkDropView.setPreset(path, smooth = true)
        showPill(File(path).nameWithoutExtension)
        updateMetaLine()
    }

    private fun loadPresetListAsync() {
        thread(name = "load-presets") {
            val json = NativeBridge.nativeListPresets(presetsDir.absolutePath)
            val arr = try {
                JSONArray(json)
            } catch (_: Throwable) {
                JSONArray()
            }
            val found = (0 until arr.length()).mapNotNull { arr.optString(it).takeIf(String::isNotBlank) }
            ui.post {
                presets.clear()
                presets.addAll(found)
                if (presets.isNotEmpty()) {
                    presetIndex = presetIndex.coerceIn(0, presets.lastIndex)
                    milkDropView.setPreset(presets[presetIndex], smooth = false)
                    showPill(File(presets[presetIndex]).nameWithoutExtension)
                } else {
                    showPill("No .milk presets yet — press ▲ to download")
                }
                updateMetaLine()
            }
        }
    }

    private fun downloadBuiltInPack(packIndex: Int) {
        if (downloadingPack) {
            showPill("Already downloading preset pack...")
            return
        }
        downloadingPack = true
        showPill("Downloading MilkDrop's own pack...")
        thread(name = "download-pack") {
            val raw = NativeBridge.nativeDownloadPresetPack(packIndex, presetsDir.absolutePath)
            val obj = try {
                JSONObject(raw)
            } catch (_: Throwable) {
                JSONObject().put("ok", false).put("error", raw)
            }
            ui.post {
                downloadingPack = false
                if (obj.optBoolean("ok", false)) {
                    val count = obj.optInt("count", 0)
                    showPill("Installed $count presets")
                    loadPresetListAsync()
                } else {
                    showPill("Download failed: ${obj.optString("error", "unknown")}")
                }
            }
        }
    }

    private fun refreshTrackSnapshot() {
        applyTrackJson(NativeBridge.nativeGetDemoSnapshot())
    }

    private fun applyTrackJson(raw: String) {
        try {
            val obj = JSONObject(raw)
            demoPlaying = obj.optBoolean("playing", true)
            demoMuted = obj.optBoolean("muted", true)
            val track = obj.optJSONObject("track")
            if (track != null) {
                trackTitleView.text = track.optString("title", "Demo Track")
                trackArtistView.text = "${track.optString("artist", "")}  •  ${track.optString("album", "")}"
            }
            updateMetaLine()
            updateKeepScreenOn()
        } catch (_: Throwable) {
        }
    }

    private fun updateMetaLine() {
        val fps = milkDropView.getCurrentFps().toInt()
        val presetName = presets.getOrNull(presetIndex)?.let { File(it).nameWithoutExtension } ?: "Built-in idle"
        val lockStr = if (presetLocked) " [LOCKED]" else ""
        val audioStr = if (demoMuted) "visual-only" else "audio on"
        metaView.text = "$fps fps  •  1080p  •  ${presets.size} presets  •  $presetName$lockStr  •  $audioStr"
    }

    private fun updateKeepScreenOn() {
        if (demoPlaying) {
            window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        } else {
            window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        }
    }

    private fun showHudBriefly(ms: Long) {
        ui.removeCallbacks(hideHud)
        updateMetaLine()
        hudContainer.visibility = View.VISIBLE
        hudContainer.animate().alpha(1f).setDuration(200).start()
        ui.postDelayed(hideHud, ms)
    }

    private fun scheduleHudHide() {
        ui.removeCallbacks(hideHud)
        ui.postDelayed(hideHud, 5000)
    }

    private fun showPill(text: String) {
        ui.removeCallbacks(hidePill)
        pillView.text = text
        pillView.visibility = View.VISIBLE
        pillView.animate().alpha(1f).setDuration(180).start()
        ui.postDelayed(hidePill, 3500)
    }

    private fun dp(value: Int): Int =
        TypedValue.applyDimension(
            TypedValue.COMPLEX_UNIT_DIP,
            value.toFloat(),
            resources.displayMetrics,
        ).toInt()
}
