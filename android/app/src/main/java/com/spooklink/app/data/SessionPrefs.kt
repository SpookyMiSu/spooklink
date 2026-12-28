package com.spooklink.app.data

import android.content.Context
import android.content.SharedPreferences
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow

object SessionPrefs {
    private var prefs: SharedPreferences? = null

    private val _pinned = MutableStateFlow<Set<String>>(emptySet())
    val pinned: StateFlow<Set<String>> = _pinned

    private val _notifyOnlyPinned = MutableStateFlow(false)
    val notifyOnlyPinned: StateFlow<Boolean> = _notifyOnlyPinned

    fun init(context: Context) {
        if (prefs != null) {
            return
        }
        val store = context.applicationContext.getSharedPreferences(NAME, Context.MODE_PRIVATE)
        prefs = store
        _pinned.value = store.getStringSet(KEY_PINNED, emptySet()).orEmpty().toSet()
        _notifyOnlyPinned.value = store.getBoolean(KEY_ONLY_PINNED, false)
    }

    fun togglePin(sessionId: String) {
        val next = _pinned.value.toMutableSet()
        if (!next.add(sessionId)) {
            next.remove(sessionId)
        }
        _pinned.value = next
        prefs?.edit()?.putStringSet(KEY_PINNED, next)?.apply()
    }

    fun setNotifyOnlyPinned(value: Boolean) {
        _notifyOnlyPinned.value = value
        prefs?.edit()?.putBoolean(KEY_ONLY_PINNED, value)?.apply()
    }

    fun shouldNotify(sessionId: String): Boolean {
        if (!_notifyOnlyPinned.value) {
            return true
        }
        return _pinned.value.contains(sessionId)
    }

    private const val NAME = "spooklink_sessions"
    private const val KEY_PINNED = "pinned"
    private const val KEY_ONLY_PINNED = "notify_only_pinned"
}
