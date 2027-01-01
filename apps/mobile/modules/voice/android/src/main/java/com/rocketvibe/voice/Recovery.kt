package com.rocketvibe.voice

/**
 * When an external call whose media is cut restarts its connection, and when it
 * is given up: a restart's answer comes through the app's signalling, so none is
 * made while that is down. Times in milliseconds. Mirrors `recovery.rs` in
 * `apps/desktop/voice`.
 */
internal class Recovery {
  enum class Next { WAIT, RESTART, GIVE_UP }

  private var cut: Long? = null
  /** When the next restart is due, none running. */
  private var due: Long? = null
  private var renewing: Long? = null
  private var unsignalled = false
  private var signalledAgain: Long? = null

  val running get() = cut != null

  fun cut(now: Long, throughServer: Boolean) {
    cut = cut ?: now
    if (renewing == null && due == null) due = now + if (throughServer) CUT_SERVER else CUT_DIRECT
  }

  fun failed(now: Long) {
    cut = cut ?: now
    if (renewing == null) due = minOf(due ?: now, now)
  }

  fun recovered() {
    cut = null; due = null; renewing = null
  }

  /** A restart went out, or the other side moved the call to a new connection. */
  fun renewing(now: Long) {
    cut = cut ?: now
    due = null; renewing = now
  }

  /** The restart running was set aside for the other side's offer, or is asked for anew; false when none was. */
  fun again(now: Long): Boolean {
    if (renewing == null) return false
    renewing = null; due = now
    return true
  }

  fun refused(now: Long) {
    if (again(now)) due = now + REFUSED
  }

  fun signalling(up: Boolean, now: Long) {
    if (up != unsignalled) return
    unsignalled = !up
    if (!up) return
    signalledAgain = now
    if (again(now)) due = now + LATE_ANSWER
  }

  fun next(now: Long): Next {
    val since = cut ?: return Next.WAIT
    val atLast = since + GIVEN_UP_AT_LAST
    val end = if (unsignalled) atLast else minOf(maxOf(since + GIVEN_UP, (signalledAgain ?: since) + GIVEN_UP_BACK), atLast)
    if (now >= end) return Next.GIVE_UP
    val stuck = renewing?.let { now >= it + RENEWING } ?: false
    return if (!unsignalled && (stuck || due?.let { now >= it } == true)) Next.RESTART else Next.WAIT
  }

  private companion object {
    const val CUT_DIRECT = 5_000L
    const val CUT_SERVER = 10_000L
    /** How long a restart has to bring the media back before the next one. */
    const val RENEWING = 20_000L
    /** How long the answer to a restart made before the signalling dropped may still come once it is back. */
    const val LATE_ANSWER = 3_000L
    /** How soon a restart that could not be asked for goes out again. */
    const val REFUSED = 3_000L
    /** How long the media may stay cut, from the cut and from the signalling's return. */
    const val GIVEN_UP = 70_000L
    const val GIVEN_UP_BACK = 30_000L
    const val GIVEN_UP_AT_LAST = 120_000L
  }
}
