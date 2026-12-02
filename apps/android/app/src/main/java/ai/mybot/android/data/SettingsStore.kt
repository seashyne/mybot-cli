package ai.mybot.android.data

import android.content.Context
import android.content.SharedPreferences
import androidx.datastore.core.DataStore
import androidx.datastore.preferences.core.Preferences
import androidx.datastore.preferences.core.booleanPreferencesKey
import androidx.datastore.preferences.core.edit
import androidx.datastore.preferences.core.intPreferencesKey
import androidx.datastore.preferences.core.stringPreferencesKey
import androidx.datastore.preferences.preferencesDataStore
import androidx.security.crypto.EncryptedSharedPreferences
import androidx.security.crypto.MasterKey
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.map

private val Context.profileStore: DataStore<Preferences> by preferencesDataStore("profile")

enum class AuthMode { KEY, PASSWORD }

data class ConnectionProfile(
    val host: String = "",
    val port: Int = 22,
    val user: String = "",
    val authMode: AuthMode = AuthMode.KEY,
    val remoteHost: String = "127.0.0.1",
    val remotePort: Int = 8787,
    val localPort: Int = 18787,
    val useTunnel: Boolean = true,
)

/** Non-secret connection settings live in DataStore; secrets stay encrypted. */
class SettingsStore(context: Context) {
    private val app = context.applicationContext

    private val secrets: SharedPreferences by lazy {
        val key = MasterKey.Builder(app)
            .setKeyScheme(MasterKey.KeyScheme.AES256_GCM)
            .build()
        EncryptedSharedPreferences.create(
            app,
            "secrets",
            key,
            EncryptedSharedPreferences.PrefKeyEncryptionScheme.AES256_SIV,
            EncryptedSharedPreferences.PrefValueEncryptionScheme.AES256_GCM,
        )
    }

    val profile: Flow<ConnectionProfile> = app.profileStore.data.map { prefs ->
        ConnectionProfile(
            host = prefs[Keys.host] ?: "",
            port = prefs[Keys.port] ?: 22,
            user = prefs[Keys.user] ?: "",
            authMode = if (prefs[Keys.authMode] == AuthMode.PASSWORD.name) {
                AuthMode.PASSWORD
            } else {
                AuthMode.KEY
            },
            remoteHost = prefs[Keys.remoteHost] ?: "127.0.0.1",
            remotePort = prefs[Keys.remotePort] ?: 8787,
            localPort = prefs[Keys.localPort] ?: 18787,
            useTunnel = prefs[Keys.useTunnel] ?: true,
        )
    }

    suspend fun currentProfile(): ConnectionProfile = profile.first()

    suspend fun saveProfile(profile: ConnectionProfile) {
        app.profileStore.edit { prefs ->
            prefs[Keys.host] = profile.host
            prefs[Keys.port] = profile.port
            prefs[Keys.user] = profile.user
            prefs[Keys.authMode] = profile.authMode.name
            prefs[Keys.remoteHost] = profile.remoteHost
            prefs[Keys.remotePort] = profile.remotePort
            prefs[Keys.localPort] = profile.localPort
            prefs[Keys.useTunnel] = profile.useTunnel
        }
    }

    fun token(): String = secrets.getString(Keys.token, "").orEmpty()

    fun setToken(value: String) = secrets.edit().putString(Keys.token, value).apply()

    fun password(): String = secrets.getString(Keys.password, "").orEmpty()

    fun setPassword(value: String) = secrets.edit().putString(Keys.password, value).apply()

    fun privateKey(): String = secrets.getString(Keys.privateKey, "").orEmpty()

    fun setPrivateKey(value: String) = secrets.edit().putString(Keys.privateKey, value).apply()

    fun passphrase(): String = secrets.getString(Keys.passphrase, "").orEmpty()

    fun setPassphrase(value: String) = secrets.edit().putString(Keys.passphrase, value).apply()

    fun pinnedHostKey(): String? = secrets.getString(Keys.pinnedHostKey, null)

    fun setPinnedHostKey(value: String) = secrets.edit().putString(Keys.pinnedHostKey, value).apply()

    fun forgetHostKey() = secrets.edit().remove(Keys.pinnedHostKey).apply()

    private object Keys {
        val host = stringPreferencesKey("host")
        val port = intPreferencesKey("port")
        val user = stringPreferencesKey("user")
        val authMode = stringPreferencesKey("auth_mode")
        val remoteHost = stringPreferencesKey("remote_host")
        val remotePort = intPreferencesKey("remote_port")
        val localPort = intPreferencesKey("local_port")
        val useTunnel = booleanPreferencesKey("use_tunnel")

        const val token = "token"
        const val password = "password"
        const val privateKey = "private_key"
        const val passphrase = "passphrase"
        const val pinnedHostKey = "pinned_host_key"
    }
}
