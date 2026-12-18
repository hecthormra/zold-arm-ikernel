// SPDX-License-Identifier: GPL-3.0-or-later

package com.zold.iosarm

import android.app.Service
import android.content.Intent
import android.os.IBinder
import android.util.Log
import java.io.InputStream

class IkernelService : Service() {

    companion object {
        const val ACTION_START = "com.zold.iosarm.action.START"
        const val ACTION_STOP = "com.zold.iosarm.action.STOP"
        private const val TAG = "IkernelService"

        // Stack do guest (dentro do espaço de endereçamento iOS ARM64: 0x100000000 - 0x200000000)
        const val STACK_BASE: Long = 0x1FFF00000L  // ~16MB abaixo do topo de 4GB
        const val STACK_SIZE: Long = 1024 * 1024   // 1MB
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

        // Carregar Mach-O de teste dos assets
        try {
            val machoData = loadMachoFromAssets("test_guest.bin")
            Log.i(TAG, "Mach-O carregado: ${machoData.size} bytes")

            val entry = native.loadMachO(machoData)
            if (entry == 0L) {
                Log.e(TAG, "Falha ao carregar Mach-O na memória do guest")
                return
            }
            Log.i(TAG, "Entry point: 0x${entry.toString(16)}")

            // Configurar registradores guest (stack + entry point)
            val setupResult = native.setupGuest(entry, STACK_BASE, STACK_SIZE)
            if (setupResult != 0) {
                Log.e(TAG, "Falha ao configurar guest: $setupResult")
                return
            }
            Log.i(TAG, "Guest configurado (stack: 0x${STACK_BASE.toString(16)}, pc: 0x${entry.toString(16)})")

            // Executar loop guest até sair
            Log.i(TAG, "Iniciando execução do guest...")
            val exitResult = native.runUntilExit()
            when (exitResult) {
                0 -> Log.i(TAG, "Guest executado com sucesso")
                -1 -> Log.e(TAG, "Erro durante execução do guest")
                else -> Log.w(TAG, "Resultado inesperado: $exitResult")
            }
        } catch (e: Exception) {
            Log.e(TAG, "Falha ao executar Mach-O: ${e.message}", e)
        }
    }

    private fun stopIkernel() {
        Log.i(TAG, "Encerrando ikernel")
        native.destroyRuntime()
        isRunning = false
    }

    /**
     * Carrega um arquivo binário da pasta assets.
     */
    private fun loadMachoFromAssets(fileName: String): ByteArray {
        val input: InputStream? = assets.open(fileName)
        return input?.buffered()?.readBytes() ?: throw RuntimeException("Falha ao ler assets/$fileName")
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