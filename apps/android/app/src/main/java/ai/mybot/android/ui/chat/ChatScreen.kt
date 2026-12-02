package ai.mybot.android.ui.chat

import ai.mybot.android.MybotApp
import ai.mybot.android.tunnel.TunnelState
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import androidx.lifecycle.viewmodel.initializer
import androidx.lifecycle.viewmodel.viewModelFactory

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ChatScreen(sessionId: String, onBack: () -> Unit, onSessions: () -> Unit) {
    val context = LocalContext.current
    val container = (context.applicationContext as MybotApp).container
    val model: ChatViewModel = viewModel(
        key = "chat-$sessionId",
        factory = viewModelFactory { initializer { ChatViewModel(container, sessionId) } },
    )
    val state by model.state.collectAsStateWithLifecycle()
    val tunnel by container.tunnel.state.collectAsStateWithLifecycle()
    val session = state.session
    val turn = state.turn
    val rows = remember(session?.messages, turn.live) {
        historyRows(session?.messages ?: emptyList()) + liveRows(turn.live)
    }
    val todos = if (turn.todos.isNotEmpty()) turn.todos else session?.todos ?: emptyList()

    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text("mybot · ${sessionId.take(8)}") },
                navigationIcon = {
                    TextButton(onClick = onBack) { Text("Back") }
                },
                actions = {
                    ModelPicker(
                        providers = state.providers,
                        current = session?.let { "${it.provider}/${it.model}" } ?: "model",
                        busy = state.switching || turn.busy,
                        onOpen = { model.loadProviders() },
                        onPick = { provider, name -> model.switchModel(provider, name) },
                    )
                },
            )
        },
    ) { padding ->
        Column(modifier = Modifier.fillMaxSize().padding(padding)) {
            TunnelNotice(tunnel = tunnel, onRetry = { model.reconnect() })
            state.error?.let { error ->
                Column(modifier = Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 6.dp)) {
                    Text(error, color = MaterialTheme.colorScheme.error)
                    TextButton(onClick = { model.dismissError() }) { Text("Dismiss") }
                }
            }
            Box(modifier = Modifier.weight(1f)) {
                when {
                    state.loading -> CircularProgressIndicator(modifier = Modifier.align(Alignment.Center))
                    rows.isEmpty() -> Text(
                        text = "No messages yet.",
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.align(Alignment.Center),
                    )
                    else -> TranscriptList(rows)
                }
            }
            turn.approval?.let { approval ->
                ApprovalCard(
                    approval = approval,
                    onDecision = { decision -> model.approve(approval.id, decision) },
                )
            }
            TodoPanel(todos)
            Composer(busy = turn.busy, onSend = { model.send(it) }, onStop = { model.stop() })
        }
    }
}

@Composable
private fun TunnelNotice(tunnel: TunnelState, onRetry: () -> Unit) {
    val text = when (tunnel) {
        is TunnelState.Reconnecting -> "tunnel: ${tunnel.label}"
        is TunnelState.Failed -> "tunnel: ${tunnel.label}"
        else -> return
    }
    Row(
        modifier = Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            text = text,
            color = MaterialTheme.colorScheme.error,
            style = MaterialTheme.typography.bodySmall,
            modifier = Modifier.weight(1f),
        )
        if (tunnel is TunnelState.Failed) {
            TextButton(onClick = onRetry) { Text("Reconnect") }
        }
    }
}

@Composable
private fun TranscriptList(rows: List<Row>) {
    val listState = rememberLazyListState()
    LaunchedEffect(rows.size, rows.lastOrNull()?.hashCode()) {
        if (rows.isNotEmpty()) listState.animateScrollToItem(rows.lastIndex)
    }
    LazyColumn(
        state = listState,
        modifier = Modifier.fillMaxSize(),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        items(rows) { row ->
            when (row) {
                is Row.User -> RowUser(row.text)
                is Row.Assistant -> SelectionContainer {
                    Text(
                        text = row.text,
                        style = MaterialTheme.typography.bodyMedium,
                        modifier = Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 4.dp),
                    )
                }
                is Row.Thinking -> Text(
                    text = row.text,
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(horizontal = 12.dp, vertical = 4.dp),
                )
                is Row.Tool -> ToolCardView(
                    card = row.card,
                    modifier = Modifier.padding(horizontal = 12.dp),
                )
            }
        }
    }
}

@Composable
private fun RowUser(text: String) {
    androidx.compose.foundation.layout.Row(
        modifier = Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 4.dp),
        horizontalArrangement = Arrangement.End,
    ) {
        Text(
            text = text,
            style = MaterialTheme.typography.bodyMedium,
            modifier = Modifier
                .background(MaterialTheme.colorScheme.surfaceVariant, RoundedCornerShape(12.dp))
                .padding(horizontal = 12.dp, vertical = 8.dp),
        )
    }
}
