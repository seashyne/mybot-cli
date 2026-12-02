package ai.mybot.android.ui.sessions

import ai.mybot.android.di.AppContainer
import ai.mybot.android.net.SessionHeader
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

data class SessionsUiState(
    val loading: Boolean = true,
    val configured: Boolean = true,
    val sessions: List<SessionHeader> = emptyList(),
    val error: String? = null,
    val creating: Boolean = false,
)

class SessionsViewModel(private val container: AppContainer) : ViewModel() {
    private val _state = MutableStateFlow(SessionsUiState())
    val state: StateFlow<SessionsUiState> = _state.asStateFlow()

    init {
        refresh()
    }

    fun refresh() {
        viewModelScope.launch {
            _state.update { it.copy(loading = true, error = null) }
            if (!container.isConfigured()) {
                _state.update { it.copy(loading = false, configured = false) }
                return@launch
            }
            val prepared = container.prepare()
            if (prepared.isFailure) {
                _state.update {
                    it.copy(
                        loading = false,
                        error = prepared.exceptionOrNull()?.message ?: "cannot reach mybot",
                    )
                }
                return@launch
            }
            runCatching { container.api.listSessions() }
                .onSuccess { sessions ->
                    _state.update { it.copy(loading = false, configured = true, sessions = sessions) }
                }
                .onFailure { error ->
                    _state.update {
                        it.copy(loading = false, error = error.message ?: "cannot load sessions")
                    }
                }
        }
    }

    fun create(onCreated: (String) -> Unit) {
        if (_state.value.creating) return
        viewModelScope.launch {
            _state.update { it.copy(creating = true, error = null) }
            runCatching {
                container.prepare().getOrThrow()
                container.api.createSession(null)
            }
                .onSuccess { created ->
                    _state.update { it.copy(creating = false) }
                    onCreated(created.id)
                }
                .onFailure { error ->
                    _state.update {
                        it.copy(creating = false, error = error.message ?: "cannot create a session")
                    }
                }
        }
    }
}
