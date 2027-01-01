package com.rocketvibe.voice

import kotlin.math.abs
import org.junit.Assert.*
import org.junit.Test

class ScreenSizeTest {
  @Test fun anExternalShareFitsTheOfferInBothOrientations() {
    for ((w, h) in listOf(1080 to 2400, 1440 to 3120, 2560 to 1600, 1080 to 1920, 2160 to 2160, 1920 to 800, 801 to 601)) {
      val (width, height) = screenSize(w, h, 2160, true)
      assertTrue(width in 2..w && height in 2..h)
      assertTrue(width % 2 == 0 && height % 2 == 0)
      assertTrue(abs(width.toDouble() * h / (height * w) - 1) < 0.01)
      assertTrue(((width + 15) / 16) * ((height + 15) / 16) <= 8160)
      assertEquals(ScreenSize(height, width), screenSize(h, w, 2160, true))
    }
    assertEquals(ScreenSize(864, 1920), screenSize(1080, 2400, 1080, true))
    assertEquals(ScreenSize(1080, 1920), screenSize(1080, 1920, 1080, true))
    assertEquals(ScreenSize(720, 1600), screenSize(1080, 2400, 720, true))
    assertEquals(ScreenSize(1080, 2400), screenSize(1080, 2400, 1080, false))
  }
}
