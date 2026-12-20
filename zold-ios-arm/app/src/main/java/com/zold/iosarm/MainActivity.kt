// SPDX-License-Identifier: GPL-3.0-or-later

package com.zold.iosarm

import android.content.Intent
import android.os.Bundle
import android.view.View
import android.widget.Button
import android.widget.TextView
import androidx.appcompat.app.AppCompatActivity
import androidx.recyclerview.widget.LinearLayoutManager
import androidx.recyclerview.widget.RecyclerView

class MainActivity : AppCompatActivity() {

    private lateinit var runtimeStatus: TextView
    private lateinit var btnStart: Button
    private lateinit var btnStop: Button
    private lateinit var btnRestart: Button
    private lateinit var btnClearLogs: Button
    private lateinit var recyclerLogs: RecyclerView
    private lateinit var recyclerApps: RecyclerView
    private lateinit var gpuStatus: TextView

    private val logAdapter = LogAdapter()
    private val appAdapter = AppAdapter()

    private var isRuntimeRunning = false

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContentView(R.layout.activity_main)

        runtimeStatus = findViewById(R.id.runtime_status)
        btnStart = findViewById(R.id.btn_start)
        btnStop = findViewById(R.id.btn_stop)
        btnRestart = findViewById(R.id.btn_restart)
        btnClearLogs = findViewById(R.id.btn_clear_logs)
        recyclerLogs = findViewById(R.id.recycler_logs)
        recyclerApps = findViewById(R.id.recycler_apps)
        gpuStatus = findViewById(R.id.gpu_status)

        recyclerLogs.layoutManager = LinearLayoutManager(this)
        recyclerLogs.adapter = logAdapter
        logAdapter.registerAdapterDataObserver(object : RecyclerView.AdapterDataObserver() {
            override fun onItemRangeInserted(positionStart: Int, itemCount: Int) {
                recyclerLogs.scrollToPosition(0) // mostra sempre o log mais novo (fica no topo)
            }
        })

        recyclerApps.layoutManager = LinearLayoutManager(this)
        recyclerApps.adapter = appAdapter

        // Dados iniciais de exemplo
        logAdapter.addLog("Sistema ZOLD iOS ARM inicializado")
        logAdapter.addLog("Aguardando ação do usuário…")

        appAdapter.addApp(CompatibleApp("SpringBoard", "com.apple.springboard", false))
        appAdapter.addApp(CompatibleApp("Ajustes", "com.apple.preferences", false))
        appAdapter.addApp(CompatibleApp("Safari", "com.apple.mobilesafari", false))

        updateGpuStatus()

        btnStart.setOnClickListener { startRuntime() }
        btnStop.setOnClickListener { stopRuntime() }
        btnRestart.setOnClickListener { restartRuntime() }
        btnClearLogs.setOnClickListener { logAdapter.clearLogs() }
    }

    private fun startRuntime() {
        isRuntimeRunning = true
        updateUiState()
        logAdapter.addLog("Iniciando runtime ikernel…")

        val intent = Intent(this, IkernelService::class.java).apply {
            action = IkernelService.ACTION_START
        }
        startService(intent)

        // O resultado real chega do IkernelService pelo listener (onResume).
        logAdapter.addLog("Runtime iniciado em background; aguardando resultado…")

        runtimeStatus.text = getString(R.string.runtime_running)
        runtimeStatus.setTextColor(resources.getColor(R.color.colorSuccess, theme))
    }

    private fun stopRuntime() {
        isRuntimeRunning = false
        updateUiState()
        logAdapter.addLog("Encerrando runtime ikernel…")

        val intent = Intent(this, IkernelService::class.java).apply {
            action = IkernelService.ACTION_STOP
        }
        startService(intent)

        logAdapter.addLog("Runtime encerrado")
        runtimeStatus.text = getString(R.string.runtime_stopped)
        runtimeStatus.setTextColor(resources.getColor(R.color.colorTextPrimary, theme))
    }

    private fun restartRuntime() {
        stopRuntime()
        logAdapter.addLog("Reiniciando runtime…")
        startRuntime()
    }

    override fun onResume() {
        super.onResume()
        IkernelService.listener = { msg, running ->
            runOnUiThread {
                logAdapter.addLog(msg)
                if (!running) {
                    isRuntimeRunning = false
                    updateUiState()
                    runtimeStatus.text = getString(R.string.runtime_stopped)
                    runtimeStatus.setTextColor(resources.getColor(R.color.colorTextPrimary, theme))
                }
            }
        }
    }

    override fun onPause() {
        IkernelService.listener = null
        super.onPause()
    }

    private fun updateUiState() {
        btnStart.isEnabled = !isRuntimeRunning
        btnStop.isEnabled = isRuntimeRunning
        btnRestart.isEnabled = isRuntimeRunning
    }

    private fun updateGpuStatus() {
        // Protótipo: sem detecção real de GPU ainda
        gpuStatus.text = getString(R.string.gpu_cpu)
        gpuStatus.setTextColor(resources.getColor(R.color.colorWarning, theme))
    }
}
