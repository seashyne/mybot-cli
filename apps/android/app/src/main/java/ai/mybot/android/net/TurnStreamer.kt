package ai.mybot.android.net

import ai.mybot.android.data.SettingsStore
import java.util.concurrent.TimeUnit
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import okhttp3.Call
import okhttp3.Callback
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import okhttp3.Response

/**
 * Streams one turn. OkHttp's EventSource cannot POST a body, so the response is
 * read line by line on the dispatcher thread.
 */
class TurnStreamer(private val settings: SettingsStore) {
    private val client: OkHttpClient = OkHttpClient.Builder()
        .connectTimeout(15, TimeUnit.SECONDS)
        .readTimeout(0, TimeUnit.MILLISECONDS)
        .build()

    fun start(
        baseUrl: String,
        sessionId: String,
        input: String,
        onEvent: (StreamEvent) -> Unit,
        onEnd: (Throwable?) -> Unit,
    ): Call {
        val body = buildJsonObject { put("input", JsonPrimitive(input)) }
            .toString()
            .toRequestBody("application/json".toMediaType())
        val token = settings.token()
        val request = Request.Builder()
            .url("$baseUrl/api/sessions/$sessionId/turn")
            .post(body)
            .header("Accept", "text/event-stream")
            .apply { if (token.isNotBlank()) header("Authorization", "Bearer $token") }
            .build()

        val call = client.newCall(request)
        call.enqueue(object : Callback {
            override fun onFailure(call: Call, error: java.io.IOException) {
                onEnd(if (call.isCanceled()) null else error)
            }

            override fun onResponse(call: Call, response: Response) {
                response.use { result ->
                    if (!result.isSuccessful) {
                        val text = runCatching { result.body.string() }.getOrDefault("")
                        onEnd(ApiException(result.code, text.ifBlank { "turn failed" }))
                        return
                    }
                    val parser = SseParser()
                    try {
                        val source = result.body.source()
                        while (!call.isCanceled()) {
                            val line = source.readUtf8Line() ?: break
                            parser.line(line)?.let { data ->
                                EventJson.parse(data)?.let(onEvent)
                            }
                        }
                    } catch (error: Throwable) {
                        if (!call.isCanceled()) {
                            onEnd(error)
                            return
                        }
                    }
                    onEnd(null)
                }
            }
        })
        return call
    }
}
