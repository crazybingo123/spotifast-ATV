package rocks.spotifast.atv

import android.content.Context

object NativeBridge {
    init {
        System.loadLibrary("spotifast_android")
    }

    external fun nativeInitAndroid(appContext: Context, sealer: AndroidKeystoreSealer): Int
    external fun nativeCoreVersion(): String
    external fun nativeProbeHttpsTls(): String
    external fun nativeProbeLanAndMdns(): String
    external fun nativeProbeAudioOutput(): String

    // Offline Demo Mode
    external fun nativeStartDemo(withAudio: Boolean)
    external fun nativeStopDemo()
    external fun nativeToggleDemoPlay(): Boolean
    external fun nativeSetDemoMuted(muted: Boolean)
    external fun nativeNextDemoTrack(): String
    external fun nativePrevDemoTrack(): String
    external fun nativeGetDemoSnapshot(): String

    // MilkDrop Preset Packs
    external fun nativeListPresets(folder: String): String
    external fun nativePresetPacksJson(): String
    external fun nativeDownloadPresetPack(packIndex: Int, folder: String): String

    // Android-TV-only settings (tv_settings.json)
    external fun nativeLoadTvSettings(filesDir: String): String
    external fun nativeSaveTvSettings(filesDir: String, json: String): Boolean

    // Hardened LAN Phone Companion (port 8990)
    external fun nativeStartCompanion(lanIp: String, filesDir: String): String
    external fun nativeStopCompanion()

    // Direct Same-Device OAuth Sign-In (auto-catches 127.0.0.1:8989 & 8898)
    external fun nativeStartWebSignIn(clientId: String): String
    external fun nativeStartPlaybackSignIn(): String

    // Diagnostic Logs
    external fun nativeExportLogs(): String
    external fun nativeClearLogs()
    external fun nativeLogEvent(tag: String, message: String)

    // Headless TV App Actor
    external fun nativeStartActor(filesDir: String, cacheDir: String)
    external fun nativeGetSnapshotJson(): String
    external fun nativeDispatchCommand(command: String, arg: String): Boolean

    // 60fps Visualizer Fast-Path (post-EQ, pre-volume)
    external fun nativeSampleVisualizer(outBars: FloatArray, outScope: FloatArray): Boolean
}
