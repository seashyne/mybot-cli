package ai.mybot.android.ui.chat

import ai.mybot.android.net.Block
import ai.mybot.android.net.Message
import ai.mybot.android.net.WireJson

sealed interface Row {
    data class User(val text: String) : Row
    data class Assistant(val text: String) : Row
    data class Thinking(val text: String) : Row
    data class Tool(val card: ToolCard) : Row
}

/** Rebuilds the transcript from the server's message list. */
fun historyRows(messages: List<Message>): List<Row> {
    val rows = mutableListOf<Row>()
    val toolIndex = mutableMapOf<String, Int>()
    for (message in messages) {
        when (message.role) {
            "user" -> {
                val text = WireJson.text(message)
                if (text.isNotBlank()) rows += Row.User(text)
            }
            "assistant" -> for (block in WireJson.blocks(message)) {
                when (block) {
                    is Block.Text -> if (block.text.isNotBlank()) rows += Row.Assistant(block.text)
                    is Block.Thinking ->
                        if (block.text.isNotBlank()) rows += Row.Thinking(block.text)
                    is Block.ToolCall -> {
                        rows += Row.Tool(ToolCard(id = block.id, name = block.name, status = ToolStatus.DONE))
                        toolIndex[block.id] = rows.lastIndex
                    }
                }
            }
            "tool_results" -> for (result in message.results) {
                val index = toolIndex[result.toolCallId] ?: continue
                val row = rows[index] as? Row.Tool ?: continue
                rows[index] = Row.Tool(
                    row.card.copy(
                        status = if (result.isError) ToolStatus.ERROR else ToolStatus.DONE,
                        content = result.content,
                    ),
                )
            }
        }
    }
    return rows
}

fun liveRows(live: LiveTurn?): List<Row> {
    if (live == null) return emptyList()
    val rows = mutableListOf<Row>()
    if (live.thinking.isNotBlank()) rows += Row.Thinking(live.thinking)
    live.tools.forEach { rows += Row.Tool(it) }
    if (live.text.isNotBlank()) rows += Row.Assistant(live.text)
    return rows
}
