package com.eduzapa.zlauncher

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInstaller
import android.os.Build
import android.util.Log

class UpdateInstallReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action != ACTION_INSTALL_STATUS) return
        val status = intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)
        val message = intent.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE)
        val confirmIntent = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            intent.getParcelableExtra(Intent.EXTRA_INTENT, Intent::class.java)
        } else {
            @Suppress("DEPRECATION")
            intent.getParcelableExtra(Intent.EXTRA_INTENT)
        }

        val callback = listener
        if (callback != null) {
            callback(status, message, confirmIntent)
        } else if (status == PackageInstaller.STATUS_PENDING_USER_ACTION && confirmIntent != null) {
            confirmIntent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            runCatching {
                context.startActivity(confirmIntent)
            }.onFailure {
                Log.w(TAG, "Failed to launch installer confirmation intent", it)
            }
        }
    }

    companion object {
        private const val TAG = "ZLauncher"
        const val ACTION_INSTALL_STATUS = "com.eduzapa.zlauncher.ACTION_INSTALL_STATUS"

        @Volatile
        var listener: ((status: Int, message: String?, confirmIntent: Intent?) -> Unit)? = null
    }
}
