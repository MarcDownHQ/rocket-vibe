package com.rocketvibe.voice

import org.junit.Assert.*
import org.junit.Test

class MediaNewsTest {
  private val told = ArrayList<Map<String, Any?>>()
  private val news = MediaNews { told.add(it) }

  private fun stats(sent: Int, received: Int, energy: Double, seconds: Double, width: Int = 0) = listOf(
    Stat("O", "outbound-rtp", mapOf("kind" to "audio", "packetsSent" to sent.toLong())),
    Stat("I", "inbound-rtp", mapOf("kind" to "audio", "packetsReceived" to received.toLong(), "packetsLost" to 2, "totalAudioEnergy" to 0.0, "totalSamplesDuration" to seconds)),
    Stat("M", "media-source", mapOf("kind" to "audio", "totalAudioEnergy" to energy, "totalSamplesDuration" to seconds)),
    Stat("R", "remote-inbound-rtp", mapOf("kind" to "audio", "roundTripTime" to 0.034)),
    Stat("T", "transport", mapOf("selectedCandidatePairId" to "P")),
    Stat("P", "candidate-pair", mapOf("localCandidateId" to "L", "remoteCandidateId" to "H")),
    Stat("L", "local-candidate", mapOf("candidateType" to "relay", "protocol" to "udp", "relayProtocol" to "tls", "address" to "203.0.113.9")),
    Stat("H", "remote-candidate", mapOf("candidateType" to "host", "protocol" to "udp")),
    Stat("V", "inbound-rtp", mapOf("kind" to "video", "trackIdentifier" to "their-screen", "frameWidth" to width, "frameHeight" to width / 2, "framesPerSecond" to 14.6)),
  )

  @Suppress("UNCHECKED_CAST")
  private fun samples() = told.filter { it["kind"] == "sample" }.map { it["sample"] as Map<String, Any?> }

  @Test fun aSampleTellsWhatPassedSinceTheLastOne() {
    news.look(stats(100, 90, 1.0, 5.0), null, emptySet(), 0)
    news.look(stats(200, 190, 1.0, 5.0), null, emptySet(), 9_999)
    assertTrue(told.isEmpty())
    news.look(stats(600, 590, 1.0, 10.0), null, emptySet(), 10_000)
    news.look(stats(1100, 1080, 1.0, 20.0), null, emptySet(), 20_000)
    news.look(stats(40, 30, 1.0, 2.0), null, emptySet(), 30_000)
    val (first, second, renewed) = samples()
    assertEquals(600, first["sent"])
    assertEquals(false, first["microphoneSilent"])
    assertEquals(500, second["sent"]); assertEquals(490, second["received"]); assertEquals(0, second["lost"])
    assertEquals(34, second["roundTripMs"])
    assertEquals(true, second["microphoneSilent"]); assertEquals(true, second["soundSilent"])
    assertEquals(mapOf("local" to "relay", "remote" to "host", "transport" to "tls"), second["path"])
    assertEquals("a new connection counts from zero", 40, renewed["sent"])
    assertFalse(told.toString().contains("203.0.113.9"))
  }

  @Test fun aSharedScreenIsToldAtItsFirstPictureAndItsEnd() {
    val theirs = setOf("their-screen")
    news.look(stats(1, 1, 0.0, 1.0), null, theirs, 0)
    assertTrue(told.isEmpty())
    repeat(3) { news.look(stats(1, 1, 0.0, 1.0, 1920), null, theirs, 300) }
    news.look(stats(1, 1, 0.0, 1.0), null, theirs, 600)
    news.look(stats(1, 1, 0.0, 1.0), null, emptySet(), 900)
    assertEquals(listOf(1920, 0), told.map { it["width"] })
    assertEquals(listOf(false, false), told.map { it["own"] })
  }

  @Test fun whatComesOfAHostedScreenIsToldEverySecond() {
    val screen = { pictures: Int -> listOf(Stat("V", "inbound-rtp", mapOf("trackIdentifier" to "their-screen", "framesDecoded" to pictures.toLong(), "packetsReceived" to 9L))) }
    news.look(screen(0), null, emptySet(), 0, hosted = true)
    news.look(screen(0), null, setOf("their-screen"), 0)
    assertTrue(told.isEmpty())
    for (at in 0L..2_100L step 300) news.look(screen((at / 300).toInt()), null, setOf("their-screen"), at, hosted = true)
    assertEquals(listOf(0.0, 4.0), told.filter { it["kind"] == "screen" }.map { it["pictures"] })
    assertEquals(9.0, told.first()["packets"])
  }
}
