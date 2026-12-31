package com.eduzapa.zlauncher

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.util.Log

class BootReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action != Intent.ACTION_BOOT_COMPLETED) return
        Log.i(TAG, "BOOT_COMPLETED received")
        HomeAccessibilityService.onBootCompleted(context.applicationContext)
    }

    private companion object {
        const val TAG = "ZLauncher"
    }
}
