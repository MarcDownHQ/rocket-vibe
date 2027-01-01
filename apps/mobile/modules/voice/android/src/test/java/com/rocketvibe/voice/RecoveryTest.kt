package com.rocketvibe.voice

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class RecoveryTest {
  /** The seconds the call restarts at, and the one it gives up at, [events] happening at theirs. */
  private fun replay(vararg events: Pair<Int, Recovery.(Long) -> Unit>): Pair<List<Int>, Int?> {
    val recovery = Recovery()
    val restarts = ArrayList<Int>()
    for (second in 0..199) {
      val now = second * 1000L
      events.filter { it.first == second }.forEach { (_, event) -> recovery.event(now) }
      when (recovery.next(now)) {
        Recovery.Next.WAIT -> {}
        Recovery.Next.RESTART -> { restarts.add(second); recovery.renewing(now) }
        Recovery.Next.GIVE_UP -> return restarts to second
      }
    }
    return restarts to null
  }

  private val cut: Recovery.(Long) -> Unit = { cut(it, false) }
  private val down: Recovery.(Long) -> Unit = { signalling(false, it) }
  private val up: Recovery.(Long) -> Unit = { signalling(true, it) }
  private val back: Recovery.(Long) -> Unit = { recovered() }
  private val refused: Recovery.(Long) -> Unit = { refused(it) }

  @Test fun noRestartIsSpentWhileNobodyCanAnswerIt() {
    assertEquals(listOf(70) to null, replay(0 to cut, 1 to down, 70 to up, 78 to back))
  }

  @Test fun aCallNobodyCanSignalEndsAfterTwoMinutes() {
    assertEquals(emptyList<Int>() to 120, replay(0 to cut, 1 to down))
    assertEquals(listOf(60, 80) to 90, replay(0 to cut, 1 to down, 60 to up))
    assertEquals(listOf(110) to 120, replay(0 to cut, 1 to down, 110 to up))
  }

  @Test fun aCutRestartsEveryTwentySecondsThenEndsTheCall() {
    assertEquals(listOf(5, 25, 45, 65) to 70, replay(0 to cut))
    assertEquals(listOf(10, 30, 50) to 70, replay(0 to { cut(it, true) }))
    assertEquals(listOf(20, 40, 60) to 70, replay(0 to { renewing(it) }))
    assertEquals(listOf(2) to null, replay(0 to cut, 2 to { failed(it) }, 3 to { failed(it) }, 4 to back))
  }

  @Test fun aRestartNotTakenGoesOutAgainInSeconds() {
    assertEquals(listOf(5, 9) to null, replay(0 to cut, 6 to refused, 12 to back))
    assertEquals(listOf(5, 6) to null, replay(0 to cut, 6 to { assertTrue(again(it)) }, 8 to back))
    assertEquals(emptyList<Int>() to null, replay(0 to refused, 1 to down, 2 to up))
  }

  @Test fun aLateAnswerIsWaitedForOnceSignallingIsBack() {
    assertEquals(listOf(5) to null, replay(0 to cut, 6 to down, 8 to up, 10 to back))
    assertEquals(listOf(5, 11) to null, replay(0 to cut, 6 to down, 8 to up, 12 to back))
  }
}
