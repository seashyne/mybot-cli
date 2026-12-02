package ai.mybot.android.ui.chat

import ai.mybot.android.util.DiffKind
import ai.mybot.android.util.DiffParser
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp

private val addTint = Color(0x1F3DDC97)
private val delTint = Color(0x1FFF6B6B)

@Composable
fun DiffView(diff: String, modifier: Modifier = Modifier) {
    val lines = remember(diff) { DiffParser.parse(diff) }
    Column(modifier = modifier.fillMaxWidth()) {
        for (line in lines) {
            val tint = when (line.kind) {
                DiffKind.ADD -> addTint
                DiffKind.DEL -> delTint
                else -> Color.Transparent
            }
            Text(
                text = line.text,
                style = MaterialTheme.typography.bodySmall.copy(fontFamily = FontFamily.Monospace),
                color = when (line.kind) {
                    DiffKind.HUNK -> MaterialTheme.colorScheme.primary
                    DiffKind.META -> MaterialTheme.colorScheme.onSurfaceVariant
                    else -> MaterialTheme.colorScheme.onSurface
                },
                modifier = Modifier
                    .fillMaxWidth()
                    .background(tint)
                    .padding(horizontal = 8.dp, vertical = 1.dp),
            )
        }
    }
}

@Composable
fun ToolCardView(card: ToolCard, modifier: Modifier = Modifier) {
    var expanded by remember { mutableStateOf(false) }
    val diff = card.diff
    val counts = remember(diff) { diff?.let { DiffParser.counts(DiffParser.parse(it)) } }
    Column(modifier = modifier.fillMaxWidth().padding(vertical = 4.dp)) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .background(MaterialTheme.colorScheme.surfaceVariant)
                .clickable { expanded = !expanded }
                .padding(horizontal = 10.dp, vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                text = card.name,
                style = MaterialTheme.typography.labelLarge,
                modifier = Modifier.weight(1f),
            )
            if (counts != null && (counts.first > 0 || counts.second > 0)) {
                Text(
                    text = "+${counts.first} −${counts.second}",
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(end = 8.dp),
                )
            }
            Text(
                text = card.status.name.lowercase(),
                style = MaterialTheme.typography.labelSmall,
                color = if (card.status == ToolStatus.ERROR) {
                    MaterialTheme.colorScheme.error
                } else {
                    MaterialTheme.colorScheme.onSurfaceVariant
                },
            )
        }
        if (card.summary.isNotBlank()) {
            Text(
                text = card.summary,
                style = MaterialTheme.typography.bodySmall,
                modifier = Modifier.padding(horizontal = 10.dp, vertical = 2.dp),
            )
        }
        if (expanded) {
            diff?.let { DiffView(it, Modifier.padding(top = 4.dp)) }
            if (card.content.isNotBlank()) {
                SelectionContainer {
                    Text(
                        text = card.content,
                        style = MaterialTheme.typography.bodySmall.copy(
                            fontFamily = FontFamily.Monospace,
                        ),
                        modifier = Modifier.padding(10.dp),
                    )
                }
            }
        }
    }
}
