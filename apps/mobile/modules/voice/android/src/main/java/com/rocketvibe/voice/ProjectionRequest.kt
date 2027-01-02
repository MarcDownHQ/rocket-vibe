package com.rocketvibe.voice

internal class ProjectionRequest(private var reply: ((Boolean) -> Unit)?) {
  var active = true; private set

  fun accept(start: () -> Unit) {
    if (!active) return
    val answer = reply ?: return
    reply = null
    start()
    answer(active)
  }

  fun cancel() {
    active = false
    val answer = reply
    reply = null
    answer?.invoke(false)
  }
}
