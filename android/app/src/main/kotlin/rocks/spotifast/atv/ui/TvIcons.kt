package rocks.spotifast.atv.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

/**
 * Crisp minimal vector icons drawn directly in Compose Canvas to match the
 * official Spotify TV visual language without adding heavy icon-pack bloat.
 */
enum class TvIcon {
    SEARCH,
    HOME,
    LIBRARY,
    NOW_PLAYING,
    SETTINGS,
    PLAY,
    PAUSE,
    PREV,
    NEXT,
    SHUFFLE,
    REPEAT,
    LYRICS,
    QUEUE,
    DEVICES,
    EQUALIZER,
    MILKDROP,
    FRIENDS,
    USER,
}

@Composable
fun TvGlyph(
    icon: TvIcon,
    tint: Color,
    size: Dp = 24.dp,
    modifier: Modifier = Modifier,
) {
    Canvas(modifier = modifier.size(size)) {
        val w = this.size.width
        val h = this.size.height
        val stroke = Stroke(width = w * 0.085f, cap = StrokeCap.Round, join = StrokeJoin.Round)

        when (icon) {
            TvIcon.SEARCH -> {
                val r = w * 0.28f
                val cx = w * 0.43f
                val cy = h * 0.43f
                drawCircle(color = tint, radius = r, center = Offset(cx, cy), style = stroke)
                drawLine(
                    color = tint,
                    start = Offset(cx + r * 0.72f, cy + r * 0.72f),
                    end = Offset(w * 0.85f, h * 0.85f),
                    strokeWidth = w * 0.095f,
                    cap = StrokeCap.Round,
                )
            }
            TvIcon.HOME -> {
                val p = Path().apply {
                    moveTo(w * 0.16f, h * 0.46f)
                    lineTo(w * 0.50f, h * 0.15f)
                    lineTo(w * 0.84f, h * 0.46f)
                    lineTo(w * 0.84f, h * 0.84f)
                    lineTo(w * 0.60f, h * 0.84f)
                    lineTo(w * 0.60f, h * 0.58f)
                    lineTo(w * 0.40f, h * 0.58f)
                    lineTo(w * 0.40f, h * 0.84f)
                    lineTo(w * 0.16f, h * 0.84f)
                    close()
                }
                drawPath(path = p, color = tint, style = stroke)
            }
            TvIcon.LIBRARY -> {
                drawLine(tint, Offset(w * 0.20f, h * 0.18f), Offset(w * 0.20f, h * 0.82f), strokeWidth = w * 0.09f, cap = StrokeCap.Round)
                drawLine(tint, Offset(w * 0.44f, h * 0.18f), Offset(w * 0.44f, h * 0.82f), strokeWidth = w * 0.09f, cap = StrokeCap.Round)
                drawLine(tint, Offset(w * 0.64f, h * 0.22f), Offset(w * 0.82f, h * 0.80f), strokeWidth = w * 0.09f, cap = StrokeCap.Round)
            }
            TvIcon.NOW_PLAYING -> {
                // 3-bar audio waveform glyph
                drawLine(tint, Offset(w * 0.24f, h * 0.36f), Offset(w * 0.24f, h * 0.76f), strokeWidth = w * 0.10f, cap = StrokeCap.Round)
                drawLine(tint, Offset(w * 0.50f, h * 0.20f), Offset(w * 0.50f, h * 0.80f), strokeWidth = w * 0.10f, cap = StrokeCap.Round)
                drawLine(tint, Offset(w * 0.76f, h * 0.44f), Offset(w * 0.76f, h * 0.72f), strokeWidth = w * 0.10f, cap = StrokeCap.Round)
            }
            TvIcon.SETTINGS -> {
                drawCircle(color = tint, radius = w * 0.15f, center = Offset(w * 0.5f, h * 0.5f), style = stroke)
                drawCircle(color = tint, radius = w * 0.31f, center = Offset(w * 0.5f, h * 0.5f), style = stroke)
                for (i in 0 until 6) {
                    val angle = i * (Math.PI / 3.0)
                    val cos = kotlin.math.cos(angle).toFloat()
                    val sin = kotlin.math.sin(angle).toFloat()
                    drawLine(
                        color = tint,
                        start = Offset(w * 0.5f + cos * w * 0.31f, h * 0.5f + sin * h * 0.31f),
                        end = Offset(w * 0.5f + cos * w * 0.41f, h * 0.5f + sin * h * 0.41f),
                        strokeWidth = w * 0.095f,
                        cap = StrokeCap.Round,
                    )
                }
            }
            TvIcon.PLAY -> {
                val p = Path().apply {
                    moveTo(w * 0.30f, h * 0.20f)
                    lineTo(w * 0.80f, h * 0.50f)
                    lineTo(w * 0.30f, h * 0.80f)
                    close()
                }
                drawPath(path = p, color = tint)
            }
            TvIcon.PAUSE -> {
                drawRoundRect(tint, Offset(w * 0.25f, h * 0.22f), Size(w * 0.18f, h * 0.56f), CornerRadius(w * 0.05f))
                drawRoundRect(tint, Offset(w * 0.57f, h * 0.22f), Size(w * 0.18f, h * 0.56f), CornerRadius(w * 0.05f))
            }
            TvIcon.PREV -> {
                drawRoundRect(tint, Offset(w * 0.20f, h * 0.24f), Size(w * 0.10f, h * 0.52f), CornerRadius(w * 0.03f))
                val p = Path().apply {
                    moveTo(w * 0.78f, h * 0.24f)
                    lineTo(w * 0.34f, h * 0.50f)
                    lineTo(w * 0.78f, h * 0.76f)
                    close()
                }
                drawPath(path = p, color = tint)
            }
            TvIcon.NEXT -> {
                val p = Path().apply {
                    moveTo(w * 0.22f, h * 0.24f)
                    lineTo(w * 0.66f, h * 0.50f)
                    lineTo(w * 0.22f, h * 0.76f)
                    close()
                }
                drawPath(path = p, color = tint)
                drawRoundRect(tint, Offset(w * 0.70f, h * 0.24f), Size(w * 0.10f, h * 0.52f), CornerRadius(w * 0.03f))
            }
            TvIcon.SHUFFLE -> {
                val p1 = Path().apply {
                    moveTo(w * 0.16f, h * 0.30f)
                    lineTo(w * 0.36f, h * 0.30f)
                    lineTo(w * 0.64f, h * 0.70f)
                    lineTo(w * 0.84f, h * 0.70f)
                }
                val p2 = Path().apply {
                    moveTo(w * 0.16f, h * 0.70f)
                    lineTo(w * 0.36f, h * 0.70f)
                    lineTo(w * 0.64f, h * 0.30f)
                    lineTo(w * 0.84f, h * 0.30f)
                }
                drawPath(p1, tint, style = stroke)
                drawPath(p2, tint, style = stroke)
            }
            TvIcon.REPEAT -> {
                val p = Path().apply {
                    moveTo(w * 0.20f, h * 0.36f)
                    lineTo(w * 0.78f, h * 0.36f)
                    lineTo(w * 0.66f, h * 0.22f)
                    moveTo(w * 0.80f, h * 0.64f)
                    lineTo(w * 0.22f, h * 0.64f)
                    lineTo(w * 0.34f, h * 0.78f)
                }
                drawPath(p, tint, style = stroke)
            }
            TvIcon.LYRICS -> {
                // Microphone / lyrics lines
                drawLine(tint, Offset(w * 0.18f, h * 0.28f), Offset(w * 0.82f, h * 0.28f), strokeWidth = w * 0.09f, cap = StrokeCap.Round)
                drawLine(tint, Offset(w * 0.18f, h * 0.50f), Offset(w * 0.68f, h * 0.50f), strokeWidth = w * 0.09f, cap = StrokeCap.Round)
                drawLine(tint, Offset(w * 0.18f, h * 0.72f), Offset(w * 0.52f, h * 0.72f), strokeWidth = w * 0.09f, cap = StrokeCap.Round)
            }
            TvIcon.QUEUE -> {
                drawLine(tint, Offset(w * 0.18f, h * 0.26f), Offset(w * 0.82f, h * 0.26f), strokeWidth = w * 0.085f, cap = StrokeCap.Round)
                drawLine(tint, Offset(w * 0.18f, h * 0.50f), Offset(w * 0.82f, h * 0.50f), strokeWidth = w * 0.085f, cap = StrokeCap.Round)
                drawLine(tint, Offset(w * 0.18f, h * 0.74f), Offset(w * 0.62f, h * 0.74f), strokeWidth = w * 0.085f, cap = StrokeCap.Round)
            }
            TvIcon.DEVICES -> {
                // Speaker + TV connect icon
                drawRoundRect(tint, Offset(w * 0.16f, h * 0.22f), Size(w * 0.68f, h * 0.44f), CornerRadius(w * 0.08f), style = stroke)
                drawLine(tint, Offset(w * 0.34f, h * 0.78f), Offset(w * 0.66f, h * 0.78f), strokeWidth = w * 0.09f, cap = StrokeCap.Round)
            }
            TvIcon.EQUALIZER -> {
                // 3 vertical sliders with knobs
                val xs = listOf(0.24f, 0.50f, 0.76f)
                val knobs = listOf(0.35f, 0.65f, 0.45f)
                xs.zip(knobs).forEach { (xf, kf) ->
                    drawLine(tint, Offset(w * xf, h * 0.20f), Offset(w * xf, h * 0.80f), strokeWidth = w * 0.075f, cap = StrokeCap.Round)
                    drawCircle(tint, radius = w * 0.09f, center = Offset(w * xf, h * kf))
                }
            }
            TvIcon.MILKDROP -> {
                // Four-point star / visualizer sparkle
                val p = Path().apply {
                    moveTo(w * 0.50f, h * 0.14f)
                    lineTo(w * 0.59f, h * 0.41f)
                    lineTo(w * 0.86f, h * 0.50f)
                    lineTo(w * 0.59f, h * 0.59f)
                    lineTo(w * 0.50f, h * 0.86f)
                    lineTo(w * 0.41f, h * 0.59f)
                    lineTo(w * 0.14f, h * 0.50f)
                    lineTo(w * 0.41f, h * 0.41f)
                    close()
                }
                drawPath(p, tint)
            }
            TvIcon.FRIENDS -> {
                drawCircle(tint, radius = w * 0.16f, center = Offset(w * 0.42f, h * 0.34f), style = stroke)
                val p = Path().apply {
                    moveTo(w * 0.16f, h * 0.80f)
                    quadraticTo(w * 0.42f, h * 0.56f, w * 0.68f, h * 0.80f)
                }
                drawPath(p, tint, style = stroke)
                drawCircle(tint, radius = w * 0.11f, center = Offset(w * 0.72f, h * 0.38f), style = stroke)
            }
            TvIcon.USER -> {
                drawCircle(tint, radius = w * 0.17f, center = Offset(w * 0.50f, h * 0.34f), style = stroke)
                val p = Path().apply {
                    moveTo(w * 0.20f, h * 0.82f)
                    quadraticTo(w * 0.50f, h * 0.56f, w * 0.80f, h * 0.82f)
                }
                drawPath(p, tint, style = stroke)
            }
        }
    }
}
