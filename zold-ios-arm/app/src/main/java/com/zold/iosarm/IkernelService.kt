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
    private val native = IkernelNative()

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val action = intent?.action
        when (action) {
            ACTION_START -> startIkernel()
            ACTION_STOP -> stopIkernel()
        }
        return START_NOT_STICKY
    }

    private fun startIkernel() {
        Log.i(TAG, "Iniciando ikernel via JNI")
        
        if (!native.createRuntime()) {
            Log.e(TAG, "Falha ao criar runtime nativo")
            return
        }
        
        // Inicializar runtime (patch syscalls, signal handler)
        val initResult = native.initRuntime()
        if (initResult != 0) {
            Log.e(TAG, "Falha ao inicializar runtime: $initResult")
            native.destroyRuntime()
            return
        }
        
        isRunning = true
        Log.i(TAG, "Ikernel iniciado com sucesso")
        
        // TODO: Carregar Mach-O e executar
        // Exemplo futuro:
        // val machoData = loadMachoFromAssets("test.bin")
        // val entry = native.loadMachO(machoData)
        // if (entry != 0) {
        //     native.setupGuest(entry, STACK_BASE, STACK_SIZE)
        //     val exitCode = native.runUntilExit()
        //     Log.i(TAG, "Guest exited with code: $exitCode")
        // }
    }

    private fun stopIkernel() {
        Log.i(TAG, "Encerrando ikernel")
        native.destroyRuntime()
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
