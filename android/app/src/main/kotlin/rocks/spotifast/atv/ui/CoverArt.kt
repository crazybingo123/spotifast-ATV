package rocks.spotifast.atv.ui

import android.graphics.BitmapFactory
import android.util.LruCache
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.net.HttpURLConnection
import java.net.URL

private object CoverArtCache {
    private val cache = LruCache<String, ImageBitmap>(64)

    fun get(url: String): ImageBitmap? = synchronized(cache) { cache.get(url) }

    fun put(url: String, bmp: ImageBitmap) = synchronized(cache) { cache.put(url, bmp) }

    suspend fun load(url: String): ImageBitmap? {
        get(url)?.let { return it }
        return withContext(Dispatchers.IO) {
            try {
                val conn = (URL(url).openConnection() as HttpURLConnection).apply {
                    connectTimeout = 6_000
                    readTimeout = 8_000
                    instanceFollowRedirects = true
                }
                try {
                    if (conn.responseCode in 200..299) {
                        val decoded = conn.inputStream.use { BitmapFactory.decodeStream(it) }
                        decoded?.asImageBitmap()?.also { put(url, it) }
                    } else {
                        null
                    }
                } finally {
                    conn.disconnect()
                }
            } catch (_: Throwable) {
                null
            }
        }
    }
}

@Composable
fun CoverArtTile(
    color: Color,
    title: String,
    size: Dp,
    artUrl: String? = null,
    cornerRadius: Dp = 8.dp,
    modifier: Modifier = Modifier,
) {
    var bitmap by remember(artUrl) { mutableStateOf(artUrl?.let(CoverArtCache::get)) }

    LaunchedEffect(artUrl) {
        if (!artUrl.isNullOrBlank() && bitmap == null) {
            bitmap = CoverArtCache.load(artUrl)
        }
    }

    val brush = Brush.linearGradient(
        colors = listOf(
            color,
            Color(
                red = (color.red * 0.42f).coerceIn(0f, 1f),
                green = (color.green * 0.42f).coerceIn(0f, 1f),
                blue = (color.blue * 0.55f).coerceIn(0f, 1f),
                alpha = 1f,
            ),
        ),
    )

    Box(
        modifier = modifier
            .size(size)
            .clip(RoundedCornerShape(cornerRadius))
            .background(brush),
        contentAlignment = Alignment.BottomStart,
    ) {
        val loaded = bitmap
        if (loaded != null) {
            Image(
                bitmap = loaded,
                contentDescription = title,
                contentScale = ContentScale.Crop,
                modifier = Modifier.fillMaxSize(),
            )
        } else {
            val initials = title.split(" ")
                .filter(String::isNotBlank)
                .take(2)
                .joinToString("") { it.first().uppercase() }
            Text(
                text = initials,
                color = Color.White.copy(alpha = 0.22f),
                fontSize = (size.value * 0.28f).sp,
                fontWeight = FontWeight.Black,
                modifier = Modifier.padding(horizontal = 10.dp, vertical = 6.dp),
            )
        }
    }
}
