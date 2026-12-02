package ai.mybot.android.ui.chat

import ai.mybot.android.net.StreamEvent
import ai.mybot.android.util.DiffParser
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp

@Composable
fun ApprovalCard(
    approval: StreamEvent.Approval,
    onDecision: (String) -> Unit,
    modifier: Modifier = Modifier,
) {
    Column(
        modifier = modifier
            .fillMaxWidth()
            .padding(horizontal = 12.dp, vertical = 6.dp)
            .padding(8.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Text("Allow ${approval.tool}?", style = MaterialTheme.typography.titleSmall)
        if (approval.summary.isNotBlank()) {
            Text(approval.summary, style = MaterialTheme.typography.bodySmall)
        }
        if (approval.detail.isNotBlank()) {
            if (DiffParser.looksLikeDiff(approval.detail)) {
                DiffView(approval.detail)
            } else {
                Text(
                    text = approval.detail,
                    style = MaterialTheme.typography.bodySmall.copy(
                        fontFamily = androidx.compose.ui.text.font.FontFamily.Monospace,
                    ),
                )
            }
        }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            OutlinedButton(onClick = { onDecision("deny") }) { Text("Deny") }
            TextButton(onClick = { onDecision("allow_once") }) { Text("Once") }
            Button(onClick = { onDecision("allow_always") }) { Text("Always") }
        }
    }
}
