package ai.mybot.android.tunnel

import ai.mybot.android.data.AuthMode
import ai.mybot.android.data.ConnectionProfile
import ai.mybot.android.data.SettingsStore
import android.content.Context
import java.io.File
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.ServerSocket
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import net.schmizz.keepalive.KeepAliveRunner
import net.schmizz.sshj.SSHClient
import net.schmizz.sshj.connection.channel.direct.LocalPortForwarder
import net.schmizz.sshj.connection.channel.direct.Parameters

/**
 * Owns one SSH connection and a local port forward to the mybot server. The
 * forwarder accepts on 127.0.0.1 so nothing on the network can reach it.
 *
 * When the connection drops (the forwarder thread ends, or keep-alives stop
 * being answered) the tunnel dials again with a growing delay and publishes
 * [TunnelState.Reconnecting] so the UI can say what is happening. A manual
 * [disconnect] stops the retries.
 */
class SshTunnel(
    context: Context,
    private val settings: SettingsStore,
) {
    private val appContext = context.applicationContext
    private val mutex = Mutex()
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val _state = MutableStateFlow<TunnelState>(TunnelState.Disconnected)
    val state: StateFlow<TunnelState> = _state.asStateFlow()

    private var client: SSHClient? = null
    private var forwarder: LocalPortForwarder? = null
    private var serverSocket: ServerSocket? = null
    private var forwardThread: Thread? = null
    private var hostKeyError: String? = null
    private var reconnectJob: Job? = null
    private var generation = 0

    suspend fun ensureConnected(
        profile: ConnectionProfile? = null,
    ): Result<Unit> = mutex.withLock {
        val active = profile ?: settings.currentProfile()
        if (active.useTunnel && _state.value is TunnelState.Up && client?.isConnected == true) {
            return Result.success(Unit)
        }
        if (!active.useTunnel) {
            cancelReconnectLocked()
            closeLocked()
            _state.value = TunnelState.Disconnected
            return Result.success(Unit)
        }
        cancelReconnectLocked()
        dialLocked(active)
    }

    suspend fun disconnect() = mutex.withLock {
        cancelReconnectLocked()
        closeLocked()
        _state.value = TunnelState.Disconnected
    }

    private suspend fun dialLocked(
        profile: ConnectionProfile,
        announceFailure: Boolean = true,
    ): Result<Unit> {
        closeLocked()
        hostKeyError = null
        _state.value = TunnelState.Connecting
        val result = runCatching {
            withContext(Dispatchers.IO) { connectBlocking(profile) }
        }
        if (result.isFailure) {
            closeLocked()
            if (announceFailure) {
                _state.value = TunnelState.Failed(failureMessage(result.exceptionOrNull()))
            }
        }
        return result
    }

    private fun connectBlocking(profile: ConnectionProfile) {
        val ssh = SSHClient()
        ssh.addHostKeyVerifier(
            TofuHostKeyVerifier(settings) { message -> hostKeyError = message },
        )
        ssh.connectTimeout = 10_000
        ssh.connect(profile.host, profile.port)
        authenticate(ssh, profile)
        (ssh.connection.keepAlive as? KeepAliveRunner)?.apply {
            setKeepAliveInterval(KEEPALIVE_SECONDS)
            setMaxAliveCount(KEEPALIVE_MISSES)
            // sshj only auto-starts keep-alive when the interval is set before
            // connect(), but the connection object exists only afterwards.
            start()
        }

        val socket = ServerSocket()
        socket.reuseAddress = true
        socket.bind(InetSocketAddress(InetAddress.getByName("127.0.0.1"), profile.localPort))
        val parameters = Parameters(
            "127.0.0.1",
            profile.localPort,
            profile.remoteHost,
            profile.remotePort,
        )
        val local = ssh.newLocalPortForwarder(parameters, socket)
        val current = generation

        client = ssh
        forwarder = local
        serverSocket = socket
        // Publish Up before the thread can fail so a drop right after connecting
        // still looks like a drop rather than a failed first dial.
        _state.value = TunnelState.Up(profile.localPort)

        val thread = Thread({
            val failure = runCatching { local.listen() }.exceptionOrNull()
            onForwarderStopped(current, failure)
        }, "mybot-ssh-forward")
        thread.isDaemon = true
        forwardThread = thread
        thread.start()
        watchTransport(current)
    }

    /**
     * The local accept loop keeps running when the SSH link dies, so a drop is
     * detected from the transport instead. sshj's keep-alives kill the transport
     * after three unanswered probes; this only has to notice.
     */
    private fun watchTransport(generation: Int) {
        scope.launch {
            while (true) {
                delay(WATCHDOG_INTERVAL_MS)
                val alive = mutex.withLock {
                    generation == this@SshTunnel.generation && client?.isConnected == true
                }
                if (alive) continue
                val profile = mutex.withLock {
                    if (generation != this@SshTunnel.generation) return@launch
                    closeLocked()
                    settings.currentProfile()
                }
                if (profile.useTunnel) startReconnect(profile, null)
                return@launch
            }
        }
    }

    private fun onForwarderStopped(generation: Int, failure: Throwable?) {
        scope.launch {
            val profile = mutex.withLock {
                if (generation != this@SshTunnel.generation) return@launch
                if (_state.value !is TunnelState.Up) return@launch
                closeLocked()
                settings.currentProfile()
            }
            if (!profile.useTunnel) return@launch
            startReconnect(profile, failure)
        }
    }

    private fun startReconnect(profile: ConnectionProfile, cause: Throwable?) {
        if (reconnectJob?.isActive == true) return
        reconnectJob = scope.launch {
            var lastError = cause
            for (attempt in 1..TunnelReconnect.MAX_ATTEMPTS) {
                _state.value = TunnelState.Reconnecting(attempt)
                delay(TunnelReconnect.backoffMillis(attempt))
                val result = mutex.withLock { dialLocked(profile, announceFailure = false) }
                if (result.isSuccess) return@launch
                lastError = result.exceptionOrNull() ?: lastError
            }
            _state.value = TunnelState.Failed(failureMessage(lastError))
        }
    }

    private fun failureMessage(error: Throwable?): String =
        hostKeyError ?: error?.message ?: "connection failed"

    private fun cancelReconnectLocked() {
        reconnectJob?.cancel()
        reconnectJob = null
    }

    private fun authenticate(ssh: SSHClient, profile: ConnectionProfile) {
        when (profile.authMode) {
            AuthMode.PASSWORD -> ssh.authPassword(profile.user, settings.password())
            AuthMode.KEY -> {
                val pem = settings.privateKey()
                require(pem.isNotBlank()) { "private key is empty" }
                val file = File(appContext.cacheDir, "ssh_key").apply {
                    writeText(pem)
                    setReadable(true, true)
                    setWritable(true, true)
                }
                try {
                    val passphrase = settings.passphrase()
                    val provider = if (passphrase.isBlank()) {
                        ssh.loadKeys(file.absolutePath)
                    } else {
                        ssh.loadKeys(file.absolutePath, passphrase.toCharArray())
                    }
                    ssh.authPublickey(profile.user, provider)
                } finally {
                    file.delete()
                }
            }
        }
    }

    private fun closeLocked() {
        generation++
        runCatching { forwarder?.close() }
        runCatching { serverSocket?.close() }
        runCatching { client?.disconnect() }
        runCatching { client?.close() }
        forwarder = null
        serverSocket = null
        client = null
        forwardThread = null
    }

    private companion object {
        const val KEEPALIVE_SECONDS = 15
        const val KEEPALIVE_MISSES = 3
        const val WATCHDOG_INTERVAL_MS = 5_000L
    }
}
