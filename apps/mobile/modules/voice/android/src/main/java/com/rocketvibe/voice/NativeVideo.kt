package com.rocketvibe.voice

import android.content.ComponentCallbacks
import android.content.Context
import android.content.Intent
import android.content.res.Configuration
import android.media.projection.MediaProjection
import android.os.Build
import android.os.Handler
import android.os.Looper
import livekit.org.webrtc.Camera2Enumerator
import livekit.org.webrtc.CapturerObserver
import livekit.org.webrtc.EglBase
import livekit.org.webrtc.ScreenCapturerAndroid
import livekit.org.webrtc.SurfaceTextureHelper
import livekit.org.webrtc.VideoCapturer
import livekit.org.webrtc.VideoFrame
import livekit.org.webrtc.VideoSink
import livekit.org.webrtc.VideoTrack
import java.util.concurrent.CopyOnWriteArraySet

/** Frames a [VoiceVideoView] draws: a LiveKit room's track, a native call's, this side's capture. */
internal interface VideoFeed {
  fun addSink(sink: VideoSink)
  fun removeSink(sink: VideoSink)
}

internal data class RoomFeed(val track: io.livekit.android.room.track.VideoTrack) : VideoFeed {
  override fun addSink(sink: VideoSink) = track.addRenderer(sink)
  override fun removeSink(sink: VideoSink) = track.removeRenderer(sink)
}

/** A native call's remote track; gone with its peer connection, after which removing a sink throws. */
internal data class RtcFeed(val track: VideoTrack) : VideoFeed {
  override fun addSink(sink: VideoSink) { runCatching { track.addSink(sink) } }
  override fun removeSink(sink: VideoSink) { runCatching { track.removeSink(sink) } }
}

internal object NativeVideo {
  /** One EGL context for every native call: their decoders, captures and views share textures through it. */
  val egl: EglBase by lazy { EglBase.create() }
}

/**
 * This side's camera or screen in a native call. It outlives a media session:
 * its frames go to [target], the video source of the current peer
 * connection's factory, and to the previews drawing it. With [repeats] its last
 * picture goes again while nothing new comes: Android gives none of a still
 * screen, of which whoever joins then would see nothing.
 */
internal class LocalCapture private constructor(
  private val capturer: VideoCapturer,
  private val helper: SurfaceTextureHelper,
  private var onPicture: (() -> Unit)?,
  private val repeats: Boolean,
) : CapturerObserver, VideoFeed {
  @Volatile private var started = false
  private val sinks = CopyOnWriteArraySet<VideoSink>()
  /** When the last picture was taken, in nanoseconds; on the capture's thread, as what follows. */
  private var taken = 0L
  private val repeat = object : Runnable {
    override fun run() {
      if (!started) return
      if (System.nanoTime() - taken >= STILL_MS * 1_000_000) helper.forceFrame()
      helper.handler.postDelayed(this, STILL_MS)
    }
  }

  @Volatile var width = 0
    private set
  @Volatile var height = 0
    private set
  /** Called when the pictures change size, the phone turned. */
  @Volatile var onSize: (() -> Unit)? = null

  @Volatile var target: CapturerObserver? = null
    set(value) {
      field = value
      if (started) value?.onCapturerStarted(true)
    }

  override fun onCapturerStarted(success: Boolean) {
    started = success
    target?.onCapturerStarted(success)
  }

  override fun onCapturerStopped() {
    started = false
    target?.onCapturerStopped()
  }

  override fun onFrameCaptured(frame: VideoFrame) {
    onPicture?.let {
      onPicture = null
      it()
      if (repeats) helper.handler.postDelayed(repeat, STILL_MS)
    }
    // A picture given again keeps its first time, by which the encoder would drop it.
    val shown = if (!repeats || frame.timestampNs > taken) frame else VideoFrame(frame.buffer, frame.rotation, System.nanoTime())
    taken = shown.timestampNs
    if (shown.rotatedWidth != width || shown.rotatedHeight != height) {
      width = shown.rotatedWidth
      height = shown.rotatedHeight
      onSize?.invoke()
    }
    target?.onFrameCaptured(shown)
    sinks.forEach { it.onFrame(shown) }
  }

  /** The last picture once more, now. */
  fun again() { helper.handler.post { if (started) helper.forceFrame() } }

  override fun addSink(sink: VideoSink) { sinks.add(sink) }
  override fun removeSink(sink: VideoSink) { sinks.remove(sink) }

  private var stopResize: (() -> Unit)? = null

  fun stop() {
    stopResize?.invoke()
    stopResize = null
    target = null
    helper.handler.removeCallbacks(repeat)
    runCatching { capturer.stopCapture() }
    capturer.dispose()
    helper.dispose()
    sinks.clear()
  }

  companion object {
    /** How long a screen may stay still before its last picture goes again. */
    private const val STILL_MS = 1000L

    private fun start(app: Context, name: String, capturer: VideoCapturer, width: Int, height: Int, fps: Int, onPicture: (() -> Unit)? = null): LocalCapture? {
      val helper = SurfaceTextureHelper.create(name, NativeVideo.egl.eglBaseContext) ?: return null.also { capturer.dispose() }
      val capture = LocalCapture(capturer, helper, onPicture, repeats = name == "screen")
      return runCatching {
        capturer.initialize(helper, app, capture)
        capturer.startCapture(width, height, fps)
        capture
      }.getOrElse {
        capturer.dispose()
        helper.dispose()
        null
      }
    }

    /** The front camera, else the first one. */
    fun camera(app: Context): LocalCapture? {
      val cameras = Camera2Enumerator(app)
      val name = cameras.deviceNames.firstOrNull { cameras.isFrontFacing(it) } ?: cameras.deviceNames.firstOrNull() ?: return null
      val capturer = cameras.createCapturer(name, null) ?: return null
      return start(app, "camera", capturer, 1280, 720, 30)
    }

    /** The screen, from the user's MediaProjection consent; [onPicture] once it gave a picture, [ended] when Android ends the projection. */
    fun screen(app: Context, consent: Intent, lines: Int, fps: Int, external: Boolean, onPicture: () -> Unit, ended: (LocalCapture) -> Unit): LocalCapture? {
      fun display() = app.resources.displayMetrics.let { screenSize(it.widthPixels, it.heightPixels, lines, external) }
      val main = Handler(Looper.getMainLooper())
      var size = display()
      var active = true
      lateinit var capturer: ScreenCapturerAndroid
      lateinit var capture: LocalCapture
      fun resize(next: ScreenSize) {
        if (!active || size == next) return
        try {
          capturer.changeCaptureFormat(next.width, next.height, fps)
          size = next
        } catch (_: RuntimeException) {
          ended(capture)
        }
      }
      capturer = ScreenCapturerAndroid(consent, object : MediaProjection.Callback() {
        override fun onStop() { main.post { if (active) ended(capture) } }
        override fun onCapturedContentResize(width: Int, height: Int) {
          if (width > 0 && height > 0) main.post { resize(screenSize(width, height, lines, external)) }
        }
      })
      capture = start(app, "screen", capturer, size.width, size.height, fps, onPicture) ?: run { active = false; return null }
      val changes = object : ComponentCallbacks {
        override fun onConfigurationChanged(config: Configuration) = resize(display())
        override fun onLowMemory() = Unit
      }
      if (Build.VERSION.SDK_INT < 34) app.registerComponentCallbacks(changes)
      capture.stopResize = {
        active = false
        if (Build.VERSION.SDK_INT < 34) app.unregisterComponentCallbacks(changes)
      }
      return capture
    }
  }
}
