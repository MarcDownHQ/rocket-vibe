package com.rocketvibe.background

import android.annotation.SuppressLint
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.PowerManager
import android.provider.Settings
import expo.modules.kotlin.exception.Exceptions
import expo.modules.kotlin.modules.Module
import expo.modules.kotlin.modules.ModuleDefinition

class BackgroundModule : Module() {
  private val context: Context
    get() = appContext.reactContext?.applicationContext ?: throw Exceptions.ReactContextLost()
  private val changed: () -> Unit = { sendEvent("changed") }
  private val check: () -> Unit = { sendEvent("check") }

  override fun definition() = ModuleDefinition {
    Name("RocketVibeBackground")
    Events("check", "changed")
    OnCreate {
      BackgroundAccounts.onChange = changed
      BackgroundService.onCheck = check
    }
    OnDestroy {
      if (BackgroundAccounts.onChange === changed) BackgroundAccounts.onChange = null
      if (BackgroundService.onCheck === check) BackgroundService.onCheck = null
    }
    Function("accounts") { BackgroundAccounts.chosen(context).toList() }
    AsyncFunction("set") { account: String, on: Boolean -> BackgroundAccounts.set(context, account, on) }
    Function("stayAwake") { BackgroundService.stayAwake(context) }
    Function("unrestricted") {
      context.getSystemService(PowerManager::class.java).isIgnoringBatteryOptimizations(context.packageName)
    }
    Function("askUnrestricted") { askUnrestricted() }
  }

  @SuppressLint("BatteryLife")
  private fun askUnrestricted() {
    val ask = Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, Uri.parse("package:${context.packageName}"))
    context.startActivity(ask.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
  }
}
