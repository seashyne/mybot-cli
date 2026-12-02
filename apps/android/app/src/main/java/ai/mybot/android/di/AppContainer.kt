package ai.mybot.android.di

import ai.mybot.android.data.SettingsStore
import ai.mybot.android.net.MybotApi
import ai.mybot.android.net.TurnStreamer
import ai.mybot.android.service.TurnController
import ai.mybot.android.tunnel.SshTunnel
import ai.mybot.android.tunnel.TunnelConfigValidator
import android.content.Context
import java.util.concurrent.TimeUnit
import okhttp3.OkHttpClient

class AppContainer(context: Context) {
    val settings = SettingsStore(context)

    private val http: OkHttpClient = OkHttpClient.Builder()
        .connectTimeout(10, TimeUnit.SECONDS)
        .readTimeout(30, TimeUnit.SECONDS)
        .build()

    val api = MybotApi(settings, http)
    val streamer = TurnStreamer(settings)
    val tunnel = SshTunnel(context, settings)
    val turns = TurnController(context, api, streamer, settings)

    /** Connect the tunnel and check the credentials the UI needs. */
    suspend fun prepare(): Result<Unit> {
        val profile = settings.currentProfile()
        if (settings.token().isBlank()) {
            return Result.failure(IllegalStateException("mybot token is missing"))
        }
        if (profile.useTunnel) {
            val errors = TunnelConfigValidator.validate(profile)
            if (errors.isNotEmpty()) return Result.failure(IllegalStateException(errors.first()))
        }
        return tunnel.ensureConnected(profile)
    }

    suspend fun isConfigured(): Boolean {
        val profile = settings.currentProfile()
        if (settings.token().isBlank()) return false
        return if (profile.useTunnel) {
            profile.host.isNotBlank() && profile.user.isNotBlank()
        } else {
            profile.host.isNotBlank()
        }
    }
}
