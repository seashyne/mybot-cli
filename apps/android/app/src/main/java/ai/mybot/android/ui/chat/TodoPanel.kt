package ai.mybot.android.ui.chat

import ai.mybot.android.net.TodoItem
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.dp

@Composable
fun TodoPanel(todos: List<TodoItem>, modifier: Modifier = Modifier) {
    if (todos.isEmpty()) return
    val open = todos.count { it.status != "completed" }
    Column(modifier = modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 6.dp)) {
        Text(
            text = "todos · $open open · ${todos.size} total",
            style = MaterialTheme.typography.labelMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        todos.take(6).forEach { todo ->
            Row(modifier = Modifier.fillMaxWidth().padding(vertical = 1.dp)) {
                Text(
                    text = when (todo.status) {
                        "completed" -> "x"
                        "in_progress" -> "~"
                        else -> " "
                    },
                    style = MaterialTheme.typography.bodySmall,
                    modifier = Modifier.padding(end = 6.dp),
                )
                Text(
                    text = todo.content,
                    style = MaterialTheme.typography.bodySmall,
                    fontWeight = if (todo.status == "in_progress") FontWeight.Bold else null,
                    textDecoration = if (todo.status == "completed") {
                        TextDecoration.LineThrough
                    } else {
                        null
                    },
                    modifier = Modifier.weight(1f),
                )
                Text(
                    text = todo.priority,
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
        if (todos.size > 6) {
            Text(
                text = "+${todos.size - 6} more",
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}
