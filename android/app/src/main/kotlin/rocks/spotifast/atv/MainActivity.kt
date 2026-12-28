package rocks.spotifast.atv

import android.net.ConnectivityManager
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import rocks.spotifast.atv.ui.SpotifastTvApp
import java.net.Inet4Address

/**
 * Milestone 2 Android TV entrypoint hosting the Compose TV shell and
 * full-screen MilkDrop GLES 3.x experience.
 */
class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        NativeBridge.nativeStartActor(filesDir.absolutePath, cacheDir.absolutePath)
        NativeBridge.nativeStartDemo(withAudio = false)
        PlaybackService.start(this)

        setContent {
            SpotifastTvApp(
                filesDir = filesDir,
                onFindLanIp = { findActiveLanIpv4() },
            )
        }
    }

    override fun onDestroy() {
        NativeBridge.nativeStopCompanion()
        NativeBridge.nativeStopDemo()
        super.onDestroy()
    }

    private fun findActiveLanIpv4(): String? {
        val cm = getSystemService(ConnectivityManager::class.java) ?: return null
        val network = cm.activeNetwork ?: return null
        val props = cm.getLinkProperties(network) ?: return null
        return props.linkAddresses
            .mapNotNull { it.address as? Inet4Address }
            .firstOrNull { !it.isLoopbackAddress && it.isSiteLocalAddress }
            ?.hostAddress
    }
}
