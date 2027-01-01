package com.rocketvibe.voice

import org.junit.Assert.assertEquals
import org.junit.Test

class VoiceRingingTest {
  @Test fun teamsUsesOnlyTheRemainingMinute() {
    assertEquals(60_000L, VoiceRinging.durationMs(70_000L, teams = true))
    assertEquals(55_000L, VoiceRinging.durationMs(55_000L, teams = true))
    assertEquals(250L, VoiceRinging.durationMs(250L, teams = true))
    assertEquals(45_000L, VoiceRinging.durationMs(60_000L, teams = false))
    assertEquals(1000L, VoiceRinging.durationMs(250L, teams = false))
  }
}
