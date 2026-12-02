package ai.mybot.android.net

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable

/**
 * Events carried inside the turn SSE stream. The discriminator is the JSON
 * `type` field; `event: mybot` on the wire is not the type.
 */
@Serializable
sealed interface StreamEvent {
    @Serializable
    @SerialName("turn_start")
    data class TurnStart(val step: Int = 0) : StreamEvent

    @Serializable
    @SerialName("text_delta")
    data class TextDelta(val text: String) : StreamEvent

    @Serializable
    @SerialName("thinking_delta")
    data class ThinkingDelta(val text: String) : StreamEvent

    @Serializable
    @SerialName("tool_call")
    data class ToolCall(
        val id: String,
        val name: String,
        val summary: String = "",
        val diff: String? = null,
    ) : StreamEvent

    @Serializable
    @SerialName("tool_start")
    data class ToolStart(val id: String, val name: String = "") : StreamEvent

    @Serializable
    @SerialName("tool_end")
    data class ToolEnd(
        val id: String,
        val name: String = "",
        val content: String = "",
        @SerialName("isError") val isError: Boolean = false,
    ) : StreamEvent

    @Serializable
    @SerialName("usage")
    data class Usage(val input: Long = 0, val output: Long = 0) : StreamEvent

    @Serializable
    @SerialName("turn_end")
    data class TurnEnd(@SerialName("stopReason") val stopReason: String = "") : StreamEvent

    @Serializable
    @SerialName("model")
    data class Model(val model: String) : StreamEvent

    @Serializable
    @SerialName("retry")
    data class Retry(
        val attempt: Int = 0,
        @SerialName("maxRetries") val maxRetries: Int = 0,
        @SerialName("delayMs") val delayMs: Long = 0,
        val error: String = "",
    ) : StreamEvent

    @Serializable
    @SerialName("compact_start")
    data class CompactStart(val messages: Int = 0, val tokens: Long = 0) : StreamEvent

    @Serializable
    @SerialName("compact_end")
    data class CompactEnd(val status: String = "") : StreamEvent

    @Serializable
    @SerialName("done")
    data class Done(@SerialName("stopReason") val stopReason: String = "") : StreamEvent

    @Serializable
    @SerialName("todos")
    data class Todos(val todos: List<TodoItem> = emptyList()) : StreamEvent

    @Serializable
    @SerialName("error")
    data class StreamError(val message: String = "") : StreamEvent

    @Serializable
    @SerialName("failed")
    data class Failed(val message: String = "") : StreamEvent

    @Serializable
    @SerialName("approval")
    data class Approval(
        val id: String,
        val tool: String = "",
        val summary: String = "",
        val detail: String = "",
    ) : StreamEvent

    @Serializable
    @SerialName("team")
    data class Team(val team: kotlinx.serialization.json.JsonElement? = null) : StreamEvent
}

object EventJson {
    fun parse(data: String): StreamEvent? = runCatching {
        WireJson.json.decodeFromString<StreamEvent>(data)
    }.getOrNull()
}
