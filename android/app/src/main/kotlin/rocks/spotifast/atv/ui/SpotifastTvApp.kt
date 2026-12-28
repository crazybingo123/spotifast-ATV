package rocks.spotifast.atv.ui

import android.app.Activity
import android.os.SystemClock
import android.view.WindowManager
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.focusable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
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
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.OutlinedTextField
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
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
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
    MILKDROP("MilkDrop"),
}

private val EQ_FREQS = listOf("31", "62", "125", "250", "500", "1k", "2k", "4k", "8k", "16k")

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
    var companionInfo by remember { mutableStateOf<String?>(null) }
    var packStatus by remember { mutableStateOf<String?>(null) }
    var demoAudioEnabled by remember { mutableStateOf(false) }
    var lastInteractionMs by remember { mutableLongStateOf(SystemClock.elapsedRealtime()) }

    val presetsDir = remember(filesDir) { File(filesDir, "milkdrop").apply { mkdirs() } }
    val context = LocalContext.current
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
        route = TvRoute.HOME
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

    Row(
        modifier = Modifier
            .fillMaxSize()
            .background(palette.bg)
            .onPreviewKeyEvent { ev ->
                if (ev.type == KeyEventType.KeyDown) {
                    lastInteractionMs = SystemClock.elapsedRealtime()
                }
                false
            }
            .padding(horizontal = 36.dp, vertical = 24.dp),
    ) {
        Column(
            modifier = Modifier
                .width(196.dp)
                .fillMaxHeight()
                .background(palette.surface, RoundedCornerShape(16.dp))
                .padding(14.dp),
            verticalArrangement = Arrangement.spacedBy(5.dp),
        ) {
            Text(
                text = "Spotifast TV",
                color = palette.accent,
                fontSize = 20.sp,
                fontWeight = FontWeight.Bold,
                modifier = Modifier.padding(bottom = 8.dp),
            )
            TvRoute.entries.forEach { dest ->
                TvNavItem(
                    label = dest.label,
                    selected = route == dest,
                    accent = palette.accent,
                    textColor = palette.text,
                    mutedColor = palette.muted,
                    onClick = { route = dest },
                )
            }
            Spacer(modifier = Modifier.weight(1f))
            snapshot.currentTrack?.let { track ->
                Text(
                    text = track.title,
                    color = palette.text,
                    fontSize = 13.sp,
                    fontWeight = FontWeight.SemiBold,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    text = if (snapshot.isPlaying) "Playing • ${snapshot.activeDevice}" else "Paused",
                    color = palette.muted,
                    fontSize = 11.sp,
                    maxLines = 1,
                )
            }
        }

        Spacer(modifier = Modifier.width(24.dp))

        Box(modifier = Modifier.weight(1f).fillMaxHeight()) {
            when (route) {
                TvRoute.HOME -> HomeScreen(snapshot) { uri ->
                    send("play_uri", uri)
                    route = TvRoute.NOW_PLAYING
                }
                TvRoute.SEARCH -> SearchScreen(
                    snapshot = snapshot,
                    onQueryChange = { q -> send("search", q) },
                    onPlayUri = { uri ->
                        send("play_uri", uri)
                        route = TvRoute.NOW_PLAYING
                    },
                )
                TvRoute.LIBRARY -> LibraryScreen(snapshot) { uri ->
                    send("play_uri", uri)
                    route = TvRoute.NOW_PLAYING
                }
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
                TvRoute.DEVICES -> DevicesScreen(snapshot) { id -> send("select_device", id) }
                TvRoute.FRIENDS -> FriendsScreen(snapshot)
                TvRoute.SETTINGS -> SettingsScreen(
                    snapshot = snapshot,
                    tvSettings = tvSettings,
                    volumes = volumes,
                    presetCount = presets.size,
                    packStatus = packStatus,
                    demoAudioEnabled = demoAudioEnabled,
                    companionInfo = companionInfo,
                    onSelectPalette = { name -> send("set_palette", name) },
                    onUpdateTvSettings = ::updateTvSettings,
                    onToggleDemoAudio = {
                        val next = !demoAudioEnabled
                        demoAudioEnabled = next
                        scope.launch(Dispatchers.IO) {
                            NativeBridge.nativeSetDemoMuted(!next)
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
                    onStartCompanion = {
                        val ip = onFindLanIp()
                        if (ip == null) {
                            companionInfo = "No active LAN IPv4 address found. Connect Ethernet or Wi-Fi."
                        } else {
                            scope.launch {
                                val msg = withContext(Dispatchers.IO) {
                                    val raw = NativeBridge.nativeStartCompanion(ip, filesDir.absolutePath)
                                    val obj = try { JSONObject(raw) } catch (_: Throwable) { null }
                                    if (obj?.optBoolean("ok") == true) {
                                        val info = obj.optJSONObject("info")
                                        "URL: ${info?.optString("url")}\nPairing code: ${info?.optString("pairing_code")}\n(Open on your phone on the same Wi-Fi)"
                                    } else {
                                        "Companion error: ${obj?.optString("error") ?: raw}"
                                    }
                                }
                                companionInfo = msg
                            }
                        }
                    },
                    onStopCompanion = {
                        scope.launch(Dispatchers.IO) {
                            NativeBridge.nativeStopCompanion()
                        }
                        companionInfo = null
                    },
                    onRefreshPresets = { refreshPresets() },
                )
                TvRoute.MILKDROP -> Unit
            }
        }
    }
}

@Composable
private fun TvNavItem(
    label: String,
    selected: Boolean,
    accent: Color,
    textColor: Color,
    mutedColor: Color,
    onClick: () -> Unit,
) {
    var focused by remember { mutableStateOf(false) }
    val bg = when {
        focused -> accent.copy(alpha = 0.25f)
        selected -> Color.White.copy(alpha = 0.10f)
        else -> Color.Transparent
    }
    Box(
        modifier = Modifier
            .fillMaxWidth()
            .scale(if (focused) 1.03f else 1f)
            .clip(RoundedCornerShape(10.dp))
            .background(bg)
            .border(
                width = if (focused) 2.dp else 0.dp,
                color = if (focused) accent else Color.Transparent,
                shape = RoundedCornerShape(10.dp),
            )
            .onFocusChanged { focused = it.isFocused }
            .focusable()
            .clickable(
                interactionSource = remember { MutableInteractionSource() },
                indication = null,
                onClick = onClick,
            )
            .padding(horizontal = 12.dp, vertical = 8.dp),
    ) {
        Text(
            text = label,
            color = if (selected || focused) textColor else mutedColor,
            fontSize = 14.sp,
            fontWeight = if (selected || focused) FontWeight.SemiBold else FontWeight.Normal,
        )
    }
}

@Composable
private fun TvCardTile(
    card: TvCard,
    palette: TvThemePalette,
    onClick: () -> Unit,
) {
    var focused by remember { mutableStateOf(false) }
    Column(
        modifier = Modifier
            .width(190.dp)
            .scale(if (focused) 1.05f else 1f)
            .clip(RoundedCornerShape(14.dp))
            .background(palette.surface)
            .border(
                width = if (focused) 3.dp else 0.dp,
                color = if (focused) palette.accent else Color.Transparent,
                shape = RoundedCornerShape(14.dp),
            )
            .onFocusChanged { focused = it.isFocused }
            .focusable()
            .clickable(onClick = onClick)
            .padding(12.dp),
    ) {
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(110.dp)
                .clip(RoundedCornerShape(10.dp))
                .background(card.artColor),
        )
        Spacer(modifier = Modifier.height(10.dp))
        Text(card.title, color = palette.text, fontSize = 15.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
        Text(card.subtitle, color = palette.muted, fontSize = 12.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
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
            .background(if (primary) palette.accent else palette.surface)
            .border(
                width = if (focused) 3.dp else 1.dp,
                color = if (focused) Color.White else palette.muted.copy(alpha = 0.25f),
                shape = RoundedCornerShape(999.dp),
            )
            .onFocusChanged { focused = it.isFocused }
            .focusable()
            .clickable(onClick = onClick)
            .padding(horizontal = 18.dp, vertical = 9.dp),
    ) {
        Text(label, color = if (primary) Color.Black else palette.text, fontSize = 13.sp, fontWeight = FontWeight.SemiBold)
    }
}

@Composable
private fun HomeScreen(snapshot: TvSnapshot, onPlayUri: (String) -> Unit) {
    val palette = snapshot.theme
    LazyColumn(verticalArrangement = Arrangement.spacedBy(22.dp)) {
        item {
            Text(
                text = if (snapshot.signedIn) "Good evening" else "Spotifast TV (Demo Mode)",
                color = palette.text,
                fontSize = 30.sp,
                fontWeight = FontWeight.Bold,
            )
        }
        items(snapshot.homeShelves) { shelf ->
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Text(shelf.title, color = palette.text, fontSize = 19.sp, fontWeight = FontWeight.SemiBold)
                LazyRow(
                    horizontalArrangement = Arrangement.spacedBy(16.dp),
                    contentPadding = PaddingValues(horizontal = 4.dp, vertical = 4.dp),
                ) {
                    items(shelf.items) { card ->
                        TvCardTile(card = card, palette = palette) { onPlayUri(card.uri) }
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

    Column(verticalArrangement = Arrangement.spacedBy(16.dp)) {
        Text("Search", color = palette.text, fontSize = 28.sp, fontWeight = FontWeight.Bold)
        OutlinedTextField(
            value = query,
            onValueChange = {
                query = it
                onQueryChange(it)
            },
            label = { Text("Tracks, artists, playlists") },
            singleLine = true,
            modifier = Modifier.fillMaxWidth(0.7f),
        )
        LazyRow(horizontalArrangement = Arrangement.spacedBy(16.dp)) {
            items(results) { card ->
                TvCardTile(card = card, palette = palette) { onPlayUri(card.uri) }
            }
        }
    }
}

@Composable
private fun LibraryScreen(snapshot: TvSnapshot, onPlayUri: (String) -> Unit) {
    val palette = snapshot.theme
    Column(verticalArrangement = Arrangement.spacedBy(16.dp)) {
        Text("Your Library", color = palette.text, fontSize = 28.sp, fontWeight = FontWeight.Bold)
        LazyRow(horizontalArrangement = Arrangement.spacedBy(16.dp)) {
            items(snapshot.libraryItems) { card ->
                TvCardTile(card = card, palette = palette) { onPlayUri(card.uri) }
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
) {
    val palette = snapshot.theme
    val track = snapshot.currentTrack
    val progress = if (track != null && track.durationMs > 0) {
        (snapshot.anchorPositionMs.toFloat() / track.durationMs.toFloat()).coerceIn(0f, 1f)
    } else 0f

    Column(verticalArrangement = Arrangement.spacedBy(16.dp)) {
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(176.dp)
                .clip(RoundedCornerShape(18.dp))
                .background(palette.surface),
        ) {
            VisualizerBackdrop(accent = palette.accent, modifier = Modifier.fillMaxSize())
            Row(
                modifier = Modifier.fillMaxSize().padding(20.dp),
                horizontalArrangement = Arrangement.spacedBy(20.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Box(
                    modifier = Modifier
                        .size(120.dp)
                        .clip(RoundedCornerShape(14.dp))
                        .background(palette.accent.copy(alpha = 0.45f)),
                )
                Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text(track?.title ?: "Nothing playing", color = palette.text, fontSize = 28.sp, fontWeight = FontWeight.Bold)
                    Text("${track?.artist ?: ""} • ${track?.album ?: ""}", color = palette.muted, fontSize = 15.sp)
                    Spacer(modifier = Modifier.height(4.dp))
                    Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                        TvButton("Full-Screen MilkDrop", palette, primary = true, onClick = onOpenMilkDrop)
                        TvButton("Lyrics", palette, onClick = onOpenLyrics)
                        TvButton(snapshot.activeDevice, palette, onClick = onOpenDevices)
                    }
                }
            }
        }

        Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
            LinearProgressIndicator(
                progress = { progress },
                color = palette.accent,
                trackColor = palette.surface,
                modifier = Modifier.fillMaxWidth().height(6.dp).clip(RoundedCornerShape(3.dp)),
            )
            Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                Text(formatTimeMs(snapshot.anchorPositionMs), color = palette.muted, fontSize = 12.sp)
                Text(formatTimeMs(track?.durationMs ?: 0L), color = palette.muted, fontSize = 12.sp)
            }
        }

        Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            TvButton(if (snapshot.shuffle) "Shuffle: On" else "Shuffle", palette, onClick = onShuffle)
            TvButton("Prev", palette, onClick = onPrev)
            TvButton(if (snapshot.isPlaying) "Pause" else "Play", palette, primary = true, onClick = onPlayPause)
            TvButton("Next", palette, onClick = onNext)
            TvButton("Repeat: ${snapshot.repeatMode}", palette, onClick = onRepeat)
        }

        Text("Up Next (Queue)", color = palette.text, fontSize = 18.sp, fontWeight = FontWeight.SemiBold)
        LazyColumn(verticalArrangement = Arrangement.spacedBy(6.dp)) {
            items(snapshot.queue) { q ->
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .background(palette.surface, RoundedCornerShape(10.dp))
                        .padding(horizontal = 16.dp, vertical = 10.dp),
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    Text("${q.title} — ${q.artist}", color = palette.text, fontSize = 14.sp)
                    Text(formatTimeMs(q.durationMs), color = palette.muted, fontSize = 13.sp)
                }
            }
        }
    }
}

@Composable
private fun LyricsScreen(snapshot: TvSnapshot) {
    val palette = snapshot.theme
    val activeIdx = snapshot.lyrics.indexOfLast { it.timeMs <= snapshot.anchorPositionMs }.coerceAtLeast(0)
    LazyColumn(verticalArrangement = Arrangement.spacedBy(14.dp)) {
        item { Text("Lyrics", color = palette.text, fontSize = 28.sp, fontWeight = FontWeight.Bold) }
        items(snapshot.lyrics.size) { i ->
            val line = snapshot.lyrics[i]
            val active = i == activeIdx
            Text(
                text = line.text,
                color = if (active) palette.accent else palette.muted,
                fontSize = if (active) 26.sp else 20.sp,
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
    Column(verticalArrangement = Arrangement.spacedBy(14.dp)) {
        Text("10-Band Equalizer", color = palette.text, fontSize = 28.sp, fontWeight = FontWeight.Bold)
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
private fun DevicesScreen(snapshot: TvSnapshot, onSelect: (String) -> Unit) {
    val palette = snapshot.theme
    Column(verticalArrangement = Arrangement.spacedBy(14.dp)) {
        Text("Spotify Connect Devices", color = palette.text, fontSize = 28.sp, fontWeight = FontWeight.Bold)
        snapshot.devices.forEach { d ->
            TvButton(
                label = "${d.name} (${d.kind})${if (d.active) " • Active" else ""}",
                palette = palette,
                primary = d.active,
                onClick = { onSelect(d.id) },
            )
        }
    }
}

@Composable
private fun FriendsScreen(snapshot: TvSnapshot) {
    val palette = snapshot.theme
    Column(verticalArrangement = Arrangement.spacedBy(14.dp)) {
        Text("Listening Activity", color = palette.text, fontSize = 28.sp, fontWeight = FontWeight.Bold)
        if (snapshot.friends.isEmpty()) {
            Text("Sign in via LAN Companion to view friend activity.", color = palette.muted, fontSize = 15.sp)
        } else {
            snapshot.friends.forEach { f ->
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .background(palette.surface, RoundedCornerShape(12.dp))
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
    demoAudioEnabled: Boolean,
    companionInfo: String?,
    onSelectPalette: (String) -> Unit,
    onUpdateTvSettings: (TvSettingsState) -> Unit,
    onToggleDemoAudio: () -> Unit,
    onDownloadPresets: () -> Unit,
    onStartCompanion: () -> Unit,
    onStopCompanion: () -> Unit,
    onRefreshPresets: () -> Unit,
) {
    val palette = snapshot.theme
    val idleChoices = listOf(15, 20, 30, 60, 120)
    LazyColumn(verticalArrangement = Arrangement.spacedBy(14.dp)) {
        item {
            Text("Settings", color = palette.text, fontSize = 28.sp, fontWeight = FontWeight.Bold)
            Text(snapshot.authStatus, color = palette.muted, fontSize = 13.sp)
        }
        item {
            Text("Theme (Default Album-Tinted + Uploaded)", color = palette.text, fontSize = 17.sp, fontWeight = FontWeight.SemiBold)
            Spacer(modifier = Modifier.height(6.dp))
            LazyRow(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                items(snapshot.availableThemes) { name ->
                    TvButton(name, palette, primary = palette.name == name) { onSelectPalette(name) }
                }
            }
        }
        item {
            Text("MilkDrop & Display ($presetCount presets)", color = palette.text, fontSize = 17.sp, fontWeight = FontWeight.SemiBold)
            Spacer(modifier = Modifier.height(6.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                TvButton(
                    label = "Idle Auto-Enter: ${if (tvSettings.milkdropIdleAutoEnter) "On" else "Off"}",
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
                TvButton("Refresh Presets", palette, onClick = onRefreshPresets)
            }
            Spacer(modifier = Modifier.height(8.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                TvButton("Download Preset Pack", palette, primary = presetCount == 0, onClick = onDownloadPresets)
                TvButton(
                    label = "Auto-Skip Slow: ${if (tvSettings.milkdropAutoSkipSlowPresets) "On" else "Off"}",
                    palette = palette,
                    primary = tvSettings.milkdropAutoSkipSlowPresets,
                ) {
                    onUpdateTvSettings(tvSettings.copy(milkdropAutoSkipSlowPresets = !tvSettings.milkdropAutoSkipSlowPresets))
                }
                TvButton(
                    label = "Demo Audio: ${if (demoAudioEnabled) "On" else "Muted"}",
                    palette = palette,
                    primary = demoAudioEnabled,
                    onClick = onToggleDemoAudio,
                )
            }
            packStatus?.let { msg ->
                Spacer(modifier = Modifier.height(4.dp))
                Text(msg, color = palette.accent, fontSize = 12.sp)
            }
        }
        item {
            Text("Local Files Storage", color = palette.text, fontSize = 17.sp, fontWeight = FontWeight.SemiBold)
            Text(tvSettings.localFilesPath ?: "None selected", color = palette.muted, fontSize = 12.sp)
            Spacer(modifier = Modifier.height(6.dp))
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
            Text("LAN Phone Companion (Port 8990)", color = palette.text, fontSize = 17.sp, fontWeight = FontWeight.SemiBold)
            Spacer(modifier = Modifier.height(6.dp))
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                TvButton("Start Companion", palette, primary = true, onClick = onStartCompanion)
                if (companionInfo != null) {
                    TvButton("Stop Companion", palette, onClick = onStopCompanion)
                }
            }
            companionInfo?.let { info ->
                Spacer(modifier = Modifier.height(8.dp))
                Text(
                    text = info,
                    color = palette.accent,
                    fontSize = 14.sp,
                    modifier = Modifier.background(palette.surface, RoundedCornerShape(10.dp)).padding(14.dp),
                )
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
