package com.rocketvibe.voice

import org.junit.Assert.*
import org.junit.Test

class MicrophoneTest {
  @Test fun ordinarySpeechKeepsItsGain() {
    for (sample in listOf(-28000f, -500f, 0f, 1234f, 28000f)) {
      assertEquals(sample, limitedInput(sample), 0f)
    }
  }

  @Test fun peaksRemainDistinctWithoutClippingEitherSide() {
    val loud = limitedInput(32767f)
    val boosted = limitedInput(65534f)
    assertTrue(loud > 28000f && boosted > loud && boosted < 32767f)
    assertEquals(-boosted, limitedInput(-65534f), 0f)
  }
}
