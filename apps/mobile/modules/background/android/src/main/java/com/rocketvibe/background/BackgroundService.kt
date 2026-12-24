package com.rocketvibe.background

import android.app.AlarmManager
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.net.ConnectivityManager
import android.net.Network
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.PowerManager
import android.os.SystemClock
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import com.facebook.react.ReactApplication
import com.facebook.react.bridge.Arguments
import com.facebook.react.bridge.ReactContext
import com.facebook.react.jstasks.HeadlessJsTaskConfig
import com.facebook.react.jstasks.HeadlessJsTaskContext
import java.lang.ref.WeakReference

/** Keeps the chosen accounts connected with the app closed: their servers send
 * this app no push. The connections themselves are the app's own JavaScript
 * (`ui/backgroundTask.ts`), run as a headless task without
 * `HeadlessJsTaskService`, whose wake lock would last as long as the task. */
class BackgroundService : Service() {
  private val main = Handler(Looper.getMainLooper())
  private var running = WeakReference<ReactContext>(null)
  private var tries = 0
  private val retry = object : Runnable {
    override fun run() {
      val host = (application as ReactApplication).reactHost ?: return
      if (!start(host.currentReactContext) && --tries > 0) main.postDelayed(this, START_RETRY_MS)
    }
  }
  private var firstNetwork = true
  private val network = object : ConnectivityManager.NetworkCallback() {
    override fun onAvailable(network: Network) {
      if (firstNetwork) firstNetwork = false else check()
    }
  }

  override fun onBind(intent: Intent?): IBinder? = null

  override fun onCreate() {
    super.onCreate()
    getSystemService(ConnectivityManager::class.java).registerDefaultNetworkCallback(network)
  }

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    ServiceCompat.startForeground(this, NOTIFICATION_ID, notification(), type())
    if (intent?.action == ACTION_STOP) BackgroundAccounts.clear(this)
    if (BackgroundAccounts.chosen(this).isEmpty()) {
      ServiceCompat.stopForeground(this, ServiceCompat.STOP_FOREGROUND_REMOVE)
      stopSelf()
      return START_NOT_STICKY
    }
    if (intent?.action == ACTION_CHECK) check()
    connect()
    scheduleCheck()
    return START_STICKY
  }

  override fun onDestroy() {
    getSystemService(ConnectivityManager::class.java).unregisterNetworkCallback(network)
    getSystemService(AlarmManager::class.java).cancel(checkIntent())
    main.removeCallbacks(retry)
    super.onDestroy()
  }

  private fun check() {
    stayAwake(this)
    onCheck?.invoke()
  }

  private fun connect() {
    main.removeCallbacks(retry)
    val host = (application as ReactApplication).reactHost ?: return
    if (start(host.currentReactContext)) return
    stayAwake(this)
    host.start()
    tries = START_TRIES
    main.postDelayed(retry, START_RETRY_MS)
  }

  /** False while the activity is still loading the JavaScript: a task started then is dropped. */
  private fun start(context: ReactContext?): Boolean {
    if (context?.hasActiveReactInstance() != true) return false
    if (running.get() === context) return true
    running = WeakReference(context)
    HeadlessJsTaskContext.getInstance(context)
      .startTask(HeadlessJsTaskConfig(TASK, Arguments.createMap(), 0, true))
    return true
  }

  /** The system freezes timers while the phone sleeps: an alarm finds the connections that died meanwhile. */
  private fun scheduleCheck() {
    getSystemService(AlarmManager::class.java).setAndAllowWhileIdle(
      AlarmManager.ELAPSED_REALTIME_WAKEUP, SystemClock.elapsedRealtime() + CHECK_MS, checkIntent())
  }

  private fun checkIntent(): PendingIntent = command(ACTION_CHECK, 2)

  private fun command(action: String, request: Int): PendingIntent {
    val intent = Intent(this, BackgroundService::class.java).setAction(action)
    val flags = PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
    return if (Build.VERSION.SDK_INT >= 26) PendingIntent.getForegroundService(this, request, intent, flags)
    else PendingIntent.getService(this, request, intent, flags)
  }

  private fun type(): Int =
    if (Build.VERSION.SDK_INT >= 34) ServiceInfo.FOREGROUND_SERVICE_TYPE_REMOTE_MESSAGING else 0

  private fun notification(): Notification {
    if (Build.VERSION.SDK_INT >= 26) {
      getSystemService(NotificationManager::class.java).createNotificationChannel(
        NotificationChannel(CHANNEL, getString(R.string.rv_background_channel), NotificationManager.IMPORTANCE_LOW))
    }
    val open = packageManager.getLaunchIntentForPackage(packageName)?.let {
      PendingIntent.getActivity(this, 0, it, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
    }
    val icon = resources.getIdentifier("notification_icon", "drawable", packageName)
    return NotificationCompat.Builder(this, CHANNEL)
      .setSmallIcon(if (icon != 0) icon else android.R.drawable.stat_notify_sync)
      .setContentTitle(getString(R.string.rv_background_title))
      .setContentText(getString(R.string.rv_background_text))
      .setOngoing(true)
      .setSilent(true)
      .setContentIntent(open)
      .addAction(0, getString(R.string.rv_background_stop), command(ACTION_STOP, 1))
      .build()
  }

  companion object {
    private const val CHANNEL = "background_connection"
    private const val NOTIFICATION_ID = 0x5256
    private const val TASK = "RocketVibeBackground"
    private const val ACTION_STOP = "com.rocketvibe.background.STOP"
    private const val ACTION_CHECK = "com.rocketvibe.background.CHECK"
    private const val CHECK_MS = 15 * 60 * 1000L
    private const val AWAKE_MS = 20_000L
    private const val START_RETRY_MS = 250L
    private const val START_TRIES = 240

    @Volatile
    var onCheck: (() -> Unit)? = null

    fun update(context: Context) {
      val intent = Intent(context, BackgroundService::class.java)
      if (BackgroundAccounts.chosen(context).isEmpty()) context.stopService(intent)
      else ContextCompat.startForegroundService(context, intent)
    }

    fun stayAwake(context: Context) {
      context.getSystemService(PowerManager::class.java)
        .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "rocketvibe:background")
        .acquire(AWAKE_MS)
    }
  }
}

class BackgroundBootReceiver : BroadcastReceiver() {
  override fun onReceive(context: Context, intent: Intent) {
    if (intent.action != Intent.ACTION_BOOT_COMPLETED && intent.action != Intent.ACTION_MY_PACKAGE_REPLACED) return
    if (BackgroundAccounts.chosen(context).isNotEmpty()) runCatching { BackgroundService.update(context) }
  }
}
