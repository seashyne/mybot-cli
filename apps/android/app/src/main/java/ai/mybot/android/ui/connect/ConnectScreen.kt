package ai.mybot.android.ui.connect

import ai.mybot.android.data.AuthMode
import ai.mybot.android.data.ConnectionProfile
import ai.mybot.android.ui.theme.MybotTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import androidx.lifecycle.viewmodel.initializer
import androidx.lifecycle.viewmodel.viewModelFactory

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ConnectScreen(onDone: () -> Unit) {
    val context = androidx.compose.ui.platform.LocalContext.current
    val container = (context.applicationContext as ai.mybot.android.MybotApp).container
    val model: ConnectViewModel = viewModel(
        factory = viewModelFactory { initializer { ConnectViewModel(container) } },
    )
    val form by model.form.collectAsStateWithLifecycle()
    val profile = form.profile

    LaunchedEffect(form.message) {
        if (form.message != null) onDone()
    }

    Scaffold(topBar = { TopAppBar(title = { Text("Connection") }) }) { padding ->
        Column(
            modifier = Modifier
                .fillMaxSize()
                .padding(padding)
                .padding(16.dp)
                .verticalScroll(rememberScrollState()),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Row(verticalAlignment = androidx.compose.ui.Alignment.CenterVertically) {
                Text("SSH tunnel", modifier = Modifier.weight(1f))
                Switch(
                    checked = profile.useTunnel,
                    onCheckedChange = { on ->
                        model.update { it.copy(profile = it.profile.copy(useTunnel = on)) }
                    },
                )
            }

            OutlinedTextField(
                value = profile.host,
                onValueChange = { value ->
                    model.update { it.copy(profile = it.profile.copy(host = value)) }
                },
                label = { Text(if (profile.useTunnel) "SSH host" else "mybot host") },
                singleLine = true,
                modifier = Modifier.fillMaxWidth(),
            )

            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedTextField(
                    value = if (profile.useTunnel) profile.port.toString() else "",
                    onValueChange = { value ->
                        value.toIntOrNull()?.let { port ->
                            model.update { it.copy(profile = it.profile.copy(port = port)) }
                        }
                    },
                    label = { Text("SSH port") },
                    singleLine = true,
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                    modifier = Modifier.weight(1f),
                    enabled = profile.useTunnel,
                )
                OutlinedTextField(
                    value = profile.remotePort.toString(),
                    onValueChange = { value ->
                        value.toIntOrNull()?.let { port ->
                            model.update { it.copy(profile = it.profile.copy(remotePort = port)) }
                        }
                    },
                    label = { Text("mybot port") },
                    singleLine = true,
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                    modifier = Modifier.weight(1f),
                )
            }

            if (profile.useTunnel) {
                OutlinedTextField(
                    value = profile.user,
                    onValueChange = { value ->
                        model.update { it.copy(profile = it.profile.copy(user = value)) }
                    },
                    label = { Text("SSH user") },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )

                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    FilterChip(
                        selected = profile.authMode == AuthMode.KEY,
                        onClick = {
                            model.update {
                                it.copy(profile = it.profile.copy(authMode = AuthMode.KEY))
                            }
                        },
                        label = { Text("Private key") },
                    )
                    FilterChip(
                        selected = profile.authMode == AuthMode.PASSWORD,
                        onClick = {
                            model.update {
                                it.copy(profile = it.profile.copy(authMode = AuthMode.PASSWORD))
                            }
                        },
                        label = { Text("Password") },
                    )
                }

                if (profile.authMode == AuthMode.KEY) {
                    OutlinedTextField(
                        value = form.privateKey,
                        onValueChange = { value -> model.update { it.copy(privateKey = value) } },
                        label = { Text("Private key (PEM)") },
                        minLines = 4,
                        modifier = Modifier.fillMaxWidth(),
                    )
                    OutlinedTextField(
                        value = form.passphrase,
                        onValueChange = { value -> model.update { it.copy(passphrase = value) } },
                        label = { Text("Key passphrase (optional)") },
                        singleLine = true,
                        visualTransformation = PasswordVisualTransformation(),
                        modifier = Modifier.fillMaxWidth(),
                    )
                } else {
                    OutlinedTextField(
                        value = form.password,
                        onValueChange = { value -> model.update { it.copy(password = value) } },
                        label = { Text("SSH password") },
                        singleLine = true,
                        visualTransformation = PasswordVisualTransformation(),
                        modifier = Modifier.fillMaxWidth(),
                    )
                }
            }

            OutlinedTextField(
                value = form.token,
                onValueChange = { value -> model.update { it.copy(token = value) } },
                label = { Text("mybot token") },
                singleLine = true,
                visualTransformation = PasswordVisualTransformation(),
                modifier = Modifier.fillMaxWidth(),
            )

            form.error?.let { Text(it, color = MaterialTheme.colorScheme.error) }
            form.message?.let { Text(it, color = MaterialTheme.colorScheme.primary) }

            Button(
                onClick = { model.save() },
                enabled = !form.busy,
                modifier = Modifier.fillMaxWidth(),
            ) {
                if (form.busy) {
                    CircularProgressIndicator(modifier = Modifier.padding(4.dp))
                } else {
                    Text("Save and test")
                }
            }
        }
    }
}
