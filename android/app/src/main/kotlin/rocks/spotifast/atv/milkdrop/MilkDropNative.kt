package rocks.spotifast.atv.milkdrop

object MilkDropNative {
    init {
        System.loadLibrary("spotifast_milkdrop")
    }

    const val FLAG_PRESET_FAILED = 1
    const val FLAG_PRESET_SLOW = 2

    external fun nativeCreate(width: Int, height: Int, fps: Int): Long
    external fun nativeResize(handle: Long, width: Int, height: Int)
    external fun nativeRenderFrame(handle: Long): Int
    external fun nativeGetFps(handle: Long): Float
    external fun nativeLoadPreset(handle: Long, path: String, smooth: Boolean)
    external fun nativeSetLocked(handle: Long, locked: Boolean)
    external fun nativeSetPresetDuration(handle: Long, seconds: Double)
    external fun nativeResetCursor(handle: Long)
    external fun nativeSetLagFrames(handle: Long, lagFrames: Int)
    external fun nativeDestroy(handle: Long)
}
