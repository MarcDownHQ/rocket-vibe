package com.rocketvibe.voice

import kotlin.math.max
import kotlin.math.min

internal data class ScreenSize(val width: Int, val height: Int)

internal fun screenSize(width: Int, height: Int, lines: Int, external: Boolean): ScreenSize {
  val shorter = min(width, height).coerceAtLeast(1)
  val longer = max(width, height).coerceAtLeast(1)
  val scale = if (external) minOf(1.0, min(lines, 1080).toDouble() / shorter, 1920.0 / longer)
    else min(1.0, lines.toDouble() / shorter)
  fun even(n: Int) = ((n * scale).toInt() and 1.inv()).coerceAtLeast(2)
  return ScreenSize(even(width), even(height))
}
