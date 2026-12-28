package rocks.spotifast.atv.milkdrop

import android.content.Context
import android.opengl.EGL14
import android.opengl.EGLConfig
import android.opengl.EGLContext
import android.opengl.EGLDisplay
import android.opengl.EGLSurface
import android.os.Build
import android.util.Log
import android.view.Surface
import android.view.SurfaceHolder
import android.view.SurfaceView
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicReference

/**
 * Full-screen OpenGL ES 3.x SurfaceView hosting libprojectM 4.x on a single
 * dedicated render thread.
 *
 * Defaults to a 1920x1080 fixed buffer size (hardware-upscaled to 4K on
 * Nvidia Shield TV Pro) and requests 60 Hz frame pacing on API 30+.
 *
 * Preset path and lock state live outside the GL handle so `surfaceDestroyed`
 * cleanly calls `projectm_destroy` before `eglDestroyContext`, and
 * `surfaceCreated` restores the active preset with a reset audio cursor.
 */
class MilkDropSurfaceView(
    context: Context,
    private val renderWidth: Int = 1920,
    private val renderHeight: Int = 1080,
    private val targetFps: Int = 60,
    private val onWatchdog: (flags: Int, fps: Float) -> Unit = { _, _ -> },
) : SurfaceView(context), SurfaceHolder.Callback {

    private var renderThread: RenderThread? = null
    private val currentPreset = AtomicReference<String?>(null)
    private val locked = AtomicBoolean(false)
    private val lockDirty = AtomicBoolean(false)
    private val pendingPresetSmooth = AtomicBoolean(false)
    private val presetDirty = AtomicBoolean(false)
    @Volatile private var audioOffsetMs: Int = 0
    private val offsetDirty = AtomicBoolean(false)

    init {
        holder.setFixedSize(renderWidth, renderHeight)
        holder.addCallback(this)
    }

    fun setPreset(path: String?, smooth: Boolean = true) {
        currentPreset.set(path)
        pendingPresetSmooth.set(smooth)
        presetDirty.set(true)
    }

    fun setLocked(isLocked: Boolean) {
        locked.set(isLocked)
        lockDirty.set(true)
    }

    fun setAudioOffsetMs(offsetMs: Int) {
        val clamped = offsetMs.coerceIn(-300, 300)
        if (audioOffsetMs != clamped) {
            audioOffsetMs = clamped
            offsetDirty.set(true)
        }
    }

    fun getCurrentFps(): Float = renderThread?.lastFps ?: 0f

    private fun lagFramesForOffset(offsetMs: Int): Int {
        // Base 200 ms sink lag @ 44.1 kHz (8820 frames), adjusted by user offset.
        val totalMs = (200 + offsetMs).coerceIn(0, 600)
        return (totalMs * 44_100) / 1000
    }

    override fun surfaceCreated(holder: SurfaceHolder) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            try {
                holder.surface.setFrameRate(
                    targetFps.toFloat(),
                    Surface.FRAME_RATE_COMPATIBILITY_FIXED_SOURCE,
                )
            } catch (t: Throwable) {
                Log.w("MilkDropSurface", "setFrameRate unavailable: ${t.message}")
            }
        }
        val t = RenderThread(holder.surface)
        renderThread = t
        t.start()
    }

    override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
        renderThread?.postResize(width, height)
    }

    override fun surfaceDestroyed(holder: SurfaceHolder) {
        val t = renderThread
        renderThread = null
        t?.stopAndJoin()
    }

    private inner class RenderThread(
        private val surface: Surface,
    ) : Thread("spotifast-milkdrop-gl") {

        @Volatile private var running = true
        @Volatile var lastFps: Float = 0f
            private set

        @Volatile private var resizeW = renderWidth
        @Volatile private var resizeH = renderHeight
        private val resizeDirty = AtomicBoolean(false)

        fun postResize(w: Int, h: Int) {
            resizeW = w
            resizeH = h
            resizeDirty.set(true)
        }

        fun stopAndJoin() {
            running = false
            interrupt()
            try {
                join()
            } catch (_: InterruptedException) {
                currentThread().interrupt()
            }
        }

        override fun run() {
            val eglDisplay: EGLDisplay = EGL14.eglGetDisplay(EGL14.EGL_DEFAULT_DISPLAY)
            if (eglDisplay == EGL14.EGL_NO_DISPLAY) {
                Log.e("MilkDropGL", "eglGetDisplay failed")
                return
            }
            val version = IntArray(2)
            if (!EGL14.eglInitialize(eglDisplay, version, 0, version, 1)) {
                Log.e("MilkDropGL", "eglInitialize failed")
                return
            }

            val configAttribs = intArrayOf(
                EGL14.EGL_RENDERABLE_TYPE, EGL14.EGL_OPENGL_ES2_BIT or 0x0040, // EGL_OPENGL_ES3_BIT_KHR
                EGL14.EGL_RED_SIZE, 8,
                EGL14.EGL_GREEN_SIZE, 8,
                EGL14.EGL_BLUE_SIZE, 8,
                EGL14.EGL_ALPHA_SIZE, 8,
                EGL14.EGL_DEPTH_SIZE, 16,
                EGL14.EGL_NONE,
            )
            val configs = arrayOfNulls<EGLConfig>(1)
            val numConfig = IntArray(1)
            if (!EGL14.eglChooseConfig(eglDisplay, configAttribs, 0, configs, 0, 1, numConfig, 0) || numConfig[0] == 0) {
                Log.e("MilkDropGL", "eglChooseConfig failed")
                EGL14.eglTerminate(eglDisplay)
                return
            }
            val config = configs[0]!!

            val ctxAttribs = intArrayOf(
                EGL14.EGL_CONTEXT_CLIENT_VERSION, 3,
                EGL14.EGL_NONE,
            )
            val eglContext: EGLContext = EGL14.eglCreateContext(eglDisplay, config, EGL14.EGL_NO_CONTEXT, ctxAttribs, 0)
            if (eglContext == EGL14.EGL_NO_CONTEXT) {
                Log.e("MilkDropGL", "eglCreateContext(ES3) failed")
                EGL14.eglTerminate(eglDisplay)
                return
            }

            val surfAttribs = intArrayOf(EGL14.EGL_NONE)
            val eglSurface: EGLSurface = EGL14.eglCreateWindowSurface(eglDisplay, config, surface, surfAttribs, 0)
            if (eglSurface == EGL14.EGL_NO_SURFACE) {
                Log.e("MilkDropGL", "eglCreateWindowSurface failed")
                EGL14.eglDestroyContext(eglDisplay, eglContext)
                EGL14.eglTerminate(eglDisplay)
                return
            }

            if (!EGL14.eglMakeCurrent(eglDisplay, eglSurface, eglSurface, eglContext)) {
                Log.e("MilkDropGL", "eglMakeCurrent failed")
                EGL14.eglDestroySurface(eglDisplay, eglSurface)
                EGL14.eglDestroyContext(eglDisplay, eglContext)
                EGL14.eglTerminate(eglDisplay)
                return
            }

            EGL14.eglSwapInterval(eglDisplay, 1)

            val pmHandle = MilkDropNative.nativeCreate(renderWidth, renderHeight, targetFps)
            if (pmHandle != 0L) {
                MilkDropNative.nativeResetCursor(pmHandle)
                MilkDropNative.nativeSetLagFrames(pmHandle, lagFramesForOffset(audioOffsetMs))
                MilkDropNative.nativeSetLocked(pmHandle, locked.get())
                currentPreset.get()?.let { path ->
                    MilkDropNative.nativeLoadPreset(pmHandle, path, false)
                }
            }

            try {
                while (running && pmHandle != 0L) {
                    if (resizeDirty.compareAndSet(true, false)) {
                        MilkDropNative.nativeResize(pmHandle, resizeW, resizeH)
                    }
                    if (presetDirty.compareAndSet(true, false)) {
                        currentPreset.get()?.let { path ->
                            MilkDropNative.nativeLoadPreset(pmHandle, path, pendingPresetSmooth.get())
                        }
                    }
                    if (lockDirty.compareAndSet(true, false)) {
                        MilkDropNative.nativeSetLocked(pmHandle, locked.get())
                    }
                    if (offsetDirty.compareAndSet(true, false)) {
                        MilkDropNative.nativeSetLagFrames(pmHandle, lagFramesForOffset(audioOffsetMs))
                    }

                    val flags = MilkDropNative.nativeRenderFrame(pmHandle)
                    lastFps = MilkDropNative.nativeGetFps(pmHandle)
                    if (flags != 0) {
                        val fpsSnapshot = lastFps
                        this@MilkDropSurfaceView.post {
                            onWatchdog(flags, fpsSnapshot)
                        }
                    }
                    EGL14.eglSwapBuffers(eglDisplay, eglSurface)
                }
            } finally {
                // Always destroy projectM before destroying the EGL context!
                if (pmHandle != 0L) {
                    MilkDropNative.nativeDestroy(pmHandle)
                }
                EGL14.eglMakeCurrent(eglDisplay, EGL14.EGL_NO_SURFACE, EGL14.EGL_NO_SURFACE, EGL14.EGL_NO_CONTEXT)
                EGL14.eglDestroySurface(eglDisplay, eglSurface)
                EGL14.eglDestroyContext(eglDisplay, eglContext)
                EGL14.eglTerminate(eglDisplay)
            }
        }
    }
}
