package ai.mybot.android.ui.chat

import ai.mybot.android.net.ProviderModels
import androidx.compose.foundation.layout.Box
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue

@Composable
fun ModelPicker(
    providers: List<ProviderModels>,
    current: String,
    busy: Boolean,
    onOpen: () -> Unit,
    onPick: (String, String) -> Unit,
) {
    var open by remember { mutableStateOf(false) }
    Box {
        TextButton(
            onClick = {
                onOpen()
                open = true
            },
        ) {
            Text(current, maxLines = 1)
        }
        DropdownMenu(expanded = open, onDismissRequest = { open = false }) {
            providers.forEach { provider ->
                provider.models.forEach { model ->
                    DropdownMenuItem(
                        text = {
                            Text(
                                if (provider.ready) {
                                    "${provider.name}/$model"
                                } else {
                                    "${provider.name}/$model (no key)"
                                },
                            )
                        },
                        enabled = provider.ready && !busy,
                        onClick = {
                            open = false
                            onPick(provider.name, model)
                        },
                    )
                }
            }
        }
    }
}
