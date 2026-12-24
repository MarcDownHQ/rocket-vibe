package com.rocketvibe.background

import android.content.Context

/** The accounts received with the app closed, kept across restarts. */
object BackgroundAccounts {
  private const val PREFERENCES = "rocketvibe.background"
  private const val KEY = "accounts"

  @Volatile
  var onChange: (() -> Unit)? = null

  private fun preferences(context: Context) = context.getSharedPreferences(PREFERENCES, Context.MODE_PRIVATE)

  fun chosen(context: Context): Set<String> = preferences(context).getStringSet(KEY, emptySet())!!.toSet()

  @Synchronized
  fun set(context: Context, account: String, on: Boolean) {
    save(context, if (on) chosen(context) + account else chosen(context) - account)
  }

  @Synchronized
  fun clear(context: Context) = save(context, emptySet())

  private fun save(context: Context, accounts: Set<String>) {
    preferences(context).edit().putStringSet(KEY, accounts).apply()
    BackgroundService.update(context)
    onChange?.invoke()
  }
}
