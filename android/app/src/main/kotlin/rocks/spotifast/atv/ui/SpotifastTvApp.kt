package rocks.spotifast.atv.ui

import android.app.Activity
import android.app.UiModeManager
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.res.Configuration
import android.net.Uri
import android.os.SystemClock
import android.view.WindowManager
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.focusable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.scale
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject
import rocks.spotifast.atv.NativeBridge
import rocks.spotifast.atv.milkdrop.MilkDropNative
import rocks.spotifast.atv.milkdrop.MilkDropSurfaceView
import java.io.File

enum class TvRoute(val label: String) {
    SEARCH("Search"),
    HOME("Home"),
    LIBRARY("Library"),
    NOW_PLAYING("Now Playing"),
    LYRICS("Lyrics"),
    EQUALIZER("Equalizer"),
    DEVICES("Devices"),
    FRIENDS("Friends"),
    SETTINGS("Settings"),
    SIGN_IN("Sign in"),
    MILKDROP("MilkDrop"),
}

private data class CompanionSession(
    val url: String,
    val pairingCode: String,
    val shortUrl: String,
)

private val EQ_FREQS = listOf("31", "62", "125", "250", "500", "1k", "2k", "4k", "8k", "16k")
private const val PREFS_AUTH_HELPER = "spotifast_auth_helper"
private const val PREF_CLIENT_ID = "spotify_client_id"

private fun isTelevisionDevice(context: Context): Boolean {
    val uiModeManager = context.getSystemService(Context.UI_MODE_SERVICE) as? UiModeManager
    if (uiModeManager?.currentModeType == Configuration.UI_MODE_TYPE_TELEVISION) {
        return true
    }
    return context.packageManager.hasSystemFeature(PackageManager.FEATURE_LEANBACK)
}

@Composable
fun SpotifastTvApp(
    filesDir: File,
    onFindLanIp: () -> String?,
) {
    var snapshot by remember { mutableStateOf(TvSnapshot()) }
    var tvSettings by remember { mutableStateOf(TvSettingsState()) }
    var route by remember { mutableStateOf(TvRoute.HOME) }
    var presets by remember { mutableStateOf<List<String>>(emptyList()) }
    var presetIndex by remember { mutableStateOf(0) }
    var companionSession by remember { mutableStateOf<CompanionSession?>(null) }
    var companionError by remember { mutableStateOf<String?>(null) }
    var directAuthError by remember { mutableStateOf<String?>(null) }
    var directAuthBusy by remember { mutableStateOf(false) }
    var packStatus by remember { mutableStateOf<String?>(null) }
    var lastInteractionMs by remember { mutableLongStateOf(SystemClock.elapsedRealtime()) }

    val presetsDir = remember(filesDir) { File(filesDir, "milkdrop").apply { mkdirs() } }
    val context = LocalContext.current
    val isTv = remember(context) { isTelevisionDevice(context) }
    val authPrefs = remember(context) {
        context.getSharedPreferences(PREFS_AUTH_HELPER, Context.MODE_PRIVATE)
    }
    var savedClientId by remember {
        mutableStateOf(authPrefs.getString(PREF_CLIENT_ID, "").orEmpty())
    }
    val volumes = remember(context) { listStorageVolumes(context) }
    val scope = rememberCoroutineScope()

    suspend fun refreshSnapshotAsync() {
        val parsed = withContext(Dispatchers.IO) {
            parseTvSnapshot(NativeBridge.nativeGetSnapshotJson())
        }
        snapshot = parsed
    }

    fun send(cmd: String, arg: String = "") {
        lastInteractionMs = SystemClock.elapsedRealtime()
        scope.launch {
            withContext(Dispatchers.IO) {
                NativeBridge.nativeDispatchCommand(cmd, arg)
            }
            refreshSnapshotAsync()
        }
    }

    var logStatus by remember { mutableStateOf<String?>(null) }

    fun logUi(tag: String, msg: String) {
        NativeBridge.nativeLogEvent(tag, msg)
    }

    val saveLogsLauncher = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.CreateDocument("text/plain"),
    ) { uri ->
        if (uri == null) return@rememberLauncherForActivityResult
        scope.launch {
            val result = withContext(Dispatchers.IO) {
                try {
                    val text = NativeBridge.nativeExportLogs()
                    val os = context.contentResolver.openOutputStream(uri)
                        ?: return@withContext "Could not open output file"
                    os.use { it.write(text.toByteArray(Charsets.UTF_8)) }
                    "Saved ${text.lines().size} log lines"
                } catch (t: Throwable) {
                    "Save failed: ${t.message ?: t.javaClass.simpleName}"
                }
            }
            logStatus = result
        }
    }

    fun saveLogsToFile() {
        val stamp = System.currentTimeMillis() / 1000L
        saveLogsLauncher.launch("spotifast-atv-logs-$stamp.txt")
    }

    fun shareLogs() {
        scope.launch {
            val text = withContext(Dispatchers.IO) { NativeBridge.nativeExportLogs() }
            try {
                val share = Intent(Intent.ACTION_SEND).apply {
                    type = "text/plain"
                    putExtra(Intent.EXTRA_SUBJECT, "Spotifast ATV Diagnostic Logs")
                    putExtra(Intent.EXTRA_TEXT, text)
                }
                context.startActivity(Intent.createChooser(share, "Share Spotifast logs"))
                logStatus = "Opened share sheet (${text.lines().size} lines)"
            } catch (t: Throwable) {
                logStatus = "Share failed: ${t.message ?: t.javaClass.simpleName}"
            }
        }
    }

    fun clearLogs() {
        scope.launch(Dispatchers.IO) {
            NativeBridge.nativeClearLogs()
        }
        logStatus = "Logs cleared"
    }

    fun openUrlInBrowser(url: String): Boolean {
        return try {
            val parsed = Uri.parse(url)
            logUi("Auth", "openUrlInBrowser host=${parsed.host} path=${parsed.path}")
            val intent = Intent(Intent.ACTION_VIEW, parsed).apply {
                addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            }
            context.startActivity(intent)
            true
        } catch (t: Throwable) {
            logUi("Auth", "openUrlInBrowser failed: ${t.javaClass.simpleName}: ${t.message}")
            false
        }
    }

    fun startWebSignInOnDevice(clientId: String) {
        val trimmed = clientId.trim()
        savedClientId = trimmed
        authPrefs.edit().putString(PREF_CLIENT_ID, trimmed).apply()
        directAuthError = null
        directAuthBusy = true
        logUi("Auth", "Step 1 button tapped (clientIdLen=${trimmed.length})")
        scope.launch {
            val raw = withContext(Dispatchers.IO) {
                NativeBridge.nativeStartWebSignIn(trimmed)
            }
            directAuthBusy = false
            val obj = try { JSONObject(raw) } catch (_: Throwable) { null }
            if (obj?.optBoolean("ok") == true) {
                val url = obj.optString("url").orEmpty()
                logUi("Auth", "Step 1 got auth URL (len=${url.length})")
                if (url.isNotBlank()) {
                    if (!openUrlInBrowser(url)) {
                        directAuthError = "No web browser found on this device. Use the Phone QR Code tab instead."
                    }
                } else {
                    directAuthError = "Did not receive a Spotify authorization URL."
                }
            } else {
                val err = obj?.optString("error")?.takeIf(String::isNotBlank) ?: raw
                logUi("Auth", "Step 1 failed: $err")
                directAuthError = err
            }
            refreshSnapshotAsync()
        }
    }

    fun startPlaybackSignInOnDevice() {
        directAuthError = null
        directAuthBusy = true
        logUi("Auth", "Step 2 button tapped (signedIn=${snapshot.signedIn}, playbackReady=${snapshot.playbackReady})")
        scope.launch {
            val raw = withContext(Dispatchers.IO) {
                NativeBridge.nativeStartPlaybackSignIn()
            }
            directAuthBusy = false
            val obj = try { JSONObject(raw) } catch (_: Throwable) { null }
            if (obj?.optBoolean("ok") == true) {
                val url = obj.optString("url").orEmpty()
                logUi("Auth", "Step 2 got playback auth URL (len=${url.length})")
                if (url.isNotBlank()) {
                    if (!openUrlInBrowser(url)) {
                        directAuthError = "No web browser found on this device. Use the Phone QR Code tab instead."
                    }
                } else {
                    directAuthError = "Did not receive a Spotify playback authorization URL."
                }
            } else {
                val err = obj?.optString("error")?.takeIf(String::isNotBlank) ?: raw
                logUi("Auth", "Step 2 failed: $err")
                directAuthError = err
            }
            refreshSnapshotAsync()
        }
    }

    fun startCompanionSession() {
        companionError = null
        val ip = onFindLanIp()
        if (ip == null) {
            companionSession = null
            companionError = "No active Wi-Fi or Ethernet connection found. Connect to Wi-Fi, or use \"On this device\" sign-in instead."
            return
        }
        scope.launch {
            val raw = withContext(Dispatchers.IO) {
                NativeBridge.nativeStartCompanion(ip, filesDir.absolutePath)
            }
            val obj = try { JSONObject(raw) } catch (_: Throwable) { null }
            if (obj?.optBoolean("ok") == true) {
                val info = obj.optJSONObject("info")
                val url = info?.optString("url").orEmpty()
                val code = info?.optString("pairing_code").orEmpty()
                val hostHeader = info?.optString("host_header").orEmpty()
                val shortUrl = if (hostHeader.isNotBlank()) "http://$hostHeader" else url
                if (url.isNotBlank()) {
                    companionSession = CompanionSession(url = url, pairingCode = code, shortUrl = shortUrl)
                    companionError = null
                } else {
                    companionError = "Companion server did not return a pairing URL."
                }
            } else {
                companionSession = null
                companionError = obj?.optString("error")?.takeIf(String::isNotBlank) ?: raw
            }
        }
    }

    fun stopCompanionSession() {
        scope.launch(Dispatchers.IO) {
            NativeBridge.nativeStopCompanion()
        }
        companionSession = null
        companionError = null
    }

    fun openSignIn() {
        route = TvRoute.SIGN_IN
        directAuthError = null
        if (isTv && companionSession == null) {
            startCompanionSession()
        }
    }

    fun updateTvSettings(next: TvSettingsState) {
        val prevOffset = tvSettings.visualizerAudioOffsetMs
        tvSettings = next
        scope.launch(Dispatchers.IO) {
            NativeBridge.nativeSaveTvSettings(filesDir.absolutePath, next.toJsonString())
            if (prevOffset != next.visualizerAudioOffsetMs) {
                NativeBridge.nativeDispatchCommand(
                    "set_audio_offset_ms",
                    next.visualizerAudioOffsetMs.toString(),
                )
            }
        }
    }

    fun refreshPresets() {
        scope.launch {
            val loaded = withContext(Dispatchers.IO) {
                val raw = NativeBridge.nativeListPresets(presetsDir.absolutePath)
                val arr = try { JSONArray(raw) } catch (_: Throwable) { JSONArray() }
                (0 until arr.length()).mapNotNull { arr.optString(it).takeIf(String::isNotBlank) }
            }
            presets = loaded
        }
    }

    fun stepPreset(delta: Int) {
        if (presets.isEmpty()) return
        val slowSet = tvSettings.milkdropSlowPresets.toSet()
        var idx = presetIndex
        repeat(presets.size) {
            idx = (idx + delta + presets.size) % presets.size
            val candidate = presets[idx]
            if (!tvSettings.milkdropAutoSkipSlowPresets || File(candidate).name !in slowSet) {
                presetIndex = idx
                return
            }
        }
        presetIndex = (presetIndex + delta + presets.size) % presets.size
    }

    LaunchedEffect(Unit) {
        val initialSettings = withContext(Dispatchers.IO) {
            parseTvSettings(NativeBridge.nativeLoadTvSettings(filesDir.absolutePath))
        }
        tvSettings = initialSettings
        withContext(Dispatchers.IO) {
            NativeBridge.nativeDispatchCommand(
                "set_audio_offset_ms",
                initialSettings.visualizerAudioOffsetMs.toString(),
            )
        }
        refreshPresets()
        while (true) {
            refreshSnapshotAsync()
            delay(500)
        }
    }

    // Only auto-return to Home once both Step 1 (Web API) and Step 2 (Playback) are complete.
    LaunchedEffect(snapshot.signedIn, snapshot.playbackReady) {
        if (snapshot.signedIn && snapshot.playbackReady && route == TvRoute.SIGN_IN) {
            route = TvRoute.HOME
        }
    }

    // Refresh live Spotify devices/friends whenever those screens open while signed in.
    LaunchedEffect(route, snapshot.signedIn) {
        if (snapshot.signedIn && route in setOf(TvRoute.DEVICES, TvRoute.FRIENDS)) {
            send("refresh_data")
        }
    }

    // Optional idle auto-enter into full-screen MilkDrop (OFF by default).
    LaunchedEffect(tvSettings.milkdropIdleAutoEnter, tvSettings.milkdropIdleSeconds, route, snapshot.isPlaying) {
        if (tvSettings.milkdropIdleAutoEnter && snapshot.isPlaying && route != TvRoute.MILKDROP) {
            while (true) {
                val idleMs = SystemClock.elapsedRealtime() - lastInteractionMs
                if (idleMs >= tvSettings.milkdropIdleSeconds * 1000L) {
                    route = TvRoute.MILKDROP
                    break
                }
                delay(1000)
            }
        }
    }

    BackHandler(enabled = route != TvRoute.HOME && route != TvRoute.MILKDROP) {
        route = when (route) {
            TvRoute.LYRICS, TvRoute.EQUALIZER, TvRoute.DEVICES, TvRoute.FRIENDS -> TvRoute.NOW_PLAYING
            else -> TvRoute.HOME
        }
    }

    val activity = context as? Activity
    DisposableEffect(route, snapshot.isPlaying) {
        if (route == TvRoute.MILKDROP && snapshot.isPlaying) {
            activity?.window?.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        } else {
            activity?.window?.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        }
        onDispose {
            activity?.window?.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        }
    }

    val palette = snapshot.theme

    if (route == TvRoute.MILKDROP) {
        val displayMetrics = context.resources.displayMetrics
        val (rw, rh) = when (tvSettings.milkdropRenderScale) {
            "p720" -> 1280 to 720
            "native" -> displayMetrics.widthPixels.coerceAtLeast(1280) to displayMetrics.heightPixels.coerceAtLeast(720)
            else -> 1920 to 1080
        }
        MilkDropFullScreen(
            snapshot = snapshot,
            presets = presets,
            presetIndex = presetIndex,
            renderWidth = rw,
            renderHeight = rh,
            targetFps = tvSettings.milkdropFpsCap,
            audioOffsetMs = tvSettings.visualizerAudioOffsetMs,
            autoSkipSlowPresets = tvSettings.milkdropAutoSkipSlowPresets,
            onStepPreset = ::stepPreset,
            onMarkSlowPreset = { path ->
                val name = File(path).name
                if (name !in tvSettings.milkdropSlowPresets) {
                    updateTvSettings(
                        tvSettings.copy(milkdropSlowPresets = tvSettings.milkdropSlowPresets + name),
                    )
                }
            },
            onPlayPause = { send("play_pause") },
            onNextTrack = { send("next") },
            onPrevTrack = { send("previous") },
            onExit = {
                lastInteractionMs = SystemClock.elapsedRealtime()
                route = TvRoute.NOW_PLAYING
            },
        )
        return
    }

    val ambientBg = Brush.verticalGradient(
        colors = listOf(
            palette.accent.copy(alpha = 0.14f),
            palette.bg,
            Color(0xFF0A0A0C),
        ),
    )

    Row(
        modifier = Modifier
            .fillMaxSize()
            .background(ambientBg)
            .onPreviewKeyEvent { ev ->
                if (ev.type == KeyEventType.KeyDown) {
                    lastInteractionMs = SystemClock.elapsedRealtime()
                }
                false
            },
    ) {
        // Minimal Spotify-TV-style slim left icon rail (5 core destinations).
        MinimalNavRail(
            currentRoute = route,
            isPlaying = snapshot.isPlaying,
            palette = palette,
            onSelect = { route = it },
        )

        // Main content canvas: generous TV overscan padding on wide screens, compact on phones.
        BoxWithConstraints(
            modifier = Modifier
                .weight(1f)
                .fillMaxHeight(),
        ) {
            val compact = maxWidth < 600.dp
            Box(
                modifier = Modifier
                    .fillMaxSize()
                    .padding(
                        start = if (compact) 14.dp else 32.dp,
                        end = if (compact) 14.dp else 44.dp,
                        top = if (compact) 18.dp else 28.dp,
                        bottom = if (compact) 16.dp else 24.dp,
                    ),
            ) {
            when (route) {
                TvRoute.HOME -> HomeScreen(
                    snapshot = snapshot,
                    onPlayUri = { uri ->
                        send("play_uri", uri)
                        route = TvRoute.NOW_PLAYING
                    },
                    onOpenSignIn = ::openSignIn,
                    onOpenNowPlaying = { route = TvRoute.NOW_PLAYING },
                )
                TvRoute.SEARCH -> SearchScreen(
                    snapshot = snapshot,
                    onQueryChange = { q -> send("search", q) },
                    onPlayUri = { uri ->
                        send("play_uri", uri)
                        route = TvRoute.NOW_PLAYING
                    },
                )
                TvRoute.LIBRARY -> LibraryScreen(
                    snapshot = snapshot,
                    onPlayUri = { uri ->
                        send("play_uri", uri)
                        route = TvRoute.NOW_PLAYING
                    },
                    onOpenSignIn = ::openSignIn,
                )
                TvRoute.NOW_PLAYING -> NowPlayingScreen(
                    snapshot = snapshot,
                    onPlayPause = { send("play_pause") },
                    onNext = { send("next") },
                    onPrev = { send("previous") },
                    onShuffle = { send("toggle_shuffle") },
                    onRepeat = { send("cycle_repeat") },
                    onOpenMilkDrop = { route = TvRoute.MILKDROP },
                    onOpenLyrics = { route = TvRoute.LYRICS },
                    onOpenDevices = { route = TvRoute.DEVICES },
                    onOpenEqualizer = { route = TvRoute.EQUALIZER },
                    onOpenFriends = { route = TvRoute.FRIENDS },
                )
                TvRoute.LYRICS -> LyricsScreen(snapshot)
                TvRoute.EQUALIZER -> EqualizerScreen(
                    snapshot = snapshot,
                    onToggle = { send("eq_toggle") },
                    onPreset = { p -> send("eq_preset", p) },
                    onReset = { send("eq_reset") },
                    onStepBand = { band, delta ->
                        val cur = snapshot.eq.bandsDb.getOrElse(band) { 0f }
                        val next = (cur + delta).coerceIn(-12f, 12f)
                        send("eq_band", "$band:$next")
                    },
                )
                TvRoute.DEVICES -> DevicesScreen(
                    snapshot = snapshot,
                    onSelect = { id ->
                        if (!snapshot.signedIn && id != "local-tv") {
                            openSignIn()
                        } else {
                            send("select_device", id)
                        }
                    },
                    onRefresh = { send("refresh_data") },
                    onOpenSignIn = ::openSignIn,
                )
                TvRoute.FRIENDS -> FriendsScreen(
                    snapshot = snapshot,
                    onOpenSignIn = ::openSignIn,
                )
                TvRoute.SIGN_IN -> SignInScreen(
                    snapshot = snapshot,
                    isTv = isTv,
                    initialClientId = savedClientId,
                    directAuthBusy = directAuthBusy,
                    directAuthError = directAuthError,
                    session = companionSession,
                    errorMessage = companionError,
                    onStartWebSignIn = ::startWebSignInOnDevice,
                    onStartPlaybackSignIn = ::startPlaybackSignInOnDevice,
                    onSubmitRedirect = { url ->
                        directAuthError = null
                        send("submit_redirect", url)
                    },
                    onOpenUrl = { url -> openUrlInBrowser(url) },
                    onRestartCompanion = ::startCompanionSession,
                    onSignOut = { send("sign_out") },
                    onBack = { route = TvRoute.HOME },
                    logStatus = logStatus,
                    onSaveLogs = ::saveLogsToFile,
                    onShareLogs = ::shareLogs,
                )
                TvRoute.SETTINGS -> SettingsScreen(
                    snapshot = snapshot,
                    tvSettings = tvSettings,
                    volumes = volumes,
                    presetCount = presets.size,
                    packStatus = packStatus,
                    logStatus = logStatus,
                    demoAudioEnabled = !snapshot.demoMuted,
                    companionActive = companionSession != null,
                    onSelectPalette = { name -> send("set_palette", name) },
                    onUpdateTvSettings = ::updateTvSettings,
                    onToggleDemoAudio = {
                        val nextMuted = !snapshot.demoMuted
                        scope.launch {
                            withContext(Dispatchers.IO) {
                                NativeBridge.nativeSetDemoMuted(nextMuted)
                            }
                            refreshSnapshotAsync()
                        }
                    },
                    onDownloadPresets = {
                        packStatus = "Downloading preset pack..."
                        scope.launch {
                            val msg = withContext(Dispatchers.IO) {
                                val raw = NativeBridge.nativeDownloadPresetPack(0, presetsDir.absolutePath)
                                val obj = try { JSONObject(raw) } catch (_: Throwable) { null }
                                if (obj?.optBoolean("ok") == true) {
                                    "Installed ${obj.optInt("count")} preset(s)"
                                } else {
                                    "Download failed: ${obj?.optString("error") ?: raw}"
                                }
                            }
                            packStatus = msg
                            refreshPresets()
                        }
                    },
                    onOpenSignIn = ::openSignIn,
                    onSignOut = { send("sign_out") },
                    onStopCompanion = ::stopCompanionSession,
                    onRefreshPresets = { refreshPresets() },
                    onSaveLogs = ::saveLogsToFile,
                    onShareLogs = ::shareLogs,
                    onClearLogs = ::clearLogs,
                )
                TvRoute.MILKDROP -> Unit
            }
            }
        }
    }
}

@Composable
private fun MinimalNavRail(
    currentRoute: TvRoute,
    isPlaying: Boolean,
    palette: TvThemePalette,
    onSelect: (TvRoute) -> Unit,
) {
    val activeNowPlayingGroup = currentRoute in setOf(
        TvRoute.NOW_PLAYING,
        TvRoute.LYRICS,
        TvRoute.EQUALIZER,
        TvRoute.DEVICES,
        TvRoute.FRIENDS,
    )

    Column(
        modifier = Modifier
            .width(78.dp)
            .fillMaxHeight()
            .background(Color(0xFF070709))
            .padding(vertical = 28.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        // Subtle Spotify-green brand dot at top of rail
        Box(
            modifier = Modifier
                .size(10.dp)
                .clip(CircleShape)
                .background(palette.accent),
        )
        Spacer(modifier = Modifier.height(16.dp))

        RailIconButton(
            icon = TvIcon.SEARCH,
            selected = currentRoute == TvRoute.SEARCH,
            accent = palette.accent,
            textColor = palette.text,
            mutedColor = palette.muted,
            onClick = { onSelect(TvRoute.SEARCH) },
        )
        RailIconButton(
            icon = TvIcon.HOME,
            selected = currentRoute == TvRoute.HOME,
            accent = palette.accent,
            textColor = palette.text,
            mutedColor = palette.muted,
            onClick = { onSelect(TvRoute.HOME) },
        )
        RailIconButton(
            icon = TvIcon.LIBRARY,
            selected = currentRoute == TvRoute.LIBRARY,
            accent = palette.accent,
            textColor = palette.text,
            mutedColor = palette.muted,
            onClick = { onSelect(TvRoute.LIBRARY) },
        )
        RailIconButton(
            icon = TvIcon.NOW_PLAYING,
            selected = activeNowPlayingGroup,
            accent = palette.accent,
            textColor = if (isPlaying) palette.accent else palette.text,
            mutedColor = if (isPlaying) palette.accent.copy(alpha = 0.85f) else palette.muted,
            showDot = isPlaying,
            onClick = { onSelect(TvRoute.NOW_PLAYING) },
        )

        Spacer(modifier = Modifier.weight(1f))

        RailIconButton(
            icon = TvIcon.SETTINGS,
            selected = currentRoute == TvRoute.SETTINGS || currentRoute == TvRoute.SIGN_IN,
            accent = palette.accent,
            textColor = palette.text,
            mutedColor = palette.muted,
            onClick = { onSelect(TvRoute.SETTINGS) },
        )
    }
}

@Composable
private fun RailIconButton(
    icon: TvIcon,
    selected: Boolean,
    accent: Color,
    textColor: Color,
    mutedColor: Color,
    showDot: Boolean = false,
    onClick: () -> Unit,
) {
    var focused by remember { mutableStateOf(false) }
    val tint = when {
        focused -> Color.White
        selected -> textColor
        else -> mutedColor
    }
    Box(
        modifier = Modifier
            .size(52.dp)
            .scale(if (focused) 1.10f else 1f)
            .clip(CircleShape)
            .background(
                when {
                    focused -> Color.White.copy(alpha = 0.16f)
                    selected -> Color.White.copy(alpha = 0.08f)
                    else -> Color.Transparent
                },
            )
            .border(
                width = if (focused) 2.dp else 0.dp,
                color = if (focused) Color.White else Color.Transparent,
                shape = CircleShape,
            )
            .onFocusChanged { focused = it.isFocused }
            .focusable()
            .clickable(
                interactionSource = remember { MutableInteractionSource() },
                indication = null,
                onClick = onClick,
            ),
        contentAlignment = Alignment.Center,
    ) {
        TvGlyph(icon = icon, tint = tint, size = 24.dp)
        if (showDot) {
            Box(
                modifier = Modifier
                    .align(Alignment.BottomCenter)
                    .padding(bottom = 6.dp)
                    .size(5.dp)
                    .clip(CircleShape)
                    .background(accent),
            )
        }
    }
}

@Composable
private fun SpotifySquareCard(
    card: TvCard,
    palette: TvThemePalette,
    onClick: () -> Unit,
) {
    var focused by remember { mutableStateOf(false) }
    Column(
        modifier = Modifier
            .width(164.dp)
            .scale(if (focused) 1.05f else 1f)
            .onFocusChanged { focused = it.isFocused }
            .focusable()
            .clickable(
                interactionSource = remember { MutableInteractionSource() },
                indication = null,
                onClick = onClick,
            ),
    ) {
        Box(
            modifier = Modifier
                .size(164.dp)
                .clip(RoundedCornerShape(10.dp))
                .border(
                    width = if (focused) 3.dp else 0.dp,
                    color = if (focused) Color.White else Color.Transparent,
                    shape = RoundedCornerShape(10.dp),
                ),
        ) {
            CoverArtTile(
                color = card.artColor,
                title = card.title,
                size = 164.dp,
                artUrl = card.artUrl,
                cornerRadius = 10.dp,
            )
        }
        Spacer(modifier = Modifier.height(10.dp))
        Text(
            text = card.title,
            color = if (focused) Color.White else palette.text,
            fontSize = 15.sp,
            fontWeight = FontWeight.SemiBold,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        Text(
            text = card.subtitle,
            color = palette.muted,
            fontSize = 12.sp,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

@Composable
private fun SpotifyQuickTile(
    card: TvCard,
    palette: TvThemePalette,
    onClick: () -> Unit,
) {
    var focused by remember { mutableStateOf(false) }
    Row(
        modifier = Modifier
            .width(248.dp)
            .height(64.dp)
            .scale(if (focused) 1.04f else 1f)
            .clip(RoundedCornerShape(8.dp))
            .background(if (focused) Color.White.copy(alpha = 0.16f) else Color.White.copy(alpha = 0.07f))
            .border(
                width = if (focused) 2.dp else 0.dp,
                color = if (focused) Color.White else Color.Transparent,
                shape = RoundedCornerShape(8.dp),
            )
            .onFocusChanged { focused = it.isFocused }
            .focusable()
            .clickable(
                interactionSource = remember { MutableInteractionSource() },
                indication = null,
                onClick = onClick,
            ),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        CoverArtTile(
            color = card.artColor,
            title = card.title,
            size = 64.dp,
            artUrl = card.artUrl,
            cornerRadius = 8.dp,
        )
        Spacer(modifier = Modifier.width(12.dp))
        Text(
            text = card.title,
            color = palette.text,
            fontSize = 14.sp,
            fontWeight = FontWeight.SemiBold,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.padding(end = 12.dp),
        )
    }
}

@Composable
private fun TvButton(
    label: String,
    palette: TvThemePalette,
    primary: Boolean = false,
    onClick: () -> Unit,
) {
    var focused by remember { mutableStateOf(false) }
    Box(
        modifier = Modifier
            .scale(if (focused) 1.05f else 1f)
            .clip(RoundedCornerShape(999.dp))
            .background(
                when {
                    primary -> palette.accent
                    focused -> Color.White.copy(alpha = 0.18f)
                    else -> Color.White.copy(alpha = 0.08f)
                },
            )
            .border(
                width = if (focused) 2.dp else 0.dp,
                color = if (focused) Color.White else Color.Transparent,
                shape = RoundedCornerShape(999.dp),
            )
            .onFocusChanged { focused = it.isFocused }
            .focusable()
            .clickable(
                interactionSource = remember { MutableInteractionSource() },
                indication = null,
                onClick = onClick,
            )
            .padding(horizontal = 20.dp, vertical = 10.dp),
    ) {
        Text(
            text = label,
            color = if (primary) Color.Black else palette.text,
            fontSize = 13.sp,
            fontWeight = FontWeight.SemiBold,
        )
    }
}

@Composable
private fun TvIconButton(
    icon: TvIcon,
    label: String? = null,
    active: Boolean = false,
    primary: Boolean = false,
    palette: TvThemePalette,
    size: Dp = 46.dp,
    iconSize: Dp = 22.dp,
    onClick: () -> Unit,
) {
    var focused by remember { mutableStateOf(false) }
    val bg = when {
        primary -> Color.White
        focused -> Color.White.copy(alpha = 0.18f)
        active -> palette.accent.copy(alpha = 0.18f)
        else -> Color.Transparent
    }
    val tint = when {
        primary -> Color.Black
        active -> palette.accent
        focused -> Color.White
        else -> palette.text.copy(alpha = 0.85f)
    }

    if (label == null) {
        Box(
            modifier = Modifier
                .size(size)
                .scale(if (focused) 1.10f else 1f)
                .clip(CircleShape)
                .background(bg)
                .border(
                    width = if (focused) 2.5.dp else 0.dp,
                    color = if (focused) if (primary) palette.accent else Color.White else Color.Transparent,
                    shape = CircleShape,
                )
                .onFocusChanged { focused = it.isFocused }
                .focusable()
                .clickable(
                    interactionSource = remember { MutableInteractionSource() },
                    indication = null,
                    onClick = onClick,
                ),
            contentAlignment = Alignment.Center,
        ) {
            TvGlyph(icon = icon, tint = tint, size = iconSize)
        }
    } else {
        Row(
            modifier = Modifier
                .scale(if (focused) 1.05f else 1f)
                .clip(RoundedCornerShape(999.dp))
                .background(if (focused) Color.White.copy(alpha = 0.18f) else if (active) palette.accent.copy(alpha = 0.18f) else Color.White.copy(alpha = 0.06f))
                .border(
                    width = if (focused) 2.dp else 0.dp,
                    color = if (focused) Color.White else Color.Transparent,
                    shape = RoundedCornerShape(999.dp),
                )
                .onFocusChanged { focused = it.isFocused }
                .focusable()
                .clickable(
                    interactionSource = remember { MutableInteractionSource() },
                    indication = null,
                    onClick = onClick,
                )
                .padding(horizontal = 14.dp, vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            TvGlyph(icon = icon, tint = tint, size = 18.dp)
            Text(text = label, color = tint, fontSize = 13.sp, fontWeight = FontWeight.Medium)
        }
    }
}

@Composable
private fun HomeScreen(
    snapshot: TvSnapshot,
    onPlayUri: (String) -> Unit,
    onOpenSignIn: () -> Unit,
    onOpenNowPlaying: () -> Unit,
) {
    val palette = snapshot.theme
    val quickItems = snapshot.homeShelves.firstOrNull()?.items.orEmpty().take(4)

    LazyColumn(
        verticalArrangement = Arrangement.spacedBy(26.dp),
        contentPadding = PaddingValues(bottom = 24.dp),
    ) {
        item {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Column {
                    Text(
                        text = if (snapshot.signedIn) "Home" else "Good evening",
                        color = palette.text,
                        fontSize = 30.sp,
                        fontWeight = FontWeight.Bold,
                    )
                    if (!snapshot.signedIn) {
                        Text(
                            text = "Demo Mode • Sign in to stream your Spotify library",
                            color = palette.muted,
                            fontSize = 13.sp,
                        )
                    }
                }
                Row(
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    if (snapshot.isPlaying && snapshot.currentTrack != null) {
                        TvIconButton(
                            icon = TvIcon.NOW_PLAYING,
                            label = snapshot.currentTrack.title,
                            active = true,
                            palette = palette,
                            onClick = onOpenNowPlaying,
                        )
                    }
                    if (!snapshot.signedIn) {
                        TvButton(
                            label = "Sign in to Spotify",
                            palette = palette,
                            primary = true,
                            onClick = onOpenSignIn,
                        )
                    } else {
                        TvIconButton(
                            icon = TvIcon.USER,
                            label = "Account",
                            palette = palette,
                            onClick = onOpenSignIn,
                        )
                    }
                }
            }
        }

        if (quickItems.isNotEmpty()) {
            item {
                LazyRow(
                    horizontalArrangement = Arrangement.spacedBy(14.dp),
                    contentPadding = PaddingValues(vertical = 4.dp),
                ) {
                    items(quickItems) { card ->
                        SpotifyQuickTile(card = card, palette = palette) { onPlayUri(card.uri) }
                    }
                }
            }
        }

        items(snapshot.homeShelves) { shelf ->
            Column(verticalArrangement = Arrangement.spacedBy(14.dp)) {
                Text(
                    text = shelf.title,
                    color = palette.text,
                    fontSize = 20.sp,
                    fontWeight = FontWeight.Bold,
                )
                LazyRow(
                    horizontalArrangement = Arrangement.spacedBy(20.dp),
                    contentPadding = PaddingValues(horizontal = 4.dp, vertical = 6.dp),
                ) {
                    items(shelf.items) { card ->
                        SpotifySquareCard(card = card, palette = palette) { onPlayUri(card.uri) }
                    }
                }
            }
        }
    }
}

@Composable
private fun SearchScreen(
    snapshot: TvSnapshot,
    onQueryChange: (String) -> Unit,
    onPlayUri: (String) -> Unit,
) {
    val palette = snapshot.theme
    var query by remember { mutableStateOf(snapshot.searchQuery) }
    val results = if (query.isBlank()) snapshot.libraryItems else snapshot.searchResults

    Column(verticalArrangement = Arrangement.spacedBy(20.dp)) {
        Text("Search", color = palette.text, fontSize = 30.sp, fontWeight = FontWeight.Bold)
        OutlinedTextField(
            value = query,
            onValueChange = {
                query = it
                onQueryChange(it)
            },
            placeholder = { Text("What do you want to listen to?", color = palette.muted) },
            singleLine = true,
            colors = OutlinedTextFieldDefaults.colors(
                focusedTextColor = palette.text,
                unfocusedTextColor = palette.text,
                focusedBorderColor = Color.White,
                unfocusedBorderColor = Color.White.copy(alpha = 0.2f),
                focusedContainerColor = Color.White.copy(alpha = 0.08f),
                unfocusedContainerColor = Color.White.copy(alpha = 0.06f),
            ),
            shape = RoundedCornerShape(999.dp),
            modifier = Modifier.fillMaxWidth(0.65f),
        )
        LazyRow(
            horizontalArrangement = Arrangement.spacedBy(20.dp),
            contentPadding = PaddingValues(horizontal = 4.dp, vertical = 6.dp),
        ) {
            items(results) { card ->
                SpotifySquareCard(card = card, palette = palette) { onPlayUri(card.uri) }
            }
        }
    }
}

@Composable
private fun LibraryScreen(
    snapshot: TvSnapshot,
    onPlayUri: (String) -> Unit,
    onOpenSignIn: () -> Unit,
) {
    val palette = snapshot.theme
    Column(verticalArrangement = Arrangement.spacedBy(20.dp)) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text("Your Library", color = palette.text, fontSize = 30.sp, fontWeight = FontWeight.Bold)
            if (!snapshot.signedIn) {
                TvButton("Sign in", palette, primary = true, onClick = onOpenSignIn)
            }
        }
        LazyRow(
            horizontalArrangement = Arrangement.spacedBy(20.dp),
            contentPadding = PaddingValues(horizontal = 4.dp, vertical = 6.dp),
        ) {
            items(snapshot.libraryItems) { card ->
                SpotifySquareCard(card = card, palette = palette) { onPlayUri(card.uri) }
            }
        }
    }
}

@Composable
private fun NowPlayingScreen(
    snapshot: TvSnapshot,
    onPlayPause: () -> Unit,
    onNext: () -> Unit,
    onPrev: () -> Unit,
    onShuffle: () -> Unit,
    onRepeat: () -> Unit,
    onOpenMilkDrop: () -> Unit,
    onOpenLyrics: () -> Unit,
    onOpenDevices: () -> Unit,
    onOpenEqualizer: () -> Unit,
    onOpenFriends: () -> Unit,
) {
    val palette = snapshot.theme
    val track = snapshot.currentTrack
    var showQueue by remember { mutableStateOf(false) }

    val progress = if (track != null && track.durationMs > 0) {
        (snapshot.anchorPositionMs.toFloat() / track.durationMs.toFloat()).coerceIn(0f, 1f)
    } else 0f

    Box(modifier = Modifier.fillMaxSize()) {
        // Subtle ambient spectrum backdrop behind the minimal player
        VisualizerBackdrop(
            accent = palette.accent.copy(alpha = 0.45f),
            modifier = Modifier
                .fillMaxWidth()
                .height(140.dp)
                .align(Alignment.BottomCenter),
        )

        Column(
            modifier = Modifier.fillMaxSize(),
            verticalArrangement = Arrangement.SpaceBetween,
        ) {
            // Top subtle device indicator
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    text = if (snapshot.demoMode) "DEMO MODE" else "NOW PLAYING",
                    color = palette.muted,
                    fontSize = 12.sp,
                    fontWeight = FontWeight.SemiBold,
                    letterSpacing = 1.5.sp,
                )
                TvIconButton(
                    icon = TvIcon.DEVICES,
                    label = snapshot.activeDevice,
                    active = snapshot.signedIn,
                    palette = palette,
                    onClick = onOpenDevices,
                )
            }

            // Center hero: large square cover art + clean typography (or side-by-side Queue when toggled)
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .weight(1f)
                    .padding(vertical = 18.dp),
                horizontalArrangement = Arrangement.spacedBy(36.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                CoverArtTile(
                    color = palette.accent,
                    title = track?.title ?: "Spotifast",
                    size = if (showQueue) 210.dp else 256.dp,
                    artUrl = track?.artUrl,
                    cornerRadius = 12.dp,
                )

                Column(
                    modifier = Modifier.weight(1f),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Text(
                        text = track?.title ?: "Nothing playing",
                        color = Color.White,
                        fontSize = 34.sp,
                        fontWeight = FontWeight.Bold,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Text(
                        text = track?.artist ?: "Select a track from Home",
                        color = palette.muted,
                        fontSize = 18.sp,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    if (!track?.album.isNullOrBlank()) {
                        Text(
                            text = track?.album.orEmpty(),
                            color = palette.muted.copy(alpha = 0.7f),
                            fontSize = 14.sp,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }

                if (showQueue) {
                    Column(
                        modifier = Modifier
                            .width(300.dp)
                            .fillMaxHeight()
                            .clip(RoundedCornerShape(14.dp))
                            .background(Color(0xCC121216))
                            .padding(16.dp),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Text("Up Next", color = palette.text, fontSize = 15.sp, fontWeight = FontWeight.Bold)
                        LazyColumn(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                            items(snapshot.queue) { q ->
                                Row(
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .clip(RoundedCornerShape(8.dp))
                                        .background(Color.White.copy(alpha = 0.05f))
                                        .padding(horizontal = 12.dp, vertical = 8.dp),
                                    horizontalArrangement = Arrangement.SpaceBetween,
                                ) {
                                    Column(modifier = Modifier.weight(1f)) {
                                        Text(q.title, color = palette.text, fontSize = 13.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                        Text(q.artist, color = palette.muted, fontSize = 11.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                    }
                                    Text(formatTimeMs(q.durationMs), color = palette.muted, fontSize = 11.sp)
                                }
                            }
                        }
                    }
                }
            }

            // Bottom Spotify-style progress bar + clean icon transport controls
            Column(verticalArrangement = Arrangement.spacedBy(14.dp)) {
                Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    LinearProgressIndicator(
                        progress = { progress },
                        color = Color.White,
                        trackColor = Color.White.copy(alpha = 0.18f),
                        modifier = Modifier
                            .fillMaxWidth()
                            .height(4.dp)
                            .clip(RoundedCornerShape(2.dp)),
                    )
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                    ) {
                        Text(formatTimeMs(snapshot.anchorPositionMs), color = palette.muted, fontSize = 12.sp)
                        Text(formatTimeMs(track?.durationMs ?: 0L), color = palette.muted, fontSize = 12.sp)
                    }
                }

                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    // Left utility cluster: MilkDrop + Lyrics
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        TvIconButton(
                            icon = TvIcon.MILKDROP,
                            label = "Visuals",
                            palette = palette,
                            onClick = onOpenMilkDrop,
                        )
                        TvIconButton(
                            icon = TvIcon.LYRICS,
                            palette = palette,
                            onClick = onOpenLyrics,
                        )
                    }

                    // Center transport controls
                    Row(
                        horizontalArrangement = Arrangement.spacedBy(16.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        TvIconButton(
                            icon = TvIcon.SHUFFLE,
                            active = snapshot.shuffle,
                            palette = palette,
                            onClick = onShuffle,
                        )
                        TvIconButton(
                            icon = TvIcon.PREV,
                            palette = palette,
                            onClick = onPrev,
                        )
                        TvIconButton(
                            icon = if (snapshot.isPlaying) TvIcon.PAUSE else TvIcon.PLAY,
                            primary = true,
                            palette = palette,
                            size = 56.dp,
                            iconSize = 26.dp,
                            onClick = onPlayPause,
                        )
                        TvIconButton(
                            icon = TvIcon.NEXT,
                            palette = palette,
                            onClick = onNext,
                        )
                        TvIconButton(
                            icon = TvIcon.REPEAT,
                            active = snapshot.repeatMode != "off",
                            palette = palette,
                            onClick = onRepeat,
                        )
                    }

                    // Right utility cluster: Queue + Equalizer + Friends
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        TvIconButton(
                            icon = TvIcon.QUEUE,
                            active = showQueue,
                            palette = palette,
                            onClick = { showQueue = !showQueue },
                        )
                        TvIconButton(
                            icon = TvIcon.EQUALIZER,
                            active = snapshot.eq.enabled && snapshot.eq.preset != "Flat",
                            palette = palette,
                            onClick = onOpenEqualizer,
                        )
                        TvIconButton(
                            icon = TvIcon.FRIENDS,
                            palette = palette,
                            onClick = onOpenFriends,
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun SignInScreen(
    snapshot: TvSnapshot,
    isTv: Boolean,
    initialClientId: String,
    directAuthBusy: Boolean,
    directAuthError: String?,
    session: CompanionSession?,
    errorMessage: String?,
    onStartWebSignIn: (String) -> Unit,
    onStartPlaybackSignIn: () -> Unit,
    onSubmitRedirect: (String) -> Unit,
    onOpenUrl: (String) -> Unit,
    onRestartCompanion: () -> Unit,
    onSignOut: () -> Unit,
    onBack: () -> Unit,
    logStatus: String?,
    onSaveLogs: () -> Unit,
    onShareLogs: () -> Unit,
) {
    val palette = snapshot.theme
    val fullyConnected = snapshot.signedIn && snapshot.playbackReady
    var useQrMode by remember(isTv) { mutableStateOf(isTv) }
    var clientId by remember(initialClientId) { mutableStateOf(initialClientId) }
    var showManualPaste by remember { mutableStateOf(false) }
    var manualRedirectUrl by remember { mutableStateOf("") }

    LaunchedEffect(useQrMode) {
        if (useQrMode && session == null) {
            onRestartCompanion()
        }
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState()),
        verticalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                text = if (fullyConnected) "Spotify Account" else "Sign in to Spotify",
                color = palette.text,
                fontSize = 26.sp,
                fontWeight = FontWeight.Bold,
            )
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                if (snapshot.signedIn) {
                    TvButton("Sign out", palette, onClick = onSignOut)
                }
                TvButton(if (fullyConnected) "Done" else "Back", palette, primary = fullyConnected, onClick = onBack)
            }
        }

        if (fullyConnected) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(16.dp))
                    .background(Color.White.copy(alpha = 0.06f))
                    .padding(20.dp),
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Text(snapshot.authStatus, color = palette.accent, fontSize = 18.sp, fontWeight = FontWeight.SemiBold)
                Text(
                    "Step 1 (Spotify Web API) and Step 2 (Playback & Spotify Connect) are both connected.",
                    color = palette.text,
                    fontSize = 14.sp,
                )
                Text(
                    "You can also keep the Phone Companion open to upload custom themes or MilkDrop presets.",
                    color = palette.muted,
                    fontSize = 13.sp,
                )
            }
        } else {
            // Mode selector: direct browser sign-in on this device (default on phones) vs TV QR Code.
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                TvButton(
                    label = "On this device",
                    palette = palette,
                    primary = !useQrMode,
                    onClick = { useQrMode = false },
                )
                TvButton(
                    label = "Phone QR Code",
                    palette = palette,
                    primary = useQrMode,
                    onClick = { useQrMode = true },
                )
            }

            // Shared 2-step progress badges.
            Row(horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                Text(
                    text = if (snapshot.signedIn) "✓ Step 1: Web API" else "○ Step 1: Web API",
                    color = if (snapshot.signedIn) palette.accent else palette.text,
                    fontSize = 14.sp,
                    fontWeight = FontWeight.SemiBold,
                )
                Text(
                    text = if (snapshot.playbackReady) "✓ Step 2: Playback & Connect" else "○ Step 2: Playback & Connect",
                    color = if (snapshot.playbackReady) palette.accent else palette.muted,
                    fontSize = 14.sp,
                    fontWeight = FontWeight.SemiBold,
                )
            }

            if (!useQrMode) {
                // Direct same-device sign-in (works on phones over Wi-Fi or cellular; auto-catches 127.0.0.1 callback).
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(14.dp))
                        .background(Color.White.copy(alpha = 0.06f))
                        .padding(16.dp),
                    verticalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    Text(
                        text = if (snapshot.signedIn) "Step 1: Web API (Connected)" else "Step 1: Spotify Web API",
                        color = if (snapshot.signedIn) palette.accent else Color.White,
                        fontSize = 17.sp,
                        fontWeight = FontWeight.Bold,
                    )
                    Text(
                        text = "Use your personal Spotify Developer app with redirect URI http://127.0.0.1:8989/login, paste its 32-character Client ID below, and approve in your browser. Spotifast catches the callback automatically.",
                        color = palette.muted,
                        fontSize = 13.sp,
                    )
                    OutlinedTextField(
                        value = clientId,
                        onValueChange = { clientId = it },
                        placeholder = { Text("32-character Spotify Client ID", color = palette.muted) },
                        singleLine = true,
                        colors = OutlinedTextFieldDefaults.colors(
                            focusedTextColor = Color.White,
                            unfocusedTextColor = palette.text,
                            focusedBorderColor = palette.accent,
                            unfocusedBorderColor = Color.White.copy(alpha = 0.22f),
                        ),
                        modifier = Modifier.fillMaxWidth(),
                    )
                    Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                        TvButton(
                            label = if (directAuthBusy) "Opening Spotify..." else "Authorize Web API in Browser",
                            palette = palette,
                            primary = !snapshot.signedIn,
                            onClick = {
                                if (!directAuthBusy) onStartWebSignIn(clientId)
                            },
                        )
                    }
                }

                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(14.dp))
                        .background(Color.White.copy(alpha = 0.06f))
                        .padding(16.dp),
                    verticalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    Text(
                        text = if (snapshot.playbackReady) "Step 2: Playback & Connect (Connected)" else "Step 2: Playback & Spotify Connect",
                        color = if (snapshot.playbackReady) palette.accent else Color.White,
                        fontSize = 17.sp,
                        fontWeight = FontWeight.Bold,
                    )
                    Text(
                        text = if (snapshot.signedIn) {
                            "Approve local playback in your browser (Spotify Premium). Spotifast catches the 127.0.0.1:8898 callback automatically."
                        } else {
                            "Complete Step 1 first, then tap below to authorize local playback and Spotify Connect."
                        },
                        color = palette.muted,
                        fontSize = 13.sp,
                    )
                    Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                        TvButton(
                            label = if (directAuthBusy) "Opening Spotify..." else "Authorize Playback in Browser",
                            palette = palette,
                            primary = snapshot.signedIn && !snapshot.playbackReady,
                            onClick = {
                                if (!directAuthBusy) onStartPlaybackSignIn()
                            },
                        )
                        if (snapshot.signedIn) {
                            TvButton("Continue without local playback", palette, onClick = onBack)
                        }
                    }
                }

                directAuthError?.let { err ->
                    Text(
                        text = err,
                        color = Color(0xFFFF7A85),
                        fontSize = 13.sp,
                        fontWeight = FontWeight.Medium,
                    )
                }

                Text(
                    text = "Status: ${snapshot.authStatus}",
                    color = palette.muted,
                    fontSize = 13.sp,
                )

                Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    TvButton("Share Logs", palette, onClick = onShareLogs)
                    TvButton("Save Logs", palette, onClick = onSaveLogs)
                }
                logStatus?.let { msg ->
                    Text(msg, color = palette.accent, fontSize = 12.sp)
                }

                // Optional manual callback URL paste fallback in case a browser blocks loopback redirects.
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    TvButton(
                        label = if (showManualPaste) "Hide Manual Callback Paste" else "Having trouble? Paste callback URL manually",
                        palette = palette,
                        onClick = { showManualPaste = !showManualPaste },
                    )
                    if (showManualPaste) {
                        Column(
                            modifier = Modifier
                                .fillMaxWidth()
                                .clip(RoundedCornerShape(12.dp))
                                .background(Color.White.copy(alpha = 0.05f))
                                .padding(14.dp),
                            verticalArrangement = Arrangement.spacedBy(10.dp),
                        ) {
                            Text(
                                text = "If your browser did not complete sign-in automatically, copy the full http://127.0.0.1:... URL from the address bar and submit it here.",
                                color = palette.muted,
                                fontSize = 12.sp,
                            )
                            OutlinedTextField(
                                value = manualRedirectUrl,
                                onValueChange = { manualRedirectUrl = it },
                                placeholder = { Text("http://127.0.0.1:8989/login?code=...&state=...", color = palette.muted) },
                                singleLine = true,
                                colors = OutlinedTextFieldDefaults.colors(
                                    focusedTextColor = Color.White,
                                    unfocusedTextColor = palette.text,
                                    focusedBorderColor = palette.accent,
                                    unfocusedBorderColor = Color.White.copy(alpha = 0.22f),
                                ),
                                modifier = Modifier.fillMaxWidth(),
                            )
                            TvButton(
                                label = "Submit Callback URL",
                                palette = palette,
                                primary = manualRedirectUrl.isNotBlank(),
                                onClick = {
                                    val trimmed = manualRedirectUrl.trim()
                                    if (trimmed.isNotEmpty()) {
                                        onSubmitRedirect(trimmed)
                                        manualRedirectUrl = ""
                                    }
                                },
                            )
                        }
                    }
                }
            } else {
                // LAN Phone Companion QR Code mode (for Android TV / Nvidia Shield).
                BoxWithConstraints(modifier = Modifier.fillMaxWidth()) {
                    val stacked = maxWidth < 560.dp
                    val qrBlock: @Composable () -> Unit = {
                        Column(
                            horizontalAlignment = Alignment.CenterHorizontally,
                            verticalArrangement = Arrangement.spacedBy(12.dp),
                        ) {
                            val qrSize = if (stacked) 190.dp else 240.dp
                            if (session != null) {
                                QrCodeView(content = session.url, size = qrSize)
                                Text(
                                    text = "Code: ${session.pairingCode}",
                                    color = palette.text,
                                    fontSize = 18.sp,
                                    fontWeight = FontWeight.Bold,
                                    letterSpacing = 3.sp,
                                )
                            } else {
                                Box(
                                    modifier = Modifier
                                        .size(qrSize)
                                        .clip(RoundedCornerShape(16.dp))
                                        .background(Color.White.copy(alpha = 0.06f)),
                                    contentAlignment = Alignment.Center,
                                ) {
                                    Text(
                                        text = errorMessage ?: "Starting pairing server...",
                                        color = palette.muted,
                                        fontSize = 13.sp,
                                        modifier = Modifier.padding(16.dp),
                                    )
                                }
                            }
                        }
                    }

                    val detailsBlock: @Composable (Modifier) -> Unit = { mod ->
                        Column(
                            modifier = mod,
                            verticalArrangement = Arrangement.spacedBy(12.dp),
                        ) {
                            Text(
                                text = if (snapshot.signedIn) "Almost done — finish Step 2 on your phone" else "Scan with your phone",
                                color = Color.White,
                                fontSize = if (stacked) 20.sp else 24.sp,
                                fontWeight = FontWeight.Bold,
                            )
                            Text(
                                text = "1. Connect your phone to the same Wi-Fi network as this TV.",
                                color = palette.text,
                                fontSize = 14.sp,
                            )
                            Text(
                                text = "2. Scan the QR code, or open the short address below and enter the 6-character code.",
                                color = palette.text,
                                fontSize = 14.sp,
                            )
                            Text(
                                text = "3. Complete both Step 1 and Step 2 in the browser — this TV connects automatically.",
                                color = palette.text,
                                fontSize = 14.sp,
                            )

                            session?.let { s ->
                                Column(
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .clip(RoundedCornerShape(10.dp))
                                        .background(Color.White.copy(alpha = 0.06f))
                                        .padding(horizontal = 14.dp, vertical = 10.dp),
                                ) {
                                    Text("Manual address (enter code ${s.pairingCode}):", color = palette.muted, fontSize = 12.sp)
                                    Spacer(modifier = Modifier.height(4.dp))
                                    Text(s.shortUrl, color = palette.accent, fontSize = 16.sp, fontWeight = FontWeight.SemiBold)
                                }
                            }

                            Text(
                                text = "Status: ${snapshot.authStatus}",
                                color = palette.muted,
                                fontSize = 13.sp,
                            )

                            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                                TvButton("Refresh QR Code", palette, primary = session == null, onClick = onRestartCompanion)
                                session?.let { s ->
                                    TvButton("Open in Browser", palette, onClick = { onOpenUrl(s.url) })
                                }
                                if (snapshot.signedIn) {
                                    TvButton("Continue without local playback", palette, onClick = onBack)
                                }
                            }
                        }
                    }

                    if (stacked) {
                        Column(
                            modifier = Modifier.fillMaxWidth(),
                            verticalArrangement = Arrangement.spacedBy(20.dp),
                            horizontalAlignment = Alignment.CenterHorizontally,
                        ) {
                            qrBlock()
                            detailsBlock(Modifier.fillMaxWidth())
                        }
                    } else {
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.spacedBy(40.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            qrBlock()
                            detailsBlock(Modifier.weight(1f))
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun LyricsScreen(snapshot: TvSnapshot) {
    val palette = snapshot.theme
    val activeIdx = snapshot.lyrics.indexOfLast { it.timeMs <= snapshot.anchorPositionMs }.coerceAtLeast(0)
    LazyColumn(
        verticalArrangement = Arrangement.spacedBy(18.dp),
        contentPadding = PaddingValues(vertical = 12.dp),
    ) {
        item { Text("Lyrics", color = palette.text, fontSize = 28.sp, fontWeight = FontWeight.Bold) }
        items(snapshot.lyrics.size) { i ->
            val line = snapshot.lyrics[i]
            val active = i == activeIdx
            Text(
                text = line.text,
                color = if (active) Color.White else palette.muted.copy(alpha = 0.55f),
                fontSize = if (active) 30.sp else 22.sp,
                fontWeight = if (active) FontWeight.Bold else FontWeight.Normal,
            )
        }
    }
}

@Composable
private fun EqualizerScreen(
    snapshot: TvSnapshot,
    onToggle: () -> Unit,
    onPreset: (String) -> Unit,
    onReset: () -> Unit,
    onStepBand: (Int, Float) -> Unit,
) {
    val palette = snapshot.theme
    val eq = snapshot.eq
    Column(verticalArrangement = Arrangement.spacedBy(16.dp)) {
        Text("Equalizer", color = palette.text, fontSize = 28.sp, fontWeight = FontWeight.Bold)
        Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            TvButton(if (eq.enabled) "EQ: On" else "EQ: Off", palette, primary = eq.enabled, onClick = onToggle)
            TvButton("Reset", palette, onClick = onReset)
        }
        LazyRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            items(listOf("Flat", "Bass Boost", "Rock", "Electronic", "Vocal", "Late Night")) { name ->
                TvButton(name, palette, primary = eq.preset == name) { onPreset(name) }
            }
        }
        Row(
            modifier = Modifier.fillMaxWidth().padding(top = 8.dp),
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            EQ_FREQS.forEachIndexed { idx, hz ->
                val db = eq.bandsDb.getOrElse(idx) { 0f }
                Column(
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.spacedBy(6.dp),
                    modifier = Modifier.weight(1f),
                ) {
                    TvButton("+", palette) { onStepBand(idx, 1.5f) }
                    Text("${db.toInt()}dB", color = palette.accent, fontSize = 12.sp, fontWeight = FontWeight.Bold)
                    TvButton("-", palette) { onStepBand(idx, -1.5f) }
                    Text("${hz}Hz", color = palette.muted, fontSize = 11.sp)
                }
            }
        }
    }
}

@Composable
private fun DevicesScreen(
    snapshot: TvSnapshot,
    onSelect: (String) -> Unit,
    onRefresh: () -> Unit,
    onOpenSignIn: () -> Unit,
) {
    val palette = snapshot.theme
    Column(verticalArrangement = Arrangement.spacedBy(16.dp)) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text("Connect to a device", color = palette.text, fontSize = 28.sp, fontWeight = FontWeight.Bold)
            if (snapshot.signedIn) {
                TvButton("Refresh", palette, onClick = onRefresh)
            }
        }
        snapshot.devices.forEach { d ->
            val needsSignIn = !snapshot.signedIn && d.id != "local-tv"
            TvButton(
                label = if (needsSignIn) {
                    "Spotify Connect — Sign in now"
                } else {
                    "${d.name} (${d.kind})${if (d.active) " • Active" else ""}"
                },
                palette = palette,
                primary = d.active || needsSignIn,
                onClick = { if (needsSignIn) onOpenSignIn() else onSelect(d.id) },
            )
        }
        if (snapshot.signedIn && snapshot.devices.isEmpty()) {
            Text(
                text = "No Spotify Connect devices found yet. Start Spotify on a device or finish Step 2 playback authorization.",
                color = palette.muted,
                fontSize = 14.sp,
            )
            if (!snapshot.playbackReady) {
                TvButton("Finish Playback Authorization", palette, primary = true, onClick = onOpenSignIn)
            }
        }
        if (!snapshot.signedIn) {
            Text(
                text = "Sign in with your phone to play from Spotify Connect and control playback on this TV.",
                color = palette.muted,
                fontSize = 14.sp,
            )
        }
    }
}

@Composable
private fun FriendsScreen(
    snapshot: TvSnapshot,
    onOpenSignIn: () -> Unit,
) {
    val palette = snapshot.theme
    Column(verticalArrangement = Arrangement.spacedBy(16.dp)) {
        Text("Listening Activity", color = palette.text, fontSize = 28.sp, fontWeight = FontWeight.Bold)
        if (!snapshot.signedIn) {
            Text("Sign in to Spotify to view friend listening activity.", color = palette.muted, fontSize = 15.sp)
            TvButton("Sign in to Spotify", palette, primary = true, onClick = onOpenSignIn)
        } else if (snapshot.friends.isEmpty()) {
            Text("No recent friend activity.", color = palette.muted, fontSize = 15.sp)
        } else {
            snapshot.friends.forEach { f ->
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(12.dp))
                        .background(Color.White.copy(alpha = 0.06f))
                        .padding(16.dp),
                ) {
                    Text(f.name, color = palette.accent, fontSize = 15.sp, fontWeight = FontWeight.Bold)
                    Text("${f.track} — ${f.artist}", color = palette.text, fontSize = 16.sp)
                    Text(f.context, color = palette.muted, fontSize = 13.sp)
                }
            }
        }
    }
}

@Composable
private fun SettingsScreen(
    snapshot: TvSnapshot,
    tvSettings: TvSettingsState,
    volumes: List<LocalVolume>,
    presetCount: Int,
    packStatus: String?,
    logStatus: String?,
    demoAudioEnabled: Boolean,
    companionActive: Boolean,
    onSelectPalette: (String) -> Unit,
    onUpdateTvSettings: (TvSettingsState) -> Unit,
    onToggleDemoAudio: () -> Unit,
    onDownloadPresets: () -> Unit,
    onOpenSignIn: () -> Unit,
    onSignOut: () -> Unit,
    onStopCompanion: () -> Unit,
    onRefreshPresets: () -> Unit,
    onSaveLogs: () -> Unit,
    onShareLogs: () -> Unit,
    onClearLogs: () -> Unit,
) {
    val palette = snapshot.theme
    val idleChoices = listOf(15, 20, 30, 60, 120)
    LazyColumn(
        verticalArrangement = Arrangement.spacedBy(20.dp),
        contentPadding = PaddingValues(bottom = 24.dp),
    ) {
        item {
            Text("Settings", color = palette.text, fontSize = 30.sp, fontWeight = FontWeight.Bold)
            Spacer(modifier = Modifier.height(4.dp))
            Text(snapshot.authStatus, color = palette.muted, fontSize = 13.sp)
        }
        item {
            Text("Spotify Account", color = palette.text, fontSize = 17.sp, fontWeight = FontWeight.SemiBold)
            Spacer(modifier = Modifier.height(8.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                TvButton(
                    label = if (snapshot.signedIn) "Account & Phone Companion" else "Sign in to Spotify",
                    palette = palette,
                    primary = !snapshot.signedIn,
                    onClick = onOpenSignIn,
                )
                if (snapshot.signedIn) {
                    TvButton("Sign out", palette, onClick = onSignOut)
                }
                if (companionActive) {
                    TvButton("Stop Pairing Server", palette, onClick = onStopCompanion)
                }
            }
        }
        item {
            Text("Theme", color = palette.text, fontSize = 17.sp, fontWeight = FontWeight.SemiBold)
            Spacer(modifier = Modifier.height(8.dp))
            LazyRow(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                items(snapshot.availableThemes) { name ->
                    TvButton(name, palette, primary = palette.name == name) { onSelectPalette(name) }
                }
            }
        }
        item {
            Text("MilkDrop & Audio ($presetCount presets)", color = palette.text, fontSize = 17.sp, fontWeight = FontWeight.SemiBold)
            Spacer(modifier = Modifier.height(8.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                TvButton(
                    label = "Demo Audio: ${if (demoAudioEnabled) "On" else "Muted"}",
                    palette = palette,
                    primary = demoAudioEnabled,
                    onClick = onToggleDemoAudio,
                )
                TvButton(
                    label = "Idle Visuals: ${if (tvSettings.milkdropIdleAutoEnter) "On" else "Off"}",
                    palette = palette,
                    primary = tvSettings.milkdropIdleAutoEnter,
                ) {
                    onUpdateTvSettings(tvSettings.copy(milkdropIdleAutoEnter = !tvSettings.milkdropIdleAutoEnter))
                }
                TvButton("Delay: ${tvSettings.milkdropIdleSeconds}s", palette) {
                    val idx = idleChoices.indexOf(tvSettings.milkdropIdleSeconds).coerceAtLeast(0)
                    onUpdateTvSettings(tvSettings.copy(milkdropIdleSeconds = idleChoices[(idx + 1) % idleChoices.size]))
                }
                TvButton("Scale: ${tvSettings.milkdropRenderScale.uppercase()}", palette) {
                    val next = when (tvSettings.milkdropRenderScale) {
                        "p720" -> "p1080"
                        "p1080" -> "native"
                        else -> "p720"
                    }
                    onUpdateTvSettings(tvSettings.copy(milkdropRenderScale = next))
                }
                TvButton(
                    label = "Auto-Skip Slow: ${if (tvSettings.milkdropAutoSkipSlowPresets) "On" else "Off"}",
                    palette = palette,
                    primary = tvSettings.milkdropAutoSkipSlowPresets,
                ) {
                    onUpdateTvSettings(tvSettings.copy(milkdropAutoSkipSlowPresets = !tvSettings.milkdropAutoSkipSlowPresets))
                }
            }
            Spacer(modifier = Modifier.height(8.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                TvButton("Sync -10ms", palette) {
                    onUpdateTvSettings(tvSettings.copy(visualizerAudioOffsetMs = (tvSettings.visualizerAudioOffsetMs - 10).coerceIn(-300, 300)))
                }
                TvButton("Offset: ${tvSettings.visualizerAudioOffsetMs}ms", palette) {
                    onUpdateTvSettings(tvSettings.copy(visualizerAudioOffsetMs = 0))
                }
                TvButton("Sync +10ms", palette) {
                    onUpdateTvSettings(tvSettings.copy(visualizerAudioOffsetMs = (tvSettings.visualizerAudioOffsetMs + 10).coerceIn(-300, 300)))
                }
                TvButton("Download Presets", palette, primary = presetCount == 0, onClick = onDownloadPresets)
                TvButton("Refresh", palette, onClick = onRefreshPresets)
            }
            packStatus?.let { msg ->
                Spacer(modifier = Modifier.height(6.dp))
                Text(msg, color = palette.accent, fontSize = 12.sp)
            }
        }
        item {
            Text("Local Files Storage", color = palette.text, fontSize = 17.sp, fontWeight = FontWeight.SemiBold)
            Text(tvSettings.localFilesPath ?: "None selected", color = palette.muted, fontSize = 12.sp)
            Spacer(modifier = Modifier.height(8.dp))
            LazyRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                items(volumes) { vol ->
                    TvButton(
                        label = vol.label,
                        palette = palette,
                        primary = tvSettings.localFilesPath == vol.path,
                    ) {
                        onUpdateTvSettings(tvSettings.copy(localFilesPath = vol.path))
                    }
                }
            }
        }
        item {
            Text("Diagnostics & Logs", color = palette.text, fontSize = 17.sp, fontWeight = FontWeight.SemiBold)
            Text(
                "Export redacted sign-in and playback logs (OAuth codes and tokens are automatically stripped).",
                color = palette.muted,
                fontSize = 12.sp,
            )
            Spacer(modifier = Modifier.height(8.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                TvButton("Share Logs", palette, onClick = onShareLogs)
                TvButton("Save Logs", palette, onClick = onSaveLogs)
                TvButton("Clear Logs", palette, onClick = onClearLogs)
            }
            logStatus?.let { msg ->
                Spacer(modifier = Modifier.height(6.dp))
                Text(msg, color = palette.accent, fontSize = 12.sp)
            }
        }
    }
}

@Composable
private fun MilkDropFullScreen(
    snapshot: TvSnapshot,
    presets: List<String>,
    presetIndex: Int,
    renderWidth: Int,
    renderHeight: Int,
    targetFps: Int,
    audioOffsetMs: Int,
    autoSkipSlowPresets: Boolean,
    onStepPreset: (Int) -> Unit,
    onMarkSlowPreset: (String) -> Unit,
    onPlayPause: () -> Unit,
    onNextTrack: () -> Unit,
    onPrevTrack: () -> Unit,
    onExit: () -> Unit,
) {
    var hudVisible by remember { mutableStateOf(true) }
    var lyricsOverlay by remember { mutableStateOf(false) }
    var presetLocked by remember { mutableStateOf(false) }
    var pillText by remember { mutableStateOf<String?>(null) }
    var surfaceRef by remember { mutableStateOf<MilkDropSurfaceView?>(null) }
    val focusRequester = remember { FocusRequester() }

    LaunchedEffect(Unit) {
        focusRequester.requestFocus()
    }
    BackHandler {
        when {
            lyricsOverlay -> lyricsOverlay = false
            hudVisible -> hudVisible = false
            else -> onExit()
        }
    }
    LaunchedEffect(hudVisible) {
        if (hudVisible) {
            delay(5000)
            hudVisible = false
        }
    }
    LaunchedEffect(pillText) {
        if (pillText != null) {
            delay(3000)
            pillText = null
        }
    }
    LaunchedEffect(presetIndex, presets) {
        val path = presets.getOrNull(presetIndex)
        if (path != null) {
            surfaceRef?.setPreset(path, smooth = true)
            pillText = File(path).nameWithoutExtension
        }
    }
    LaunchedEffect(audioOffsetMs) {
        surfaceRef?.setAudioOffsetMs(audioOffsetMs)
    }

    Box(
        modifier = Modifier
            .fillMaxSize()
            .background(Color.Black)
            .focusRequester(focusRequester)
            .focusable()
            .onPreviewKeyEvent { ev ->
                if (ev.type != KeyEventType.KeyDown) return@onPreviewKeyEvent false
                when (ev.key) {
                    Key.DirectionCenter, Key.Enter -> { hudVisible = !hudVisible; true }
                    Key.DirectionRight -> { onStepPreset(1); true }
                    Key.DirectionLeft -> { onStepPreset(-1); true }
                    Key.DirectionUp -> {
                        lyricsOverlay = !lyricsOverlay
                        pillText = if (lyricsOverlay) "Lyrics overlay on" else "Lyrics overlay off"
                        true
                    }
                    Key.DirectionDown -> {
                        presetLocked = !presetLocked
                        surfaceRef?.setLocked(presetLocked)
                        pillText = if (presetLocked) "Preset locked" else "Preset unlocked"
                        true
                    }
                    Key.MediaPlayPause -> { onPlayPause(); true }
                    Key.MediaNext -> { onNextTrack(); hudVisible = true; true }
                    Key.MediaPrevious -> { onPrevTrack(); hudVisible = true; true }
                    Key.Back -> {
                        when {
                            lyricsOverlay -> lyricsOverlay = false
                            hudVisible -> hudVisible = false
                            else -> onExit()
                        }
                        true
                    }
                    else -> false
                }
            },
    ) {
        AndroidView(
            factory = { ctx ->
                MilkDropSurfaceView(
                    context = ctx,
                    renderWidth = renderWidth,
                    renderHeight = renderHeight,
                    targetFps = targetFps,
                    onWatchdog = { flags, _ ->
                        val failed = (flags and MilkDropNative.FLAG_PRESET_FAILED) != 0
                        val slow = (flags and MilkDropNative.FLAG_PRESET_SLOW) != 0
                        if (failed || (slow && autoSkipSlowPresets)) {
                            presets.getOrNull(presetIndex)?.let(onMarkSlowPreset)
                            onStepPreset(1)
                        }
                    },
                ).also { view ->
                    surfaceRef = view
                    view.setAudioOffsetMs(audioOffsetMs)
                    presets.getOrNull(presetIndex)?.let { view.setPreset(it, smooth = false) }
                }
            },
            modifier = Modifier.fillMaxSize(),
        )

        if (lyricsOverlay) {
            val activeIdx = snapshot.lyrics.indexOfLast { it.timeMs <= snapshot.anchorPositionMs }.coerceAtLeast(0)
            Box(
                modifier = Modifier
                    .fillMaxSize()
                    .background(Color.Black.copy(alpha = 0.68f))
                    .padding(horizontal = 64.dp, vertical = 48.dp),
                contentAlignment = Alignment.Center,
            ) {
                Column(
                    verticalArrangement = Arrangement.spacedBy(12.dp),
                    horizontalAlignment = Alignment.CenterHorizontally,
                ) {
                    snapshot.lyrics.forEachIndexed { i, line ->
                        val active = i == activeIdx
                        Text(
                            text = line.text,
                            color = if (active) Color.White else Color.White.copy(alpha = 0.45f),
                            fontSize = if (active) 30.sp else 22.sp,
                            fontWeight = if (active) FontWeight.Bold else FontWeight.Normal,
                        )
                    }
                }
            }
        }

        pillText?.let { msg ->
            Box(
                modifier = Modifier
                    .align(Alignment.TopCenter)
                    .padding(top = 27.dp)
                    .background(Color(0xC0101014), RoundedCornerShape(999.dp))
                    .padding(horizontal = 20.dp, vertical = 8.dp),
            ) {
                Text(msg, color = Color.White, fontSize = 14.sp)
            }
        }

        if (hudVisible) {
            Column(
                modifier = Modifier
                    .align(Alignment.BottomStart)
                    .padding(start = 48.dp, bottom = 27.dp)
                    .background(Color(0xB9101014), RoundedCornerShape(14.dp))
                    .padding(horizontal = 22.dp, vertical = 14.dp),
            ) {
                Text(snapshot.currentTrack?.title ?: "Spotifast TV", color = Color.White, fontSize = 22.sp, fontWeight = FontWeight.Bold)
                Text(snapshot.currentTrack?.artist ?: "", color = Color(0xFFB8B8C2), fontSize = 14.sp)
                Text("◀/▶ Preset   ▲ Lyrics   ▼ Lock   OK HUD   BACK Exit", color = Color(0xFF9A9AA6), fontSize = 12.sp, modifier = Modifier.padding(top = 6.dp))
            }
        }
    }
}
