package rocks.spotifast.atv

import android.app.Activity
import android.graphics.Color
import android.os.Bundle
import android.util.TypedValue
import android.widget.LinearLayout
import android.widget.TextView
import kotlin.concurrent.thread

class MainActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        val app = application as SpotifastApplication
        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(Color.parseColor("#121212"))
            setPadding(80, 64, 80, 64)
        }

        val title = TextView(this).apply {
            text = "Spotifast TV — Milestone 0 Smoke Test"
            setTextColor(Color.WHITE)
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 28f)
        }
        val statusInit = makeLine("Core version: ${NativeBridge.nativeCoreVersion()} | Init: ${if (app.nativeInitStatus == 0) "PASS" else "FAIL (${app.nativeInitStatus})"}")
        val statusTls = makeLine("HTTPS TLS: running...")
        val statusLan = makeLine("LAN / mDNS: running...")
        val statusAudio = makeLine("AAudio Output: running...")

        root.addView(title)
        root.addView(statusInit)
        root.addView(statusTls)
        root.addView(statusLan)
        root.addView(statusAudio)
        setContentView(root)

        thread(name = "m0-probes") {
            val tls = NativeBridge.nativeProbeHttpsTls()
            runOnUiThread { statusTls.text = "HTTPS TLS: $tls" }

            val lan = NativeBridge.nativeProbeLanAndMdns()
            runOnUiThread { statusLan.text = "LAN / mDNS: $lan" }

            val audio = NativeBridge.nativeProbeAudioOutput()
            runOnUiThread { statusAudio.text = "AAudio Output: $audio" }
        }
    }

    private fun makeLine(label: String): TextView = TextView(this).apply {
        text = label
        setTextColor(Color.parseColor("#D0D0D0"))
        setTextSize(TypedValue.COMPLEX_UNIT_SP, 18f)
        setPadding(0, 24, 0, 0)
    }
}
