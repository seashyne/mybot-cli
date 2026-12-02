package ai.mybot.android.util

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class DiffParserTest {
    @Test
    fun `classifies headers, hunks and body lines`() {
        val lines = DiffParser.parse(
            """
            --- src/main.rs
            +++ src/main.rs
            @@ edit 1 @@
            - old line
            + new line
            """.trimIndent(),
        )
        assertEquals(DiffKind.META, lines[0].kind)
        assertEquals(DiffKind.META, lines[1].kind)
        assertEquals(DiffKind.HUNK, lines[2].kind)
        assertEquals(DiffLine(DiffKind.DEL, "old line"), lines[3])
        assertEquals(DiffLine(DiffKind.ADD, "new line"), lines[4])
    }

    @Test
    fun `treats elided runs as notes rather than changes`() {
        val lines = DiffParser.parse("+ … (12 more added lines)\n- … (3 more removed lines)")
        assertEquals(DiffKind.NOTE, lines[0].kind)
        assertEquals(DiffKind.NOTE, lines[1].kind)
    }

    @Test
    fun `keeps unprefixed context as notes`() {
        val lines = DiffParser.parse("unchanged context")
        assertEquals(DiffLine(DiffKind.NOTE, "unchanged context"), lines.single())
    }

    @Test
    fun `counts added and removed lines`() {
        val lines = DiffParser.parse("+ a\n+ b\n- c\n context")
        assertEquals(2 to 1, DiffParser.counts(lines))
    }

    @Test
    fun `recognises diff previews`() {
        assertTrue(DiffParser.looksLikeDiff("--- a\n+++ a"))
        assertTrue(DiffParser.looksLikeDiff("@@ edit 1 @@"))
        assertFalse(DiffParser.looksLikeDiff("plain tool output"))
    }
}
