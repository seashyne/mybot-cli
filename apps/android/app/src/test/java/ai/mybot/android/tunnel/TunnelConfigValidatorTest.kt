package ai.mybot.android.tunnel

import ai.mybot.android.data.ConnectionProfile
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class TunnelConfigValidatorTest {
    private val tunnelProfile = ConnectionProfile(
        host = "example.com",
        user = "me",
        localPort = 18787,
        remotePort = 8787,
    )

    @Test
    fun `accepts a complete tunnel profile`() {
        assertEquals(emptyList<String>(), TunnelConfigValidator.validate(tunnelProfile))
    }

    @Test
    fun `requires host and user when tunnelling`() {
        val errors = TunnelConfigValidator.validate(ConnectionProfile())
        assertTrue(errors.contains("host is required"))
        assertTrue(errors.contains("user is required"))
    }

    @Test
    fun `rejects privileged local ports`() {
        val errors = TunnelConfigValidator.validate(tunnelProfile.copy(localPort = 80))
        assertTrue(errors.contains("local port must be 1024-65535"))
    }

    @Test
    fun `rejects out of range ssh ports`() {
        val errors = TunnelConfigValidator.validate(tunnelProfile.copy(port = 70000))
        assertTrue(errors.contains("ssh port must be 1-65535"))
    }

    @Test
    fun `direct mode only checks the remote port`() {
        assertEquals(
            emptyList<String>(),
            TunnelConfigValidator.validate(ConnectionProfile(useTunnel = false)),
        )
        assertEquals(
            listOf("remote port must be 1-65535"),
            TunnelConfigValidator.validate(
                ConnectionProfile(useTunnel = false, remotePort = 0),
            ),
        )
    }
}
