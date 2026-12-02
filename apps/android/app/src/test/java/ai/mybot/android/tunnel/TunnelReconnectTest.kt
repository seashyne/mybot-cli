package ai.mybot.android.tunnel

import org.junit.Assert.assertEquals
import org.junit.Test

class TunnelReconnectTest {
    @Test
    fun `backoff doubles on each attempt`() {
        assertEquals(1_000L, TunnelReconnect.backoffMillis(1))
        assertEquals(2_000L, TunnelReconnect.backoffMillis(2))
        assertEquals(4_000L, TunnelReconnect.backoffMillis(3))
        assertEquals(8_000L, TunnelReconnect.backoffMillis(4))
        assertEquals(16_000L, TunnelReconnect.backoffMillis(5))
    }

    @Test
    fun `backoff is capped so later attempts never stall for long`() {
        assertEquals(30_000L, TunnelReconnect.backoffMillis(6))
        assertEquals(30_000L, TunnelReconnect.backoffMillis(20))
    }

    @Test
    fun `a non positive attempt waits for nothing`() {
        assertEquals(0L, TunnelReconnect.backoffMillis(0))
        assertEquals(0L, TunnelReconnect.backoffMillis(-3))
    }

    @Test
    fun `five attempts are made before giving up`() {
        assertEquals(5, TunnelReconnect.MAX_ATTEMPTS)
    }
}
