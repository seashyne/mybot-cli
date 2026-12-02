package ai.mybot.android.net

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject

@Serializable
data class SessionHeader(
    val id: String,
    val cwd: String = "",
    val provider: String = "",
    val model: String = "",
    @SerialName("created_at") val createdAt: String = "",
)

@Serializable
data class ProviderModels(
    val name: String,
    val kind: String = "",
    val ready: Boolean = false,
    @SerialName("configured_model") val configuredModel: String = "",
    val models: List<String> = emptyList(),
)

@Serializable
data class ModelChoice(val provider: String, val model: String)

@Serializable
data class CreatedSession(val id: String, val provider: String = "", val model: String = "")

@Serializable
data class TodoItem(
    val content: String,
    val status: String = "pending",
    val priority: String = "",
)

@Serializable
data class ToolResult(
    @SerialName("tool_call_id") val toolCallId: String,
    @SerialName("tool_name") val toolName: String = "",
    val content: String = "",
    @SerialName("is_error") val isError: Boolean = false,
)

@Serializable
data class ImageAttachment(
    val name: String,
    @SerialName("media_type") val mediaType: String,
    @SerialName("data_base64") val dataBase64: String,
)

@Serializable
data class Message(
    val role: String,
    val content: JsonElement? = null,
    val results: List<ToolResult> = emptyList(),
    val images: List<ImageAttachment> = emptyList(),
)

@Serializable
data class SessionDetail(
    val id: String,
    val provider: String = "",
    val model: String = "",
    val messages: List<Message> = emptyList(),
    val todos: List<TodoItem> = emptyList(),
)

@Serializable
sealed interface Block {
    @Serializable
    @SerialName("text")
    data class Text(val text: String) : Block

    @Serializable
    @SerialName("thinking")
    data class Thinking(val text: String, val signature: String? = null) : Block

    @Serializable
    @SerialName("tool_call")
    data class ToolCall(
        val id: String,
        val name: String,
        val arguments: JsonObject = JsonObject(emptyMap()),
    ) : Block
}

@Serializable
data class SessionsEnvelope(val sessions: List<SessionHeader> = emptyList())

@Serializable
data class ProvidersEnvelope(val providers: List<ProviderModels> = emptyList())

@Serializable
data class Meta(val cwd: String = "", val model: String? = null, val permission: String = "")

object WireJson {
    val json: Json = Json {
        ignoreUnknownKeys = true
        isLenient = true
    }

    fun blocks(message: Message): List<Block> {
        val content = message.content ?: return emptyList()
        if (content !is JsonArray) return emptyList()
        return content.mapNotNull { element ->
            runCatching { json.decodeFromJsonElement(Block.serializer(), element) }.getOrNull()
        }
    }

    fun text(message: Message): String {
        val content = message.content ?: return ""
        return if (content is JsonElement && content.toString().startsWith("\"")) {
            runCatching { json.decodeFromString<String>(content.toString()) }.getOrDefault("")
        } else {
            blocks(message).filterIsInstance<Block.Text>().joinToString("\n") { it.text }
        }
    }
}
