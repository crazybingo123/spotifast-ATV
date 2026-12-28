package rocks.spotifast.atv.ui

import androidx.compose.ui.graphics.Color
import org.json.JSONArray
import org.json.JSONObject

data class TvTrack(
    val id: String,
    val title: String,
    val artist: String,
    val album: String,
    val artUrl: String?,
    val durationMs: Long,
)

data class TvCard(
    val id: String,
    val title: String,
    val subtitle: String,
    val uri: String,
    val artColor: Color,
)

data class TvShelf(
    val title: String,
    val items: List<TvCard>,
)

data class TvLyricLine(
    val timeMs: Long,
    val text: String,
)

data class TvDevice(
    val id: String,
    val name: String,
    val kind: String,
    val active: Boolean,
)

data class TvThemePalette(
    val name: String,
    val bg: Color,
    val surface: Color,
    val accent: Color,
    val text: Color,
    val muted: Color,
)

data class TvSnapshot(
    val signedIn: Boolean = false,
    val demoMode: Boolean = true,
    val isPlaying: Boolean = false,
    val shuffle: Boolean = false,
    val repeatMode: String = "off",
    val volumePercent: Int = 80,
    val anchorPositionMs: Long = 0L,
    val anchorMonotonicMs: Long = 0L,
    val activeDevice: String = "Spotifast TV",
    val authStatus: String = "",
    val currentTrack: TvTrack? = null,
    val homeShelves: List<TvShelf> = emptyList(),
    val libraryItems: List<TvCard> = emptyList(),
    val searchQuery: String = "",
    val searchResults: List<TvCard> = emptyList(),
    val queue: List<TvTrack> = emptyList(),
    val lyrics: List<TvLyricLine> = emptyList(),
    val devices: List<TvDevice> = emptyList(),
    val theme: TvThemePalette = TvThemePalette(
        name = "Spotify Dark",
        bg = Color(0xFF121214),
        surface = Color(0xFF1E1E24),
        accent = Color(0xFF1DB954),
        text = Color(0xFFF5F5F7),
        muted = Color(0xFFA0A0AC),
    ),
)

fun parseColorHex(hex: String, fallback: Color): Color = try {
    Color(android.graphics.Color.parseColor(hex))
} catch (_: Throwable) {
    fallback
}

private fun parseTrack(obj: JSONObject): TvTrack = TvTrack(
    id = obj.optString("id"),
    title = obj.optString("title"),
    artist = obj.optString("artist"),
    album = obj.optString("album"),
    artUrl = obj.optString("art_url").takeIf { it.isNotBlank() && it != "null" },
    durationMs = obj.optLong("duration_ms", 180_000L).coerceAtLeast(1L),
)

private fun parseCard(obj: JSONObject): TvCard = TvCard(
    id = obj.optString("id"),
    title = obj.optString("title"),
    subtitle = obj.optString("subtitle"),
    uri = obj.optString("uri"),
    artColor = parseColorHex(obj.optString("art_color"), Color(0xFF1DB954)),
)

private fun parseCards(arr: JSONArray?): List<TvCard> {
    if (arr == null) return emptyList()
    return (0 until arr.length()).mapNotNull { arr.optJSONObject(it)?.let(::parseCard) }
}

fun parseTvSnapshot(raw: String): TvSnapshot = try {
    val o = JSONObject(raw)
    val themeObj = o.optJSONObject("theme")
    val theme = if (themeObj != null) {
        TvThemePalette(
            name = themeObj.optString("name", "Spotify Dark"),
            bg = parseColorHex(themeObj.optString("bg"), Color(0xFF121214)),
            surface = parseColorHex(themeObj.optString("surface"), Color(0xFF1E1E24)),
            accent = parseColorHex(themeObj.optString("accent"), Color(0xFF1DB954)),
            text = parseColorHex(themeObj.optString("text"), Color(0xFFF5F5F7)),
            muted = parseColorHex(themeObj.optString("muted"), Color(0xFFA0A0AC)),
        )
    } else {
        TvSnapshot().theme
    }

    val shelvesArr = o.optJSONArray("home_shelves")
    val shelves = if (shelvesArr != null) {
        (0 until shelvesArr.length()).mapNotNull { idx ->
            shelvesArr.optJSONObject(idx)?.let { s ->
                TvShelf(
                    title = s.optString("title"),
                    items = parseCards(s.optJSONArray("items")),
                )
            }
        }
    } else {
        emptyList()
    }

    val queueArr = o.optJSONArray("queue")
    val queue = if (queueArr != null) {
        (0 until queueArr.length()).mapNotNull { queueArr.optJSONObject(it)?.let(::parseTrack) }
    } else {
        emptyList()
    }

    val lyricsArr = o.optJSONArray("lyrics")
    val lyrics = if (lyricsArr != null) {
        (0 until lyricsArr.length()).mapNotNull { idx ->
            lyricsArr.optJSONObject(idx)?.let { l ->
                TvLyricLine(
                    timeMs = l.optLong("time_ms", 0L),
                    text = l.optString("text"),
                )
            }
        }
    } else {
        emptyList()
    }

    val devArr = o.optJSONArray("devices")
    val devices = if (devArr != null) {
        (0 until devArr.length()).mapNotNull { idx ->
            devArr.optJSONObject(idx)?.let { d ->
                TvDevice(
                    id = d.optString("id"),
                    name = d.optString("name"),
                    kind = d.optString("kind"),
                    active = d.optBoolean("active", false),
                )
            }
        }
    } else {
        emptyList()
    }

    TvSnapshot(
        signedIn = o.optBoolean("signed_in", false),
        demoMode = o.optBoolean("demo_mode", true),
        isPlaying = o.optBoolean("is_playing", false),
        shuffle = o.optBoolean("shuffle", false),
        repeatMode = o.optString("repeat_mode", "off"),
        volumePercent = o.optInt("volume_percent", 80),
        anchorPositionMs = o.optLong("anchor_position_ms", 0L),
        anchorMonotonicMs = o.optLong("anchor_monotonic_ms", 0L),
        activeDevice = o.optString("active_device", "Spotifast TV"),
        authStatus = o.optString("auth_status", ""),
        currentTrack = o.optJSONObject("current_track")?.let(::parseTrack),
        homeShelves = shelves,
        libraryItems = parseCards(o.optJSONArray("library_items")),
        searchQuery = o.optString("search_query", ""),
        searchResults = parseCards(o.optJSONArray("search_results")),
        queue = queue,
        lyrics = lyrics,
        devices = devices,
        theme = theme,
    )
} catch (_: Throwable) {
    TvSnapshot()
}

fun formatTimeMs(ms: Long): String {
    val totalSec = (ms / 1000L).coerceAtLeast(0L)
    val m = totalSec / 60L
    val s = totalSec % 60L
    return "%d:%02d".format(m, s)
}
