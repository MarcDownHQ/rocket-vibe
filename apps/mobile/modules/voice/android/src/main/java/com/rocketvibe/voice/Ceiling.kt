package com.rocketvibe.voice

import kotlin.math.ceil

/**
 * What a media server takes of this side's shared screen: squares of 16 pixels a
 * side, pictures a second, kilobits a second; none at all of one of them is a pause.
 */
internal data class Ceiling(val blocks: Int? = null, val rate: Int? = null, val kilobits: Int? = null) {
  val paused get() = blocks == 0 || rate == 0 || kilobits == 0

  /** How much smaller each side of a [width] by [height] picture goes out. */
  fun scale(width: Int, height: Int): Double {
    val most = blocks?.takeIf { it > 0 } ?: return 1.0
    fun fits(scale: Double) = ceil(width / scale / 16) * ceil(height / scale / 16) <= most
    return generateSequence(0) { it + 1 }.map { 1 + it * 0.05 }.first(::fits)
  }
}
