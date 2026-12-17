// SPDX-License-Identifier: GPL-3.0-or-later

package com.zold.iosarm

import android.view.LayoutInflater
import android.view.View
import android.view.ViewGroup
import android.widget.ImageView
import android.widget.TextView
import androidx.recyclerview.widget.RecyclerView

class AppAdapter : RecyclerView.Adapter<AppAdapter.AppViewHolder>() {

    private val apps = mutableListOf<CompatibleApp>()

    fun addApp(app: CompatibleApp) {
        apps.add(app)
        notifyItemInserted(apps.size - 1)
    }

    override fun onCreateViewHolder(parent: ViewGroup, viewType: Int): AppViewHolder {
        val view = LayoutInflater.from(parent.context)
            .inflate(R.layout.item_app, parent, false)
        return AppViewHolder(view)
    }

    override fun onBindViewHolder(holder: AppViewHolder, position: Int) {
        val app = apps[position]
        holder.appName.text = app.name
        holder.appBundleId.text = app.bundleId
        holder.appStatus.text = if (app.installed) "Instalado" else "Não instalado"
        holder.appStatus.setTextColor(
            if (app.installed)
                holder.itemView.context.resources.getColor(R.color.colorSuccess, holder.itemView.context.theme)
            else
                holder.itemView.context.resources.getColor(R.color.colorWarning, holder.itemView.context.theme)
        )
    }

    override fun getItemCount(): Int = apps.size

    class AppViewHolder(itemView: View) : RecyclerView.ViewHolder(itemView) {
        val appIcon: ImageView = itemView.findViewById(R.id.app_icon)
        val appName: TextView = itemView.findViewById(R.id.app_name)
        val appBundleId: TextView = itemView.findViewById(R.id.app_bundle_id)
        val appStatus: TextView = itemView.findViewById(R.id.app_status)
    }
}
