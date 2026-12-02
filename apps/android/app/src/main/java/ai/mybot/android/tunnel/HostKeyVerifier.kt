package ai.mybot.android.tunnel

import ai.mybot.android.data.SettingsStore
import java.security.MessageDigest
import java.security.PublicKey
import net.schmizz.sshj.transport.verification.HostKeyVerifier

/**
 * Trust on first use: the first key seen for a host is pinned, later connections
 * must present the same fingerprint.
 */
class TofuHostKeyVerifier(
    private val settings: SettingsStore,
    private val onMismatch: (String) -> Unit,
) : HostKeyVerifier {

    override fun verify(hostname: String, port: Int, key: PublicKey): Boolean {
        val fingerprint = fingerprint(key)
        val pinned = settings.pinnedHostKey()
        if (pinned.isNullOrBlank()) {
            settings.setPinnedHostKey(fingerprint)
            return true
        }
        if (pinned == fingerprint) return true
        onMismatch("host key changed: $fingerprint")
        return false
    }

    override fun findExistingAlgorithms(hostname: String, port: Int): List<String> = emptyList()

    private fun fingerprint(key: PublicKey): String {
        val digest = MessageDigest.getInstance("SHA-256").digest(key.encoded)
        return "SHA256:" + digest.joinToString(":") { "%02x".format(it) }
    }
}
