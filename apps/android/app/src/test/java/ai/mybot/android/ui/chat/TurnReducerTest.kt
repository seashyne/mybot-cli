package ai.mybot.android.ui.chat

import ai.mybot.android.net.StreamEvent
import ai.mybot.android.net.TodoItem
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class TurnReducerTest {
    private val started = TurnReducer.start(TurnUiState(), "s1")

    @Test
    fun `start opens a live turn`() {
        assertEquals("s1", started.sessionId)
        assertTrue(started.busy)
        assertEquals(LiveTurn(), started.live)
    }

    @Test
    fun `text and thinking deltas accumulate`() {
        val state = listOf(
            StreamEvent.TextDelta("Hel"),
            StreamEvent.TextDelta("lo"),
            StreamEvent.ThinkingDelta("why"),
        ).fold(started) { acc, event -> TurnReducer.apply(acc, event) }
        assertEquals("Hello", state.live?.text)
        assertEquals("why", state.live?.thinking)
    }

    @Test
    fun `tool lifecycle moves from queued to running to done`() {
        val called = TurnReducer.apply(
            started,
            StreamEvent.ToolCall(id = "t1", name = "read", summary = "src/main.rs"),
        )
        assertEquals(ToolStatus.QUEUED, called.live?.tools?.single()?.status)

        val running = TurnReducer.apply(called, StreamEvent.ToolStart("t1"))
        assertEquals(ToolStatus.RUNNING, running.live?.tools?.single()?.status)

        val done = TurnReducer.apply(
            running,
            StreamEvent.ToolEnd("t1", content = "file body"),
        )
        assertEquals(ToolStatus.DONE, done.live?.tools?.single()?.status)
        assertEquals("file body", done.live?.tools?.single()?.content)
    }

    @Test
    fun `failed tool end is marked as an error`() {
        val state = TurnReducer.apply(
            TurnReducer.apply(started, StreamEvent.ToolCall("t1", "bash")),
            StreamEvent.ToolEnd("t1", content = "boom", isError = true),
        )
        assertEquals(ToolStatus.ERROR, state.live?.tools?.single()?.status)
    }

    @Test
    fun `usage and todos are recorded`() {
        val state = TurnReducer.apply(
            TurnReducer.apply(started, StreamEvent.Usage(input = 12, output = 34)),
            StreamEvent.Todos(listOf(TodoItem("write tests", "in_progress"))),
        )
        assertEquals(12L, state.live?.usageIn)
        assertEquals(34L, state.live?.usageOut)
        assertEquals("write tests", state.todos.single().content)
    }

    @Test
    fun `approval is shown until the turn finishes`() {
        val pending = TurnReducer.apply(started, StreamEvent.Approval("a1", tool = "write"))
        assertEquals("a1", pending.approval?.id)
        assertNull(TurnReducer.finish(pending, null).approval)
        assertFalse(TurnReducer.finish(pending, null).busy)
    }

    @Test
    fun `failed event stops the turn with its message`() {
        val state = TurnReducer.apply(started, StreamEvent.Failed("provider offline"))
        assertFalse(state.busy)
        assertEquals("provider offline", state.error)
    }

    @Test
    fun `finish keeps an error the stream already reported`() {
        val failed = TurnReducer.apply(started, StreamEvent.StreamError("timeout"))
        assertEquals("timeout", TurnReducer.finish(failed, IllegalStateException("closed")).error)
    }

    @Test
    fun `model event updates the header model`() {
        val state = TurnReducer.apply(started, StreamEvent.Model("gpt-5"))
        assertEquals("gpt-5", state.model)
    }
}
