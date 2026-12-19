package bd.sakibulhasan.justsay

import bd.sakibulhasan.justsay.core.ApiKeyPool
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class ApiKeyPoolTest {

    @Test
    fun maskKeyHidesSecretMiddle() {
        val fakeAq = "AQ.ExamplePlaceholderKey0001234"
        val fakeAiza = "AIzaSyExamplePlaceholder5678"

        val maskedAq = ApiKeyPool.maskKey(fakeAq)
        val maskedAiza = ApiKeyPool.maskKey(fakeAiza)

        assertTrue(maskedAq.startsWith("AQ.Exa"))
        assertTrue(maskedAq.endsWith("1234"))
        assertTrue(maskedAq.contains("••••"))

        assertTrue(maskedAiza.startsWith("AIzaSy"))
        assertTrue(maskedAiza.endsWith("5678"))
        assertEquals("", ApiKeyPool.maskKey("   "))
    }
}
