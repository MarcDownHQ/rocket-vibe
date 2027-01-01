package com.rocketvibe.voice

import java.util.Locale
import kotlin.math.roundToInt

/** One entry of libwebrtc's statistics. */
internal class Stat(val id: String, val type: String, private val members: Map<String, Any?>) {
  fun text(key: String): String? = members[key] as? String
  fun number(key: String): Double = (members[key] as? Number)?.toDouble() ?: 0.0
}

/**
 * What an external call's media does, for the call's record: a sample every ten
 * seconds, from libwebrtc's running totals, and a shared screen's first and last
 * picture. Mirrors `Sampler` in `apps/desktop/voice/src/call.rs`.
 */
internal class MediaNews(private val tell: (Map<String, Any?>) -> Unit) {
  private data class Heard(val energy: Double = 0.0, val seconds: Double = 0.0) {
    fun silentSince(before: Heard): Boolean {
      val lasted = seconds - before.seconds
      return lasted <= 0 || (energy - before.energy) / lasted < SILENCE
    }
  }
  private data class Totals(val sent: Double = 0.0, val received: Double = 0.0, val lost: Double = 0.0, val microphone: Heard = Heard(), val sound: Heard = Heard())

  private var before = Totals()
  private var sampledAt: Long? = null
  private var lookedAt: Long? = null
  private val showing = HashMap<Boolean, Boolean>()

  fun state(name: String) = tell(mapOf("kind" to "state", "state" to name.lowercase(Locale.ROOT)))

  /** [own] is this side's screen track, [theirs] the others'; what comes of theirs is told every second with [hosted], in a call a media server carries. */
  @Synchronized fun look(stats: Collection<Stat>, own: String?, theirs: Set<String>, now: Long, hosted: Boolean = false) {
    if (hosted && theirs.isNotEmpty() && lookedAt.let { it == null || now - it >= LOOK_MS }) {
      lookedAt = now
      val screen = stats.filter { it.type == "inbound-rtp" && it.text("trackIdentifier") in theirs }
      tell(mapOf("kind" to "screen", "pictures" to screen.sumOf { it.number("framesDecoded") }, "packets" to screen.sumOf { it.number("packetsReceived") }))
    }
    val sources = stats.filter { it.type == "media-source" && own != null && it.text("trackIdentifier") == own }.map { it.id }.toSet()
    val sent = stats.filter { it.type == "outbound-rtp" && it.text("mediaSourceId") in sources }.firstNotNullOfOrNull(::picture)
    val received = stats.filter { it.type == "inbound-rtp" && it.text("trackIdentifier") in theirs }.firstNotNullOfOrNull(::picture)
    shown(true, if (own == null) null else sent, own == null)
    shown(false, received, theirs.isEmpty())
    val at = sampledAt ?: now.also { sampledAt = it }
    if (now - at < EVERY_MS) return
    sampledAt = now
    tell(mapOf("kind" to "sample", "sample" to sample(stats) + mapOf("screenSent" to sent, "screenReceived" to received)))
  }

  private fun shown(own: Boolean, picture: Map<String, Int>?, gone: Boolean) {
    val was = showing[own] == true
    if (!was && picture != null) {
      showing[own] = true
      tell(mapOf("kind" to "picture", "own" to own, "width" to picture["width"], "height" to picture["height"]))
    } else if (was && gone) {
      showing[own] = false
      tell(mapOf("kind" to "picture", "own" to own, "width" to 0, "height" to 0))
    }
  }

  private fun picture(stat: Stat): Map<String, Int>? {
    val (width, height) = stat.number("frameWidth").toInt() to stat.number("frameHeight").toInt()
    if (width <= 0 || height <= 0) return null
    return mapOf("width" to width, "height" to height, "rate" to stat.number("framesPerSecond").roundToInt())
  }

  private fun sample(stats: Collection<Stat>): Map<String, Any?> {
    fun audio(type: String) = stats.filter { it.type == type && it.text("kind") == "audio" }
    fun total(type: String, key: String) = audio(type).sumOf { it.number(key) }
    fun heard(type: String) = Heard(total(type, "totalAudioEnergy"), total(type, "totalSamplesDuration"))
    val now = Totals(
      total("outbound-rtp", "packetsSent"), total("inbound-rtp", "packetsReceived"), total("inbound-rtp", "packetsLost"),
      heard("media-source"), heard("inbound-rtp"),
    )
    // A new connection counts from zero again.
    val since = if (now.sent < before.sent || now.received < before.received) Totals() else before
    before = now
    return mapOf(
      "sent" to (now.sent - since.sent).toInt(), "received" to (now.received - since.received).toInt(), "lost" to (now.lost - since.lost).toInt(),
      "roundTripMs" to audio("remote-inbound-rtp").map { it.number("roundTripTime") }.lastOrNull { it > 0 }?.let { (it * 1000).roundToInt() },
      "microphoneSilent" to now.microphone.silentSince(since.microphone), "soundSilent" to now.sound.silentSince(since.sound),
      "path" to path(stats),
    )
  }

  private fun path(stats: Collection<Stat>): Map<String, String>? {
    fun byId(id: String?) = stats.firstOrNull { it.id == id }
    val pair = byId(stats.firstNotNullOfOrNull { if (it.type == "transport") it.text("selectedCandidatePairId") else null }) ?: return null
    val local = byId(pair.text("localCandidateId")) ?: return null
    val remote = byId(pair.text("remoteCandidateId")) ?: return null
    return mapOf(
      "local" to (local.text("candidateType") ?: return null), "remote" to (remote.text("candidateType") ?: return null),
      "transport" to (local.text("relayProtocol") ?: local.text("protocol") ?: return null).lowercase(Locale.ROOT),
    )
  }

  private companion object {
    const val EVERY_MS = 10_000L
    const val LOOK_MS = 1_000L
    /** The mean energy under which a sound counts as silence: -60 dB of full scale. */
    const val SILENCE = 1e-6
  }
}
