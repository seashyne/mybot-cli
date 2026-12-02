package ai.mybot.android.service

import ai.mybot.android.MybotApp
import ai.mybot.android.net.StreamEvent
import ai.mybot.android.ui.chat.TurnUiState
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.os.Build
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat

object TurnNotifications {
    const val TURN_CHANNEL = "turn"
    const val APPROVAL_CHANNEL = "approval"
    const val TURN_ID = 1001
    const val APPROVAL_ID = 1002

    fun ensureChannels(context: Context) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return
        val manager = context.getSystemService(NotificationManager::class.java) ?: return
        manager.createNotificationChannel(
            NotificationChannel(TURN_CHANNEL, "Running turns", NotificationManager.IMPORTANCE_LOW),
        )
        manager.createNotificationChannel(
            NotificationChannel(
                APPROVAL_CHANNEL,
                "Tool approvals",
                NotificationManager.IMPORTANCE_HIGH,
            ),
        )
    }

    fun ongoing(context: Context, text: String): Notification {
        ensureChannels(context)
        return NotificationCompat.Builder(context, TURN_CHANNEL)
            .setSmallIcon(android.R.drawable.stat_notify_sync)
            .setContentTitle("mybot")
            .setContentText(text)
            .setOngoing(true)
            .setSilent(true)
            .setContentIntent(openApp(context))
            .addAction(0, "Stop", stopIntent(context))
            .build()
    }

    fun updateOngoing(context: Context, state: TurnUiState) {
        if (!state.busy) return
        val text = when {
            state.approval != null -> "waiting for approval: ${state.approval.tool}"
            else -> "mybot is working…"
        }
        notify(context, TURN_ID, ongoing(context, text))
    }

    fun showApproval(context: Context, approval: StreamEvent.Approval) {
        ensureChannels(context)
        val notification = NotificationCompat.Builder(context, APPROVAL_CHANNEL)
            .setSmallIcon(android.R.drawable.stat_sys_warning)
            .setContentTitle("Allow ${approval.tool}?")
            .setContentText(approval.summary.ifBlank { approval.detail.take(120) })
            .setStyle(NotificationCompat.BigTextStyle().bigText(approval.detail))
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .setAutoCancel(true)
            .addAction(0, "Deny", decision(context, approval.id, "deny"))
            .addAction(0, "Allow once", decision(context, approval.id, "allow_once"))
            .addAction(0, "Always", decision(context, approval.id, "allow_always"))
            .build()
        notify(context, APPROVAL_ID, notification)
    }

    fun cancelApproval(context: Context) {
        NotificationManagerCompat.from(context).cancel(APPROVAL_ID)
    }

    private fun decision(context: Context, id: String, decision: String): PendingIntent {
        val intent = Intent(context, ApprovalReceiver::class.java)
            .putExtra(ApprovalReceiver.EXTRA_ID, id)
            .putExtra(ApprovalReceiver.EXTRA_DECISION, decision)
        return PendingIntent.getBroadcast(
            context,
            (id + decision).hashCode(),
            intent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
    }

    private fun stopIntent(context: Context): PendingIntent {
        val intent = Intent(context, TurnService::class.java).setAction(TurnService.ACTION_STOP)
        return PendingIntent.getService(
            context,
            2,
            intent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
    }

    private fun openApp(context: Context): PendingIntent {
        val intent = context.packageManager.getLaunchIntentForPackage(context.packageName)
        return PendingIntent.getActivity(
            context,
            1,
            intent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
    }

    private fun notify(context: Context, id: Int, notification: Notification) {
        runCatching { NotificationManagerCompat.from(context).notify(id, notification) }
    }
}

class ApprovalReceiver : android.content.BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val id = intent.getStringExtra(EXTRA_ID) ?: return
        val decision = intent.getStringExtra(EXTRA_DECISION) ?: return
        val container = (context.applicationContext as MybotApp).container
        container.turns.answerApproval(id, decision)
        TurnNotifications.cancelApproval(context)
    }

    companion object {
        const val EXTRA_ID = "approval_id"
        const val EXTRA_DECISION = "decision"
    }
}
