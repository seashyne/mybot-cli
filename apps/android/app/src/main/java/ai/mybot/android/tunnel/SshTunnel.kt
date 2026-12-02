package ai.mybot.android.tunnel

import ai.mybot.android.data.AuthMode
import ai.mybot.android.data.ConnectionProfile
import ai.mybot.android.data.SettingsStore
import android.content.Context
import java.io.File
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.ServerSocket
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import net.schmizz.sshj.SSHClient
import net.schmizz.sshj.connection.channel.direct.LocalPortForwarder
import net.schmizz.sshj.connection.channel.direct.Parameters

/**
 * Owns one SSH connection and a local port forward to the mybot server. The
 * forwarder accepts on 127.0.0.1 so nothing on the network can reach it.
 */
class SshTunnel(
    private val context: Context,
    private val settings: SettingsStore,
) {
    private val mutex = Mutex()
    private val _state = MutableStateFlow<TunnelState>(TunnelState.Disconnected)
    val state: StateFlow<TunnelState> = _state.asStateFlow()

    private var client: SSHClient? = null
    private var forwarder: LocalPortForwarder? = null
    private var serverSocket: ServerSocket? = null
    private var forwardThread: Thread? = null
    private var hostKeyError: String? = null

    suspend fun ensureConnected(
        profile: ConnectionProfile? = null,
    ): Result<Unit> = mutex.withLock {
        val active = profile ?: settings.currentProfile()
        if (active.useTunnel && _state.value is TunnelState.Up && client?.isConnected == true) {
            return Result.success(Unit)
        }
        if (!active.useTunnel) {
            _state.value = TunnelState.Disconnected
            return Result.success(Unit)
        }
        closeLocked()
        hostKeyError = null
        _state.value = TunnelState.Connecting
        return runCatching {
            withContext(Dispatchers.IO) { connectBlocking(active) }
        }.onSuccess {
            _state.value = TunnelState.Up(active.localPort)
        }.onFailure { error ->
            closeLocked()
            val message = hostKeyError ?: error.message ?: "connection failed"
            _state.value = TunnelState.Failed(message)
        }
    }

    suspend fun disconnect() = mutex.withLock {
        closeLocked()
        _state.value = TunnelState.Disconnected
    }

    private fun connectBlocking(profile: ConnectionProfile) {
        val ssh = SSHClient()
        ssh.addHostKeyVerifier(
            TofuHostKeyVerifier(settings) { message -> hostKeyError = message },
        )
        ssh.connectTimeout = 10_000
        ssh.connect(profile.host, profile.port)
        authenticate(ssh, profile)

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
        val thread = Thread({
            runCatching { local.listen() }
        }, "mybot-ssh-forward")
        thread.isDaemon = true
        thread.start()

        client = ssh
        forwarder = local
        serverSocket = socket
        forwardThread = thread
    }

    private fun authenticate(ssh: SSHClient, profile: ConnectionProfile) {
        when (profile.authMode) {
            AuthMode.PASSWORD -> ssh.authPassword(profile.user, settings.password())
            AuthMode.KEY -> {
                val pem = settings.privateKey()
                require(pem.isNotBlank()) { "private key is empty" }
                val file = File(context.cacheDir, "ssh_key").apply {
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
        runCatching { forwarder?.close() }
        runCatching { serverSocket?.close() }
        runCatching { client?.disconnect() }
        runCatching { client?.close() }
        forwarder = null
        serverSocket = null
        client = null
        forwardThread = null
    }
}
