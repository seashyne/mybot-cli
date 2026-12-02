package ai.mybot.android.net

import ai.mybot.android.data.ConnectionProfile
import ai.mybot.android.data.SettingsStore
import java.io.IOException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import okhttp3.Response

class ApiException(val status: Int, message: String) : IOException(message)

class MybotApi(
    private val settings: SettingsStore,
    private val client: OkHttpClient,
) {
    private val jsonMedia = "application/json".toMediaType()

    fun baseUrl(profile: ConnectionProfile): String =
        if (profile.useTunnel) {
            "http://127.0.0.1:${profile.localPort}"
        } else {
            "http://${profile.host}:${profile.remotePort}"
        }

    suspend fun health(): Boolean = withContext(Dispatchers.IO) {
        runCatching {
            val response = client.newCall(
                Request.Builder().url("${baseUrl(settings.currentProfile())}/health").build(),
            ).execute()
            response.use { it.isSuccessful }
        }.getOrDefault(false)
    }

    suspend fun meta(): Meta = getJson("/api/meta")

    suspend fun listSessions(): List<SessionHeader> =
        getJson<SessionsEnvelope>("/api/sessions").sessions

    suspend fun listModels(): List<ProviderModels> =
        getJson<ProvidersEnvelope>("/api/models").providers

    suspend fun getSession(id: String): SessionDetail = getJson("/api/sessions/$id")

    suspend fun createSession(model: String?): CreatedSession {
        val body = buildJsonObject {
            if (!model.isNullOrBlank()) put("model", JsonPrimitive(model))
        }
        return postJson("/api/sessions", body)
    }

    suspend fun setModel(id: String, model: String): ModelChoice =
        postJson("/api/sessions/$id/model", buildJsonObject { put("model", JsonPrimitive(model)) })

    suspend fun answerApproval(id: String, decision: String) {
        postJson<JsonObject>(
            "/api/approvals/$id",
            buildJsonObject { put("decision", JsonPrimitive(decision)) },
        )
    }

    suspend fun cancelSession(id: String) {
        postJson<JsonObject>("/api/sessions/$id/cancel", buildJsonObject { })
    }

    private suspend inline fun <reified T> getJson(path: String): T = withContext(Dispatchers.IO) {
        val response = execute(Request.Builder().url(url(path)).get().build())
        response.use { decode(it) }
    }

    private suspend inline fun <reified T> postJson(
        path: String,
        body: JsonObject,
    ): T = withContext(Dispatchers.IO) {
        val request = Request.Builder()
            .url(url(path))
            .post(body.toString().toRequestBody(jsonMedia))
            .build()
        val response = execute(request)
        response.use { decode(it) }
    }

    private suspend fun url(path: String): String = baseUrl(settings.currentProfile()) + path

    private fun execute(request: Request): Response {
        val token = settings.token()
        val authorized = request.newBuilder().apply {
            if (token.isNotBlank()) header("Authorization", "Bearer $token")
            header("Accept", "application/json")
        }.build()
        val response = client.newCall(authorized).execute()
        if (!response.isSuccessful) {
            val text = runCatching { response.body.string() }.getOrDefault("")
            response.close()
            throw ApiException(response.code, errorMessage(response.code, text))
        }
        return response
    }

    private fun errorMessage(status: Int, body: String): String {
        val message = runCatching {
            WireJson.json.parseToJsonElement(body)
                .let { (it as? JsonObject)?.get("error") as? JsonPrimitive }
                ?.content
        }.getOrNull()
        return message?.takeIf { it.isNotBlank() }
            ?: when (status) {
                401 -> "token rejected"
                else -> "request failed with $status"
            }
    }

    private inline fun <reified T> decode(response: Response): T {
        val text = response.body.string()
        return WireJson.json.decodeFromString<T>(text)
    }
}
