// SPDX-License-Identifier: GPL-3.0-or-later

package com.zold.iosarm

import android.app.Service
import android.content.Intent
import android.os.IBinder
import android.util.Log

class IkernelService : Service() {

    companion object {
        const val ACTION_START = "com.zold.iosarm.action.START"
        const val ACTION_STOP = "com.zold.iosarm.action.STOP"
        private const val TAG = "IkernelService"
    }

    private var isRunning = false

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val action = intent?.action
        when (action) {
            ACTION_START -> startIkernel()
            ACTION_STOP -> stopIkernel()
        }
        return START_NOT_STICKY
    }

    private fun startIkernel() {
        Log.i(TAG, "Iniciando ikernel (protótipo)")
        isRunning = true
        // Aqui será integrada a chamada ao binário nativo ikernel via JNI
    }

    private fun stopIkernel() {
        Log.i(TAG, "Encerrando ikernel (protótipo)")
        isRunning = false
    }

    override fun onBind(intent: Intent?): IBinder? {
        return null
    }

    override fun onDestroy() {
        super.onDestroy()
        if (isRunning) {
            stopIkernel()
        }
    }
}
