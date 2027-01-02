package com.rocketvibe.voice

import android.Manifest
import android.content.pm.PackageManager
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class LocalHoldTest {
  private val runner = InstrumentationRegistry.getInstrumentation()

  @Test fun theCameraReturnsWithANewCaptureOnTheReplacementConnection() {
    val context = runner.targetContext
    assumeTrue(context.checkSelfPermission(Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED)
    assumeTrue(context.packageManager.hasSystemFeature(PackageManager.FEATURE_CAMERA_ANY))
    val session = JitsiSession(context, {}, { error(it) })
    val offers = LinkedBlockingQueue<String>()
    val frames = LinkedBlockingQueue<Long>()
    fun watchCamera() {
      val feed = session.videoFeed("local", false) ?: error("No camera")
      feed.addSink { frame -> frames.add(frame.timestampNs) }
    }
    try {
      runner.runOnMainSync {
        session.onLocalOffer = { sdp, _, _ -> offers.add(sdp) }
        session.startExternal("local", answering = false, video = true, videoUpFront = true)
      }
      checkNotNull(offers.poll(10, TimeUnit.SECONDS))
      runner.runOnMainSync {
        assertTrue(session.setCamera(true))
        watchCamera()
      }
      val last = checkNotNull(frames.poll(10, TimeUnit.SECONDS))
      runner.runOnMainSync {
        assertTrue(session.setCallHeld(true))
        assertTrue(session.cameraWanted)
        assertTrue(session.videoFeed("local", false) == null)
        session.newOffer()
      }
      frames.clear()
      checkNotNull(offers.poll(10, TimeUnit.SECONDS))
      assertTrue(frames.poll(300, TimeUnit.MILLISECONDS) == null)
      runner.runOnMainSync {
        assertTrue(session.setCallHeld(false))
        watchCamera()
      }
      assertTrue(checkNotNull(frames.poll(10, TimeUnit.SECONDS)) > last)
      assertTrue(offers.isEmpty())
    } finally {
      runner.runOnMainSync { session.close() }
    }
  }

  @Test fun aFreshIncomingOfferIsAnsweredWithNormalDirectionsWhileHeld() {
    val offers = LinkedBlockingQueue<String>()
    val answers = LinkedBlockingQueue<String>()
    val caller = JitsiSession(runner.targetContext, {}, { error(it) })
    val receiver = JitsiSession(runner.targetContext, {}, { error(it) })
    try {
      runner.runOnMainSync {
        caller.onLocalOffer = { sdp, _, _ -> offers.add(sdp) }
        caller.startExternal("caller", answering = false, video = true)
        receiver.startExternal("receiver", answering = true, video = true)
        assertTrue(caller.setCallHeld(true))
        assertTrue(receiver.setCallHeld(true))
      }
      repeat(2) { turn ->
        if (turn == 1) runner.runOnMainSync { caller.newOffer() }
        val offer = offers.poll(10, TimeUnit.SECONDS) ?: error("No offer")
        runner.runOnMainSync {
          receiver.remoteOffer(offer, fresh = turn == 1) { answers.add(it.orEmpty()) }
        }
        val answer = answers.poll(10, TimeUnit.SECONDS) ?: error("No answer")
        assertTrue(answer.substringAfter("m=audio ").substringBefore("\r\nm=").contains("a=sendrecv"))
        runner.runOnMainSync {
          assertTrue(receiver.localHold)
          assertTrue(receiver.members().first()["muted"] == true)
        }
      }
    } finally {
      runner.runOnMainSync { caller.close(); receiver.close() }
    }
  }

  @Test fun replacementConnectionKeepsAudioNegotiatedAndResumesWithoutAnOffer() {
    val offers = LinkedBlockingQueue<String>()
    val session = JitsiSession(runner.targetContext, {}, { error(it) })
    try {
      runner.runOnMainSync {
        assertFalse(session.setCallHeld(true))
        session.onLocalOffer = { sdp, _, _ -> offers.add(sdp) }
        session.startExternal("local", answering = false, video = true, videoUpFront = true)
        assertTrue(session.setCallHeld(true))
      }
      repeat(2) { turn ->
        if (turn == 1) runner.runOnMainSync { session.newOffer() }
        val offer = offers.poll(10, TimeUnit.SECONDS) ?: error("No offer")
        assertTrue(offer.substringAfter("m=audio ").substringBefore("\r\nm=").contains("a=sendrecv"))
        runner.runOnMainSync {
          assertTrue(session.localHold)
          session.setMicrophone(true)
          assertTrue(session.members().first()["muted"] == true)
          assertFalse(session.setCamera(true))
        }
      }
      runner.runOnMainSync {
        repeat(2) {
          assertTrue(session.setCallHeld(false))
          assertFalse(session.localHold)
          assertEquals(false, session.members().first()["camera"])
          assertEquals(false, session.members().first()["muted"])
          assertTrue(session.setCallHeld(true))
        }
      }
      assertTrue(offers.isEmpty())
    } finally {
      runner.runOnMainSync { session.close() }
    }
  }
}
