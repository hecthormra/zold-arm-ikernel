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

        // Guarda contra loops infinitos: o guest pode não fazer syscalls por
        // tempo demais e o loop nativo não pode ser interrompido daqui.
        private const val MAX_ITERATIONS = 20_000_000L
        private const val MAX_EXECUTION_MS = 120_000L

        /** Ouvinte da UI: (mensagem, runtimeAindaAtivo). Chamado da thread do guest. */
        @Volatile var listener: ((String, Boolean) -> Unit)? = null
    }

    private fun drainNative() {
        native.drainLog().forEach { report("[native] $it") }
    }

    private fun report(msg: String, running: Boolean = true) {
        listener?.invoke(msg, running)
    }

    private var isRunning = false
    @Volatile private var stopRequested = false
    private var guestThread: Thread? = null
    private val native = IkernelNative()

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        when (intent?.action) {
            ACTION_START -> startIkernel()
            ACTION_STOP -> stopIkernel()
        }
        return START_NOT_STICKY
    }

    private fun startIkernel() {
        // Não permitir execuções concorrentes: o wrapper JNI guarda um handle
        // único, e threads paralelas operariam no mesmo runtime.
        if (isRunning || guestThread?.isAlive == true) {
            Log.w(TAG, "Execução já ativa; ignorando novo start")
            return
        }

        Log.i(TAG, "Iniciando ikernel via JNI")
        isRunning = true
        stopRequested = false

        if (!native.createRuntime()) {
            Log.e(TAG, "Falha ao criar runtime nativo")
            report("ERRO: falha ao criar runtime nativo", false)
            isRunning = false
            return
        }

        // A execução do guest bloqueia a thread (trampoline nativo), então roda
        // em background para não travar o main thread (ANR) do Service.
        val thread = Thread({
            try {
                // Carregar o Mach-O ANTES de initRuntime: o patch svc->brk
                // precisa aplicar ao código já carregado na memória do guest.
                // Usa apenas mem_guest.bin (guest de memória: mmap/mprotect/
                // munmap/brk); não existe fallback para outro asset.
                val machoData = try {
                    loadMachoFromAssets("mem_guest.bin")
                } catch (e: Throwable) {
                    Log.e(TAG, "mem_guest.bin não encontrado; sem fallback", e)
                    report("ERRO: mem_guest.bin não encontrado nos assets")
                    return@Thread
                }
                Log.i(TAG, "Mach-O carregado: ${machoData.size} bytes")

                val entry = native.loadMachO(machoData)
                if (entry == 0L) {
                    val why = native.lastError()
                    Log.e(TAG, "Falha ao carregar Mach-O na memória do guest: $why")
                    drainNative()
                    report("ERRO ao carregar Mach-O: $why")
                    return@Thread
                }
                Log.i(TAG, "Entry point: 0x${entry.toString(16)}")
                report("Mach-O carregado, entry 0x${entry.toString(16)}")

                // Inicializar runtime (patch svc->brk no código carregado + handler de sinal)
                val initResult = native.initRuntime()
                if (initResult != 0) {
                    Log.e(TAG, "Falha ao inicializar runtime: $initResult")
                    report("ERRO ao inicializar runtime: $initResult")
                    return@Thread
                }
                Log.i(TAG, "Runtime inicializado (sinais e patch ok)")

                // Configurar registradores guest (stack + entry point)
                val setupResult = native.setupGuest(entry, STACK_BASE, STACK_SIZE)
                if (setupResult != 0) {
                    Log.e(TAG, "Falha ao configurar guest: $setupResult")
                    report("ERRO ao configurar guest: $setupResult")
                    return@Thread
                }
                Log.i(TAG, "Guest configurado (stack: 0x${STACK_BASE.toString(16)}, pc: 0x${entry.toString(16)})")

                Log.i(TAG, "Iniciando execução do guest...")
                report("Executando guest…")
                val exitResult = runGuestLoop()
                drainNative()
                Log.i(TAG, "Execução do guest finalizada: resultado=$exitResult")
                val metrics = native.getLog()
                Log.i(TAG, "Métricas: $metrics")
                report(if (exitResult == 0) "Guest saiu normalmente ($metrics)"
                       else "Guest terminou com resultado $exitResult ($metrics)")
            } catch (e: Exception) {
                Log.e(TAG, "Falha ao executar Mach-O: ${e.message}", e)
                report("ERRO: ${e.message}")
            } finally {
                drainNative()
                native.destroyRuntime()
                isRunning = false
                guestThread = null
                Log.i(TAG, "Runtime destruído")
                report("Runtime encerrado", false)
            }
        }, "zold-guest")
        guestThread = thread
        thread.start()
    }

    /**
     * Executa uma iteração por vez, permitindo parada e limites de segurança.
     * @return 0 = guest saiu, -1 = erro/timeout, -2 = parada solicitada
     */
    private fun runGuestLoop(): Int {
        val start = System.currentTimeMillis()
        var iterations = 0L
        while (true) {
            if (stopRequested) {
                Log.i(TAG, "Parada solicitada pelo usuário")
                return -2
            }
            val iterResult = native.runGuestIteration()
            when (iterResult) {
                1 -> return 0 // guest exited (syscall exit)
                0 -> {
                    iterations++
                    if (iterations > MAX_ITERATIONS ||
                        System.currentTimeMillis() - start > MAX_EXECUTION_MS) {
                        Log.e(TAG, "Timeout: guest não saiu em $iterations iterações")
                        return -1
                    }
                }
                else -> {
                    Log.e(TAG, "Erro na iteração do guest: $iterResult")
                    return -1
                }
            }
        }
    }

    private fun stopIkernel() {
        Log.i(TAG, "Encerrando ikernel")
        stopRequested = true
        isRunning = false
        // Espera a thread terminar a iteração atual para destruir o runtime
        // com segurança (sem destroy concorrente no trampoline).
        guestThread?.let { t ->
            if (t.isAlive) {
                t.join(2000)
                if (t.isAlive) {
                    Log.w(TAG, "Thread do guest ainda ativa após 2s; deixando finalizar")
                }
            }
        }
        // O finally da thread destrui o runtime (e zerou o handle) se ela terminou.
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
        stopRequested = true
        // A thread de execução (se ainda ativa) destruirá o runtime em seu finally.
        // Não destruir aqui: o trampoline nativo pode estar na stack da thread.
    }
}