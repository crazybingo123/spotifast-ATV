package rocks.spotifast.atv

import android.content.Intent
import android.net.ConnectivityManager
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import rocks.spotifast.atv.ui.SpotifastTvApp
import java.net.Inet4Address
import java.net.NetworkInterface

/**
 * Milestone 2+ Android TV entrypoint hosting the Compose TV shell and
 * full-screen MilkDrop GLES 3.x experience.
 */
class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        NativeBridge.nativeLogEvent(
            "MainActivity",
            "onCreate model=${Build.MANUFACTURER} ${Build.MODEL} sdk=${Build.VERSION.SDK_INT}",
        )
        NativeBridge.nativeStartActor(filesDir.absolutePath, cacheDir.absolutePath)
        PlaybackService.start(this)

        setContent {
            SpotifastTvApp(
                filesDir = filesDir,
                onFindLanIp = { findActiveLanIpv4() },
            )
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        val uri = intent.data
        NativeBridge.nativeLogEvent(
            "MainActivity",
            "onNewIntent action=${intent.action} scheme=${uri?.scheme} host=${uri?.host}",
        )
    }

    override fun onDestroy() {
        if (!isChangingConfigurations) {
            NativeBridge.nativeStopCompanion()
            NativeBridge.nativeStopDemo()
        }
        super.onDestroy()
    }

    private fun findActiveLanIpv4(): String? {
        val cm = getSystemService(ConnectivityManager::class.java)
        val network = cm?.activeNetwork
        val fromLink = network?.let { cm.getLinkProperties(it) }
            ?.linkAddresses
            ?.mapNotNull { it.address as? Inet4Address }
            ?.firstOrNull { !it.isLoopbackAddress && it.isSiteLocalAddress }
            ?.hostAddress
        if (fromLink != null) return fromLink

        return try {
            NetworkInterface.getNetworkInterfaces().toList()
                .filter { it.isUp && !it.isLoopback }
                .flatMap { it.inetAddresses.toList() }
                .filterIsInstance<Inet4Address>()
                .firstOrNull { !it.isLoopbackAddress && it.isSiteLocalAddress }
                ?.hostAddress
        } catch (_: Throwable) {
            null
        }
    }
}
