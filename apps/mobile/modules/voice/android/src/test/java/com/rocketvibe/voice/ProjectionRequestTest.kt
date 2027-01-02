package com.rocketvibe.voice

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ProjectionRequestTest {
  @Test fun aPickerReturningAfterResumeCannotStartAnOldShare() {
    val answers = mutableListOf<Boolean>()
    val request = ProjectionRequest { answers.add(it) }
    request.cancel()
    assertEquals(listOf(false), answers)
    request.accept { error("late consent started capture") }
    request.cancel()
    assertEquals(listOf(false), answers)
  }

  @Test fun cancellingWhileTheProjectionServiceStartsInvalidatesOnlyThatShare() {
    var started = 0
    val first = ProjectionRequest { assertTrue(it) }
    first.accept { started++ }
    first.cancel()
    val next = ProjectionRequest { assertTrue(it) }
    next.accept { started++ }
    assertFalse(first.active)
    assertTrue(next.active)
    assertEquals(2, started)
  }
}
