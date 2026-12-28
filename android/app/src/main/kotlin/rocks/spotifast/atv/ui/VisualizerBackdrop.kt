package rocks.spotifast.atv.ui

import androidx.compose.foundation.Canvas
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.Stroke
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext
import rocks.spotifast.atv.NativeBridge

/**
 * Live spectrum analyser + oscilloscope backdrop driven directly by
 * `NativeBridge.nativeSampleVisualizer` (post-EQ, pre-volume, zero-alloc).
 */
@Composable
fun VisualizerBackdrop(
    accent: Color,
    modifier: Modifier = Modifier,
) {
    val bars = remember { FloatArray(19) }
    val scope = remember { FloatArray(64) }
    var tick by remember { mutableIntStateOf(0) }

    LaunchedEffect(Unit) {
        val tmpBars = FloatArray(19)
        val tmpScope = FloatArray(64)
        while (true) {
            withContext(Dispatchers.Default) {
                NativeBridge.nativeSampleVisualizer(tmpBars, tmpScope)
            }
            tmpBars.copyInto(bars)
            tmpScope.copyInto(scope)
            tick++
            delay(33) // ~30 Hz UI backdrop without taxing Compose layout
        }
    }

    Canvas(modifier = modifier) {
        // Trigger redraw each sample tick.
        @Suppress("UNUSED_EXPRESSION")
        tick

        val w = size.width
        val h = size.height

        // Spectrum bars
        val gap = w * 0.01f
        val barWidth = (w - gap * (bars.size + 1)) / bars.size
        for (i in bars.indices) {
            val mag = bars[i].coerceIn(0f, 1f)
            val barH = (h * 0.65f * mag).coerceAtLeast(4f)
            val x = gap + i * (barWidth + gap)
            drawRoundRect(
                color = accent.copy(alpha = 0.28f + 0.45f * mag),
                topLeft = Offset(x, h - barH),
                size = Size(barWidth, barH),
                cornerRadius = CornerRadius(4f, 4f),
            )
        }

        // Oscilloscope waveform
        val path = Path()
        val midY = h * 0.35f
        val amp = h * 0.22f
        for (i in scope.indices) {
            val x = if (scope.size > 1) w * i / (scope.size - 1) else 0f
            val y = midY - scope[i].coerceIn(-1f, 1f) * amp
            if (i == 0) path.moveTo(x, y) else path.lineTo(x, y)
        }
        drawPath(
            path = path,
            color = accent.copy(alpha = 0.75f),
            style = Stroke(width = 3f),
        )
    }
}
