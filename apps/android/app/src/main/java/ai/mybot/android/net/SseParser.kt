package ai.mybot.android.net

/**
 * Minimal SSE frame assembler. The server sends `event: mybot` and a JSON
 * `data:` line per frame, plus `:` keep-alive comments every 15 seconds.
 */
class SseParser {
    private val data = StringBuilder()

    /** Returns the frame payload when [raw] completes a frame. */
    fun line(raw: String): String? {
        val line = raw.trimEnd('\r')
        if (line.isEmpty()) {
            if (data.isEmpty()) return null
            val frame = data.toString()
            data.setLength(0)
            return frame
        }
        if (line.startsWith(":")) return null
        if (line.startsWith("data:")) {
            if (data.isNotEmpty()) data.append('\n')
            data.append(line.removePrefix("data:").trimStart())
        }
        return null
    }
}
