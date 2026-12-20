// SPDX-License-Identifier: GPL-3.0-or-later

package com.zold.iosarm

import android.util.Log

/**
 * JNI bindings para zold-arm-ikernel nativo.
 * Correspondem às funções em zold-arm-ikernel/src/jni/lib.rs
 */
class IkernelNative {

    companion object {
        private const val TAG = "IkernelNative"
        private var sLoaded = false

        @JvmStatic
        fun load(): Boolean {
            if (sLoaded) return true
            return try {
                System.loadLibrary("zold_arm_ikernel")
                sLoaded = true
                Log.i(TAG, "Biblioteca nativa zold_arm_ikernel carregada")
                true
            } catch (e: UnsatisfiedLinkError) {
                Log.e(TAG, "Falha ao carregar biblioteca nativa: ${e.message}")
                false
            }
        }

        @JvmStatic
        fun isLoaded(): Boolean = sLoaded
    }

    // Handle nativo do runtime (opaco)
    private var nativeHandle: Long = 0

    // Native methods
    @Suppress("UNUSED_PARAMETER")
    external fun nativeCreateRuntime(): Long

    @Suppress("UNUSED_PARAMETER")
    external fun nativeDestroyRuntime(handle: Long)

    @Suppress("UNUSED_PARAMETER")
    external fun nativeLoadMachO(handle: Long, machoData: ByteArray): Long

    @Suppress("UNUSED_PARAMETER")
    external fun nativeSetupGuest(handle: Long, entry: Long, stackBase: Long, stackSize: Long): Int

    @Suppress("UNUSED_PARAMETER")
    external fun nativeInitRuntime(handle: Long): Int

    @Suppress("UNUSED_PARAMETER")
    external fun nativeRunGuestIteration(handle: Long): Int

    @Suppress("UNUSED_PARAMETER")
    external fun nativeGetLog(handle: Long): String

    external fun nativeGetLastError(): String

    external fun nativeDrainLog(): String

    /** Linhas de diagnóstico acumuladas pelo lado nativo (e limpa o buffer). */
    fun drainLog(): List<String> {
        if (!sLoaded) return emptyList()
        val t = nativeDrainLog()
        return if (t.isEmpty()) emptyList() else t.split('\n')
    }

    /** Último erro registrado pelo lado nativo (vazio se nenhum). */
    fun lastError(): String = nativeGetLastError()

    /**
     * Cria o runtime nativo.
     */
    fun createRuntime(): Boolean {
        if (!IkernelNative.load()) return false
        nativeHandle = nativeCreateRuntime()
        return nativeHandle != 0L
    }

    /**
     * Destroi o runtime nativo.
     */
    fun destroyRuntime() {
        if (nativeHandle != 0L) {
            nativeDestroyRuntime(nativeHandle)
            nativeHandle = 0L
        }
    }

    /**
     * Carrega um binário Mach-O.
     * @return endereço do entry point ou 0 em erro
     */
    fun loadMachO(machoData: ByteArray): Long {
        return nativeLoadMachO(nativeHandle, machoData)
    }

    /**
     * Configura guest para execução.
     * @return 0 = sucesso, -1 = erro
     */
    fun setupGuest(entry: Long, stackBase: Long, stackSize: Long): Int {
        return nativeSetupGuest(nativeHandle, entry, stackBase, stackSize)
    }

    /**
     * Inicializa runtime (patch syscalls, signal handler).
     * @return 0 = sucesso, <0 = erro
     */
    fun initRuntime(): Int {
        return nativeInitRuntime(nativeHandle)
    }

    /**
     * Executa uma iteração do loop guest.
     * @return 0 = syscall tratada, 1 = guest exited, -1 = erro
     */
    fun runGuestIteration(): Int {
        return nativeRunGuestIteration(nativeHandle)
    }

    /**
     * Obtém log de métricas do runtime.
     */
    fun getLog(): String {
        return nativeGetLog(nativeHandle)
    }

    /**
     * Executa loop completo até guest sair.
     * @return código de saída do guest ou -1 em erro
     */
    fun runUntilExit(): Int {
        var result = 0
        while (true) {
            val iterResult = runGuestIteration()
            when (iterResult) {
                1 -> { // guest exited
                    return 0 // sucesso, exit code seria obtido dos registradores
                }
                0 -> { // syscall tratada, continua
                    result = 0
                }
                else -> { // erro
                    return -1
                }
            }
        }
    }
}