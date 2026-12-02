package ai.mybot.android.ui.chat

import ai.mybot.android.di.AppContainer
import ai.mybot.android.net.ProviderModels
import ai.mybot.android.net.SessionDetail
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

data class ChatUiState(
    val loading: Boolean = true,
    val session: SessionDetail? = null,
    val turn: TurnUiState = TurnUiState(),
    val providers: List<ProviderModels> = emptyList(),
    val switching: Boolean = false,
    val error: String? = null,
)

class ChatViewModel(
    private val container: AppContainer,
    private val sessionId: String,
) : ViewModel() {
    private val _state = MutableStateFlow(ChatUiState())
    val state: StateFlow<ChatUiState> = _state.asStateFlow()
    private var wasBusy = false

    init {
        container.turns.setSession(sessionId)
        load()
        viewModelScope.launch {
            container.turns.state.collect { turn ->
                _state.update { it.copy(turn = turn) }
                if (wasBusy && !turn.busy) {
                    reload()
                    container.turns.clearLive()
                }
                wasBusy = turn.busy
            }
        }
    }

    fun load() {
        viewModelScope.launch {
            _state.update { it.copy(loading = true) }
            container.prepare()
            runCatching { container.api.getSession(sessionId) }
                .onSuccess { detail ->
                    _state.update { it.copy(loading = false, session = detail, error = null) }
                }
                .onFailure { error ->
                    _state.update {
                        it.copy(loading = false, error = error.message ?: "cannot load session")
                    }
                }
        }
    }

    fun reload() {
        viewModelScope.launch {
            runCatching { container.api.getSession(sessionId) }
                .onSuccess { detail -> _state.update { it.copy(session = detail) } }
        }
    }

    fun send(input: String) {
        val text = input.trim()
        if (text.isEmpty() || _state.value.turn.busy) return
        viewModelScope.launch {
            val prepared = container.prepare()
            if (prepared.isFailure) {
                _state.update { it.copy(error = prepared.exceptionOrNull()?.message) }
                return@launch
            }
            container.turns.send(sessionId, text)
        }
    }

    fun stop() = container.turns.stop()

    /** Dials the tunnel again after the automatic retries gave up. */
    fun reconnect() {
        viewModelScope.launch {
            _state.update { it.copy(error = null) }
            container.prepare().onFailure { error ->
                _state.update { it.copy(error = error.message ?: "cannot reach mybot") }
            }
        }
    }

    fun approve(id: String, decision: String) = container.turns.answerApproval(id, decision)

    fun dismissError() = container.turns.dismissError()

    fun loadProviders() {
        viewModelScope.launch {
            runCatching {
                container.prepare().getOrThrow()
                container.api.listModels()
            }.onSuccess { providers -> _state.update { it.copy(providers = providers) } }
        }
    }

    fun switchModel(provider: String, model: String) {
        if (_state.value.switching) return
        viewModelScope.launch {
            _state.update { it.copy(switching = true) }
            runCatching { container.api.setModel(sessionId, "$provider/$model") }
                .onSuccess { choice ->
                    _state.update { state ->
                        state.copy(
                            switching = false,
                            session = state.session?.copy(
                                provider = choice.provider,
                                model = choice.model,
                            ),
                        )
                    }
                }
                .onFailure { error ->
                    _state.update {
                        it.copy(switching = false, error = error.message ?: "cannot switch model")
                    }
                }
        }
    }
}
