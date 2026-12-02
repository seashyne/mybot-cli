package ai.mybot.android.net

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class SseParserTest {
    @Test
    fun `returns payload on the blank line that closes a frame`() {
        val parser = SseParser()
        assertNull(parser.line("event: mybot"))
        assertNull(parser.line("data: {\"type\":\"text_delta\"}"))
        assertEquals("{\"type\":\"text_delta\"}", parser.line(""))
    }

    @Test
    fun `joins multiple data lines with a newline`() {
        val parser = SseParser()
        parser.line("data: first")
        parser.line("data: second")
        assertEquals("first\nsecond", parser.line(""))
    }

    @Test
    fun `ignores comments and event names`() {
        val parser = SseParser()
        parser.line(": keep-alive")
        parser.line("event: mybot")
        parser.line("id: 3")
        assertNull(parser.line(""))
    }

    @Test
    fun `accepts CRLF line endings`() {
        val parser = SseParser()
        parser.line("data: {\"a\":1}\r")
        assertEquals("{\"a\":1}", parser.line("\r"))
    }

    @Test
    fun `starts a new frame after one was returned`() {
        val parser = SseParser()
        parser.line("data: one")
        assertEquals("one", parser.line(""))
        parser.line("data: two")
        assertEquals("two", parser.line(""))
    }

    @Test
    fun `strips the single space after data colon`() {
        val parser = SseParser()
        parser.line("data:{}")
        assertEquals("{}", parser.line(""))
    }
}
