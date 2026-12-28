package rocks.spotifast.atv.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

/**
 * Renders a standards-compliant ISO/IEC 18004 QR Code (Byte mode, ECC Level L,
 * Versions 1..10) directly in Jetpack Compose with a crisp white quiet zone.
 */
@Composable
fun QrCodeView(
    content: String,
    size: Dp = 220.dp,
    modifier: Modifier = Modifier,
) {
    val matrix = remember(content) { QrEncoder.encode(content) }
    Box(
        modifier = modifier
            .size(size)
            .clip(RoundedCornerShape(16.dp))
            .background(Color.White),
    ) {
        Canvas(modifier = Modifier.matchParentSize()) {
            val dim = matrix.size
            if (dim <= 0) return@Canvas
            val quiet = 4
            val totalModules = dim + quiet * 2
            val cell = this.size.minDimension / totalModules.toFloat()
            val origin = quiet * cell
            for (y in 0 until dim) {
                val row = matrix[y]
                for (x in 0 until dim) {
                    if (row[x]) {
                        drawRect(
                            color = Color.Black,
                            topLeft = Offset(origin + x * cell, origin + y * cell),
                            size = Size(cell + 0.5f, cell + 0.5f),
                        )
                    }
                }
            }
        }
    }
}

internal object QrEncoder {
    // Version 1..10 specs for ECC Level L:
    // (totalCodewords, ecCodewordsPerBlock, numBlocks, alignmentCenters)
    private data class VersionSpec(
        val version: Int,
        val totalCodewords: Int,
        val ecPerBlock: Int,
        val blocksGroup1: Int,
        val dataPerBlock1: Int,
        val blocksGroup2: Int,
        val dataPerBlock2: Int,
        val alignment: IntArray,
    ) {
        val dataCodewords: Int get() = blocksGroup1 * dataPerBlock1 + blocksGroup2 * dataPerBlock2
        val size: Int get() = 17 + version * 4
    }

    private val SPECS = listOf(
        VersionSpec(1, 26, 7, 1, 19, 0, 0, intArrayOf()),
        VersionSpec(2, 44, 10, 1, 34, 0, 0, intArrayOf(6, 18)),
        VersionSpec(3, 70, 15, 1, 55, 0, 0, intArrayOf(6, 22)),
        VersionSpec(4, 100, 20, 1, 80, 0, 0, intArrayOf(6, 26)),
        VersionSpec(5, 134, 26, 1, 108, 0, 0, intArrayOf(6, 30)),
        VersionSpec(6, 172, 18, 2, 68, 0, 0, intArrayOf(6, 34)),
        VersionSpec(7, 196, 20, 2, 78, 0, 0, intArrayOf(6, 22, 38)),
        VersionSpec(8, 242, 24, 2, 97, 0, 0, intArrayOf(6, 24, 42)),
        VersionSpec(9, 292, 30, 2, 116, 0, 0, intArrayOf(6, 26, 46)),
        VersionSpec(10, 346, 18, 2, 68, 2, 69, intArrayOf(6, 28, 50)),
    )

    // Version info bits for versions 7..10 (18-bit Golay BCH)
    private val VERSION_BITS = mapOf(
        7 to 0x07C94,
        8 to 0x085BC,
        9 to 0x09A99,
        10 to 0x0A4D3,
    )

    // Precomputed format info strings for ECC Level L (bits 01) and masks 0..7
    // Already XOR-masked with 0x5412 per ISO/IEC 18004 Annex C.
    private val FORMAT_L = intArrayOf(
        0x77C4, 0x72F3, 0x7DAA, 0x789D, 0x662F, 0x6318, 0x6C41, 0x6976,
    )

    private val GF_EXP = IntArray(512)
    private val GF_LOG = IntArray(256)

    init {
        var x = 1
        for (i in 0 until 255) {
            GF_EXP[i] = x
            GF_LOG[x] = i
            x = x shl 1
            if (x and 0x100 != 0) x = x xor 0x11D
        }
        for (i in 255 until 512) {
            GF_EXP[i] = GF_EXP[i - 255]
        }
    }

    private fun gfMul(a: Int, b: Int): Int {
        if (a == 0 || b == 0) return 0
        return GF_EXP[GF_LOG[a] + GF_LOG[b]]
    }

    private fun rsGenerator(degree: Int): IntArray {
        var poly = intArrayOf(1)
        for (i in 0 until degree) {
            val next = IntArray(poly.size + 1)
            val factor = GF_EXP[i]
            for (j in poly.indices) {
                next[j] = next[j] xor poly[j]
                next[j + 1] = next[j + 1] xor gfMul(poly[j], factor)
            }
            poly = next
        }
        return poly
    }

    private fun rsCompute(data: IntArray, ecLen: Int): IntArray {
        val gen = rsGenerator(ecLen)
        val rem = IntArray(ecLen)
        for (b in data) {
            val factor = b xor rem[0]
            System.arraycopy(rem, 1, rem, 0, ecLen - 1)
            rem[ecLen - 1] = 0
            if (factor != 0) {
                for (j in 0 until ecLen) {
                    rem[j] = rem[j] xor gfMul(gen[j + 1], factor)
                }
            }
        }
        return rem
    }

    fun encode(text: String): Array<BooleanArray> {
        val bytes = text.toByteArray(Charsets.UTF_8)
        val spec = SPECS.firstOrNull { s ->
            val countBits = if (s.version <= 9) 8 else 16
            val neededBits = 4 + countBits + bytes.size * 8
            neededBits <= s.dataCodewords * 8
        } ?: SPECS.last()

        val dataCodewords = buildDataCodewords(bytes, spec)
        val interleaved = interleaveWithEc(dataCodewords, spec)

        val n = spec.size
        val isFunction = Array(n) { BooleanArray(n) }
        val base = Array(n) { BooleanArray(n) }

        drawFunctionPatterns(spec, base, isFunction)
        placeDataBits(interleaved, base, isFunction)

        var bestMask = 0
        var bestPenalty = Int.MAX_VALUE
        var bestGrid = base

        for (mask in 0..7) {
            val candidate = Array(n) { y -> base[y].clone() }
            applyMask(candidate, isFunction, mask)
            drawFormatBits(candidate, FORMAT_L[mask])
            val p = penaltyScore(candidate)
            if (p < bestPenalty) {
                bestPenalty = p
                bestMask = mask
                bestGrid = candidate
            }
        }
        drawFormatBits(bestGrid, FORMAT_L[bestMask])
        return bestGrid
    }

    private fun buildDataCodewords(bytes: ByteArray, spec: VersionSpec): IntArray {
        val bits = ArrayList<Int>(spec.dataCodewords * 8)
        fun pushBits(value: Int, count: Int) {
            for (i in count - 1 downTo 0) {
                bits.add((value ushr i) and 1)
            }
        }
        // Mode indicator: Byte mode (0100)
        pushBits(0b0100, 4)
        val countBits = if (spec.version <= 9) 8 else 16
        val maxLen = (spec.dataCodewords * 8 - 4 - countBits) / 8
        val len = bytes.size.coerceAtMost(maxLen)
        pushBits(len, countBits)
        for (i in 0 until len) {
            pushBits(bytes[i].toInt() and 0xFF, 8)
        }
        val capBits = spec.dataCodewords * 8
        val term = (capBits - bits.size).coerceAtMost(4)
        pushBits(0, term)
        while (bits.size % 8 != 0) bits.add(0)

        val out = IntArray(spec.dataCodewords)
        var idx = 0
        var bitPos = 0
        while (bitPos < bits.size && idx < out.size) {
            var v = 0
            for (k in 0 until 8) {
                v = (v shl 1) or bits[bitPos++]
            }
            out[idx++] = v
        }
        var pad = 0xEC
        while (idx < out.size) {
            out[idx++] = pad
            pad = if (pad == 0xEC) 0x11 else 0xEC
        }
        return out
    }

    private fun interleaveWithEc(data: IntArray, spec: VersionSpec): IntArray {
        val dataBlocks = ArrayList<IntArray>()
        val ecBlocks = ArrayList<IntArray>()
        var offset = 0
        repeat(spec.blocksGroup1) {
            val block = data.copyOfRange(offset, offset + spec.dataPerBlock1)
            offset += spec.dataPerBlock1
            dataBlocks.add(block)
            ecBlocks.add(rsCompute(block, spec.ecPerBlock))
        }
        repeat(spec.blocksGroup2) {
            val block = data.copyOfRange(offset, offset + spec.dataPerBlock2)
            offset += spec.dataPerBlock2
            dataBlocks.add(block)
            ecBlocks.add(rsCompute(block, spec.ecPerBlock))
        }

        val out = IntArray(spec.totalCodewords)
        var k = 0
        val maxDataLen = maxOf(spec.dataPerBlock1, spec.dataPerBlock2)
        for (i in 0 until maxDataLen) {
            for (b in dataBlocks) {
                if (i < b.size) out[k++] = b[i]
            }
        }
        for (i in 0 until spec.ecPerBlock) {
            for (e in ecBlocks) {
                out[k++] = e[i]
            }
        }
        return out
    }

    private fun drawFunctionPatterns(
        spec: VersionSpec,
        grid: Array<BooleanArray>,
        isFunc: Array<BooleanArray>,
    ) {
        val n = spec.size
        fun setMod(x: Int, y: Int, dark: Boolean) {
            if (x in 0 until n && y in 0 until n) {
                grid[y][x] = dark
                isFunc[y][x] = true
            }
        }

        fun drawFinder(cx: Int, cy: Int) {
            for (dy in -4..4) {
                for (dx in -4..4) {
                    val dist = maxOf(kotlin.math.abs(dx), kotlin.math.abs(dy))
                    setMod(cx + dx, cy + dy, dist != 2 && dist != 4)
                }
            }
        }
        drawFinder(3, 3)
        drawFinder(n - 4, 3)
        drawFinder(3, n - 4)

        // Timing patterns
        for (i in 0 until n) {
            if (!isFunc[6][i]) setMod(i, 6, i % 2 == 0)
            if (!isFunc[i][6]) setMod(6, i, i % 2 == 0)
        }

        // Alignment patterns (skip only the 3 corners occupied by finder patterns)
        val centers = spec.alignment
        if (centers.isNotEmpty()) {
            val first = centers.first()
            val last = centers.last()
            for (cy in centers) {
                for (cx in centers) {
                    val inFinder = (cx == first && cy == first) ||
                        (cx == first && cy == last) ||
                        (cx == last && cy == first)
                    if (inFinder) continue
                    for (dy in -2..2) {
                        for (dx in -2..2) {
                            val dist = maxOf(kotlin.math.abs(dx), kotlin.math.abs(dy))
                            setMod(cx + dx, cy + dy, dist != 1)
                        }
                    }
                }
            }
        }

        // Reserve format areas + dark module
        for (i in 0..8) {
            if (i != 6) {
                isFunc[8][i] = true
                isFunc[i][8] = true
            }
        }
        for (i in 0..7) {
            isFunc[8][n - 1 - i] = true
            isFunc[n - 1 - i][8] = true
        }
        setMod(8, n - 8, true)

        // Version info (versions 7+)
        val vBits = VERSION_BITS[spec.version]
        if (vBits != null) {
            for (i in 0 until 18) {
                val dark = ((vBits ushr i) and 1) != 0
                val a = n - 11 + (i % 3)
                val b = i / 3
                setMod(a, b, dark)
                setMod(b, a, dark)
            }
        }
    }

    private fun placeDataBits(
        codewords: IntArray,
        grid: Array<BooleanArray>,
        isFunc: Array<BooleanArray>,
    ) {
        val n = grid.size
        var bitIndex = 0
        val totalBits = codewords.size * 8
        var upward = true
        var col = n - 1
        while (col >= 1) {
            if (col == 6) col--
            for (rowStep in 0 until n) {
                val y = if (upward) n - 1 - rowStep else rowStep
                for (dx in 0..1) {
                    val x = col - dx
                    if (!isFunc[y][x]) {
                        val dark = if (bitIndex < totalBits) {
                            ((codewords[bitIndex ushr 3] ushr (7 - (bitIndex and 7))) and 1) != 0
                        } else {
                            false
                        }
                        grid[y][x] = dark
                        bitIndex++
                    }
                }
            }
            upward = !upward
            col -= 2
        }
    }

    private fun applyMask(grid: Array<BooleanArray>, isFunc: Array<BooleanArray>, mask: Int) {
        val n = grid.size
        for (y in 0 until n) {
            for (x in 0 until n) {
                if (isFunc[y][x]) continue
                val invert = when (mask) {
                    0 -> (x + y) % 2 == 0
                    1 -> y % 2 == 0
                    2 -> x % 3 == 0
                    3 -> (x + y) % 3 == 0
                    4 -> ((y / 2) + (x / 3)) % 2 == 0
                    5 -> (x * y) % 2 + (x * y) % 3 == 0
                    6 -> ((x * y) % 2 + (x * y) % 3) % 2 == 0
                    else -> ((x + y) % 2 + (x * y) % 3) % 2 == 0
                }
                if (invert) grid[y][x] = !grid[y][x]
            }
        }
    }

    private fun drawFormatBits(grid: Array<BooleanArray>, bits: Int) {
        val n = grid.size
        // Top-left around finder
        for (i in 0..5) grid[i][8] = ((bits ushr i) and 1) != 0
        grid[7][8] = ((bits ushr 6) and 1) != 0
        grid[8][8] = ((bits ushr 7) and 1) != 0
        grid[8][7] = ((bits ushr 8) and 1) != 0
        for (i in 9..14) grid[8][14 - i] = ((bits ushr i) and 1) != 0
        // Top-right & bottom-left
        for (i in 0..7) grid[8][n - 1 - i] = ((bits ushr i) and 1) != 0
        for (i in 8..14) grid[n - 15 + i][8] = ((bits ushr i) and 1) != 0
        grid[n - 8][8] = true
    }

    private fun penaltyScore(grid: Array<BooleanArray>): Int {
        val n = grid.size
        var score = 0
        // Rule 1: adjacent same-color modules in rows/cols
        for (y in 0 until n) {
            var run = 1
            for (x in 1 until n) {
                if (grid[y][x] == grid[y][x - 1]) {
                    run++
                    if (run == 5) score += 3 else if (run > 5) score++
                } else {
                    run = 1
                }
            }
        }
        for (x in 0 until n) {
            var run = 1
            for (y in 1 until n) {
                if (grid[y][x] == grid[y - 1][x]) {
                    run++
                    if (run == 5) score += 3 else if (run > 5) score++
                } else {
                    run = 1
                }
            }
        }
        // Rule 2: 2x2 blocks
        for (y in 0 until n - 1) {
            for (x in 0 until n - 1) {
                val c = grid[y][x]
                if (c == grid[y][x + 1] && c == grid[y + 1][x] && c == grid[y + 1][x + 1]) {
                    score += 3
                }
            }
        }
        return score
    }
}
