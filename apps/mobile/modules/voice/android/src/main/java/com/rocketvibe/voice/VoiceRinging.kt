package com.rocketvibe.voice

import android.app.Activity
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.ContentResolver
import android.content.Context
import android.content.Intent
import android.media.AudioAttributes
import android.net.Uri
import android.os.Build
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.app.Person
import java.lang.ref.WeakReference
import java.security.SecureRandom

/**
 * An incoming direct call (docs/protocol/VOICE.md): a ringing call
 * notification that opens [IncomingCallActivity] over the lock screen. The
 * app's push service builds the links (it alone reads the session) and calls in.
 */
object VoiceRinging {
  private const val CHANNEL = "voice_calls"
  internal const val EXTRA_RING = "ring"
  internal const val EXTRA_CALLER = "caller"
  internal const val EXTRA_LABEL = "label"
  internal const val EXTRA_ANSWER = "answer"
  internal const val EXTRA_DECLINE = "decline"
  private const val NONCES = "rv-ring-nonces"
  private const val NONCE_GRACE_MS = 120_000L
  private val random = SecureRandom()
  private val nonceLock = Any()
  private var screen: WeakReference<Activity>? = null
  private var showing: String? = null

  internal fun durationMs(timeoutMs: Long, teams: Boolean) =
    if (teams) timeoutMs.coerceIn(1L, 60_000L) else timeoutMs.coerceIn(1000L, 45_000L)

  private fun withNonce(context: Context, answer: String, timeoutMs: Long): String {
    val bytes = ByteArray(16).also { random.nextBytes(it) }
    val nonce = bytes.joinToString("") { "%02x".format(it) }
    val now = System.currentTimeMillis()
    synchronized(nonceLock) {
      val prefs = context.getSharedPreferences(NONCES, Context.MODE_PRIVATE)
      val edit = prefs.edit()
      for ((key, value) in prefs.all) if ((value as? Long ?: 0L) < now) edit.remove(key)
      edit.putLong(nonce, now + timeoutMs + NONCE_GRACE_MS).commit()
    }
    return answer + (if (answer.contains('?')) "&" else "?") + "nonce=" + nonce
  }

  /** True once for a nonce [show] minted and that has not expired; false ever after. */
  @JvmStatic
  fun consumeNonce(context: Context, nonce: String): Boolean {
    if (!nonce.matches(Regex("[0-9a-f]{32}"))) return false
    synchronized(nonceLock) {
      val prefs = context.getSharedPreferences(NONCES, Context.MODE_PRIVATE)
      val until = prefs.getLong(nonce, 0L)
      if (until == 0L) return false
      prefs.edit().remove(nonce).commit()
      return until >= System.currentTimeMillis()
    }
  }

  private fun id(ring: String) = ("voice-ring:" + ring).hashCode()

  private fun channel(context: Context) {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return
    val manager = context.getSystemService(NotificationManager::class.java) ?: return
    if (manager.getNotificationChannel(CHANNEL) != null) return
    val ringtone = Uri.parse(ContentResolver.SCHEME_ANDROID_RESOURCE + "://" + context.packageName + "/" + R.raw.ringtone)
    manager.createNotificationChannel(NotificationChannel(CHANNEL, context.getString(R.string.voice_calls), NotificationManager.IMPORTANCE_HIGH).apply {
      setSound(ringtone, AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_NOTIFICATION_RINGTONE)
        .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION).build())
      enableVibration(true)
      vibrationPattern = longArrayOf(0, 600, 400, 600, 1200)
      lockscreenVisibility = Notification.VISIBILITY_PUBLIC
    })
  }

  /** Rings until answered, declined, [timeoutMs] elapses or [cancel]. */
  @JvmStatic
  fun show(context: Context, ring: String, caller: String, link: String?, decline: PendingIntent, timeoutMs: Long, label: String = context.getString(R.string.voice_incoming), waiting: Boolean = false, switchCall: PendingIntent? = null, teams: Boolean = false) {
    channel(context)
    val duration = durationMs(timeoutMs, teams)
    val answer = link?.let { withNonce(context, it, duration) }
    showing = ring
    val full = Intent(context, IncomingCallActivity::class.java)
      .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_NO_USER_ACTION)
      .putExtra(EXTRA_LABEL, label).putExtra(EXTRA_RING, ring).putExtra(EXTRA_CALLER, caller).putExtra(EXTRA_ANSWER, answer).putExtra(EXTRA_DECLINE, decline)
    val fullScreen = PendingIntent.getActivity(context, id(ring), full, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
    val accept = if (answer == null) null else PendingIntent.getActivity(
      context, id(ring) + 1,
      Intent(Intent.ACTION_VIEW, Uri.parse(answer)).setPackage(context.packageName).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
      PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
    )
    val icon = context.resources.getIdentifier("notification_icon", "drawable", context.packageName)
    val person = Person.Builder().setName(caller).setImportant(true).build()
    val notification = NotificationCompat.Builder(context, CHANNEL)
      .setSmallIcon(if (icon != 0) icon else android.R.drawable.sym_call_incoming)
      .setContentTitle(caller)
      .setContentText(label)
      .apply {
        if (!waiting) setFullScreenIntent(fullScreen, true)
        if (accept == null) addAction(android.R.drawable.ic_menu_close_clear_cancel, context.getString(R.string.voice_decline), decline)
        else setStyle(NotificationCompat.CallStyle.forIncomingCall(person, decline, accept))
        if (switchCall != null) addAction(android.R.drawable.sym_call_incoming, context.getString(R.string.voice_end_and_answer), switchCall)
      }
      .setCategory(NotificationCompat.CATEGORY_CALL)
      .setPriority(NotificationCompat.PRIORITY_MAX)
      .setVisibility(NotificationCompat.VISIBILITY_PUBLIC)
      .setOngoing(true)
      .setTimeoutAfter(duration)
      .build()
    // The sound repeats until the notification goes, like a phone call.
    notification.flags = notification.flags or Notification.FLAG_INSISTENT
    try {
      NotificationManagerCompat.from(context).notify(id(ring), notification)
    } catch (_: SecurityException) {
      // Notifications refused: the app rings it when opened.
    }
  }

  /** The ring ended elsewhere (answered on another device, cancelled, declined). */
  @JvmStatic
  fun cancel(context: Context, ring: String) {
    NotificationManagerCompat.from(context).cancel(id(ring))
    if (showing == ring) {
      showing = null
      screen?.get()?.finish()
      screen = null
    }
  }

  internal fun attach(activity: Activity) { screen = WeakReference(activity) }
}
