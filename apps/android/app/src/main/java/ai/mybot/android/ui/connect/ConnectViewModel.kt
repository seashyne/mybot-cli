package ai.mybot.android.ui.connect

import ai.mybot.android.data.AuthMode
import ai.mybot.android.data.ConnectionProfile
import ai.mybot.android.di.AppContainer
import ai.mybot.android.tunnel.TunnelConfigValidator
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

data class ConnectForm(
    val profile: ConnectionProfile = ConnectionProfile(),
    val token: String = "",
    val password: String = "",
    val privateKey: String = "",
    val passphrase: String = "",
    val busy: Boolean = false,
    val message: String? = null,
    val error: String? = null,
)

class ConnectViewModel(private val container: AppContainer) : ViewModel() {
    private val _form = MutableStateFlow(ConnectForm())
    val form: StateFlow<ConnectForm> = _form.asStateFlow()

    init {
        viewModelScope.launch {
            val profile = container.settings.currentProfile()
            _form.update {
                it.copy(
                    profile = profile,
                    token = container.settings.token(),
                    password = container.settings.password(),
                    privateKey = container.settings.privateKey(),
                    passphrase = container.settings.passphrase(),
                )
            }
        }
    }

    fun update(change: (ConnectForm) -> ConnectForm) = _form.update(change)

    fun save() {
        val form = _form.value
        val errors = TunnelConfigValidator.validate(form.profile)
        if (errors.isNotEmpty()) {
            _form.update { it.copy(error = errors.joinToString("\n"), message = null) }
            return
        }
        if (form.token.isBlank()) {
            _form.update { it.copy(error = "mybot token is required", message = null) }
            return
        }
        viewModelScope.launch {
            _form.update { it.copy(busy = true, error = null, message = null) }
            container.settings.saveProfile(form.profile)
            container.settings.setToken(form.token.trim())
            container.settings.setPassword(form.password)
            container.settings.setPrivateKey(form.privateKey)
            container.settings.setPassphrase(form.passphrase)
            container.tunnel.disconnect()
            val result = container.prepare()
            val outcome = result.mapCatching {
                val meta = container.api.meta()
                "connected to ${meta.cwd.ifBlank { "mybot" }} (${meta.permission})"
            }
            _form.update {
                it.copy(
                    busy = false,
                    message = outcome.getOrNull(),
                    error = outcome.exceptionOrNull()?.message,
                )
            }
        }
    }
}
