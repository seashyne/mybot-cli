package ai.mybot.android.service

import ai.mybot.android.data.SettingsStore
import ai.mybot.android.net.MybotApi
import ai.mybot.android.net.StreamEvent
import ai.mybot.android.net.TurnStreamer
import ai.mybot.android.ui.chat.TurnReducer
import ai.mybot.android.ui.chat.TurnUiState
import android.content.Context
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import okhttp3.Call

/**
 * Owns the live turn so it survives activity recreation. The foreground service
 * only keeps the process alive while [state] reports busy.
 */
class TurnController(
    private val context: Context,
    private val api: MybotApi,
    private val streamer: TurnStreamer,
    private val settings: SettingsStore,
) {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private val _state = MutableStateFlow(TurnUiState())
    val state: StateFlow<TurnUiState> = _state.asStateFlow()

    private var call: Call? = null

    fun send(sessionId: String, input: String) {
        if (_state.value.busy) return
        _state.update { TurnReducer.start(it, sessionId) }
        TurnService.start(context)

        scope.launch {
            val profile = settings.currentProfile()
            val base = api.baseUrl(profile)
            call = streamer.start(
                baseUrl = base,
                sessionId = sessionId,
                input = input,
                onEvent = { event -> handle(event) },
                onEnd = { error ->
                    call = null
                    _state.update { TurnReducer.finish(it, error) }
                    TurnService.stop(context)
                },
            )
        }
    }

    fun stop() {
        val session = _state.value.sessionId
        call?.cancel()
        call = null
        _state.update { TurnReducer.finish(it, null) }
        TurnService.stop(context)
        if (session != null) {
            scope.launch { runCatching { api.cancelSession(session) } }
        }
    }

    fun answerApproval(id: String, decision: String) {
        _state.update { it.copy(approval = null) }
        scope.launch {
            runCatching { api.answerApproval(id, decision) }
                .onFailure { error ->
                    _state.update { it.copy(error = error.message ?: "approval failed") }
                }
        }
    }

    fun clearLive() = _state.update { TurnReducer.clearLive(it) }

    fun dismissError() = _state.update { TurnReducer.dismissError(it) }

    fun setTodos(todos: List<ai.mybot.android.net.TodoItem>) =
        _state.update { it.copy(todos = todos) }

    fun setSession(sessionId: String) = _state.update { it.copy(sessionId = sessionId) }

    private fun handle(event: StreamEvent) {
        _state.update { TurnReducer.apply(it, event) }
        if (event is StreamEvent.Approval) {
            TurnNotifications.showApproval(context, event)
        }
        if (event is StreamEvent.ToolCall || event is StreamEvent.Done) {
            TurnNotifications.updateOngoing(context, _state.value)
        }
    }
}
