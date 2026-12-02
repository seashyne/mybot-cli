package ai.mybot.android.ui.chat

import ai.mybot.android.net.StreamEvent
import ai.mybot.android.net.TodoItem

enum class ToolStatus { QUEUED, RUNNING, DONE, ERROR }

data class ToolCard(
    val id: String,
    val name: String,
    val summary: String = "",
    val diff: String? = null,
    val status: ToolStatus = ToolStatus.QUEUED,
    val content: String = "",
)

data class LiveTurn(
    val text: String = "",
    val thinking: String = "",
    val tools: List<ToolCard> = emptyList(),
    val usageIn: Long = 0,
    val usageOut: Long = 0,
)

data class TurnUiState(
    val sessionId: String? = null,
    val live: LiveTurn? = null,
    val approval: StreamEvent.Approval? = null,
    val todos: List<TodoItem> = emptyList(),
    val busy: Boolean = false,
    val error: String? = null,
    val model: String? = null,
)

/** Pure reducer so every event mapping can be unit tested off-device. */
object TurnReducer {
    fun start(state: TurnUiState, sessionId: String): TurnUiState = state.copy(
        sessionId = sessionId,
        live = LiveTurn(),
        approval = null,
        busy = true,
        error = null,
    )

    fun apply(state: TurnUiState, event: StreamEvent): TurnUiState = when (event) {
        is StreamEvent.TextDelta -> updateLive(state) { it.copy(text = it.text + event.text) }
        is StreamEvent.ThinkingDelta ->
            updateLive(state) { it.copy(thinking = it.thinking + event.text) }
        is StreamEvent.ToolCall -> updateLive(state) { live ->
            live.copy(
                tools = live.tools + ToolCard(
                    id = event.id,
                    name = event.name,
                    summary = event.summary,
                    diff = event.diff,
                ),
            )
        }
        is StreamEvent.ToolStart -> updateLive(state) { live ->
            live.copy(
                tools = live.tools.map {
                    if (it.id == event.id) it.copy(status = ToolStatus.RUNNING) else it
                },
            )
        }
        is StreamEvent.ToolEnd -> updateLive(state) { live ->
            live.copy(
                tools = live.tools.map {
                    if (it.id == event.id) {
                        it.copy(
                            status = if (event.isError) ToolStatus.ERROR else ToolStatus.DONE,
                            content = event.content,
                        )
                    } else {
                        it
                    }
                },
            )
        }
        is StreamEvent.Usage -> updateLive(state) {
            it.copy(usageIn = event.input, usageOut = event.output)
        }
        is StreamEvent.Todos -> state.copy(todos = event.todos)
        is StreamEvent.Approval -> state.copy(approval = event)
        is StreamEvent.Done -> state.copy(busy = false)
        is StreamEvent.Failed -> state.copy(busy = false, error = event.message)
        is StreamEvent.StreamError -> state.copy(error = event.message)
        is StreamEvent.Model -> state.copy(model = event.model)
        else -> state
    }

    fun finish(state: TurnUiState, error: Throwable?): TurnUiState = state.copy(
        busy = false,
        approval = null,
        error = state.error ?: error?.message,
    )

    fun clearLive(state: TurnUiState): TurnUiState = state.copy(live = null)

    fun dismissError(state: TurnUiState): TurnUiState = state.copy(error = null)

    private fun updateLive(state: TurnUiState, change: (LiveTurn) -> LiveTurn): TurnUiState =
        state.copy(live = change(state.live ?: LiveTurn()))
}
