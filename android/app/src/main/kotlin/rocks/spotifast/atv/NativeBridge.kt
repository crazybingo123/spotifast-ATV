package rocks.spotifast.atv

import android.content.Context

object NativeBridge {
    init {
        System.loadLibrary("spotifast_android")
    }

    external fun nativeInitAndroid(appContext: Context): Int
    external fun nativeCoreVersion(): String
    external fun nativeProbeHttpsTls(): String
    external fun nativeProbeLanAndMdns(): String
    external fun nativeProbeAudioOutput(): String
}
