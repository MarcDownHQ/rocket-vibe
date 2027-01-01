package com.rocketvibe.voice

import kotlin.math.ceil
import org.junit.Assert.*
import org.junit.Test

class CeilingTest {
  @Test fun aScreenGoesOutAsLargeAsTheCeilingTakesAndNoLarger() {
    assertEquals(1.0, Ceiling().scale(1080, 2400), 0.0)
    assertEquals(1.0, Ceiling(8160).scale(1080, 1920), 0.0)
    assertEquals(1.5, Ceiling(3600).scale(1080, 1920), 0.051)
    for ((blocks, width, height) in listOf(Triple(920, 1080, 1920), Triple(396, 1080, 2400), Triple(1, 1080, 2400))) {
      val scale = Ceiling(blocks).scale(width, height)
      assertTrue("$blocks $scale", ceil(width / scale / 16) * ceil(height / scale / 16) <= blocks)
    }
  }

  @Test fun nothingTakenIsAPause() {
    assertTrue(Ceiling(blocks = 0).paused && Ceiling(rate = 0).paused && Ceiling(kilobits = 0).paused)
    assertFalse(Ceiling().paused)
    assertEquals(1.0, Ceiling(blocks = 0).scale(1080, 1920), 0.0)
  }
}
