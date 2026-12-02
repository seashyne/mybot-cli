package ai.mybot.android.tunnel

import ai.mybot.android.data.ConnectionProfile

sealed interface TunnelState {
    data object Disconnected : TunnelState
    data object Connecting : TunnelState
    data class Up(val localPort: Int) : TunnelState
    data class Reconnecting(val attempt: Int) : TunnelState
    data class Failed(val reason: String) : TunnelState

    val label: String
        get() = when (this) {
            is Disconnected -> "not connected"
            is Connecting -> "connecting…"
            is Up -> "tunnel up on 127.0.0.1:$localPort"
            is Reconnecting -> "reconnecting (attempt $attempt)…"
            is Failed -> "failed: $reason"
        }
}

/** Pure validation so the connect form can be tested without Android. */
object TunnelConfigValidator {
    fun validate(profile: ConnectionProfile): List<String> {
        val errors = mutableListOf<String>()
        if (!profile.useTunnel) {
            if (profile.remotePort !in 1..65535) errors += "remote port must be 1-65535"
            return errors
        }
        if (profile.host.isBlank()) errors += "host is required"
        if (profile.port !in 1..65535) errors += "ssh port must be 1-65535"
        if (profile.user.isBlank()) errors += "user is required"
        if (profile.remotePort !in 1..65535) errors += "remote port must be 1-65535"
        if (profile.localPort !in 1024..65535) errors += "local port must be 1024-65535"
        if (profile.remoteHost.isBlank()) errors += "remote host is required"
        return errors
    }
}
