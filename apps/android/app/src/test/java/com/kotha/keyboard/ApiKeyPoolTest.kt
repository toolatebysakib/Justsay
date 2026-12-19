package com.kotha.keyboard

import com.kotha.keyboard.core.ApiKeyPool
import com.kotha.keyboard.core.ApiKeyPoolManager
import com.kotha.keyboard.core.InMemoryKeyPoolStorage
import com.kotha.keyboard.core.KeyFailureKind
import com.kotha.keyboard.core.KeyHealth
import com.kotha.keyboard.core.RotationStrategy
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ApiKeyPoolTest {

    @Test
    fun supportsFiveSlotsPersistsAndRotatesRoundRobin() {
        val storage = InMemoryKeyPoolStorage()
        val mgr = ApiKeyPoolManager(storage)
        mgr.setStrategy(RotationStrategy.ROUND_ROBIN)

        for (slot in 1..5) {
            mgr.setSlotKey(slot, "AQ.ExampleTestSlot${slot}KeyValue9999", "Key $slot", true)
        }
        assertEquals(5, mgr.configuredCount())

        // Reload from serialized storage to verify persistence
        val reloaded = ApiKeyPoolManager(storage)
        assertEquals(5, reloaded.configuredCount())
        assertEquals(RotationStrategy.ROUND_ROBIN, reloaded.strategy())

        val picked = (1..6).map { reloaded.selectNext(emptySet()).getOrThrow().first }
        assertEquals(listOf(1, 2, 3, 4, 5, 1), picked)
    }

    @Test
    fun priorityAndHealthiestRotationRespectFailuresAndBackoff() {
        val pool = ApiKeyPool(strategy = RotationStrategy.PRIORITY)
        pool.setSlotKey(1, "AQ.ExampleOne_0000000001")
        pool.setSlotKey(2, "AIzaExampleTwo_000000002")
        pool.setSlotKey(3, "AQ.ExampleThree_00000003")

        val t0 = 1_000_000L
        // Slot 1 invalid auth -> permanent INVALID until edited
        pool.recordFailure(1, KeyFailureKind.INVALID_AUTH, "403 Permission denied", t0)
        // Slot 2 rate limited -> 30s cooldown on 1st consecutive failure
        pool.recordFailure(2, KeyFailureKind.RATE_LIMITED, "429 Quota", t0)

        assertEquals(3, pool.selectNext(emptySet(), t0).getOrThrow().first)

        // After 35 seconds, slot 2 cooldown (30s) expires and priority returns slot 2
        val t35 = t0 + 35_000L
        assertEquals(2, pool.selectNext(emptySet(), t35).getOrThrow().first)

        // Second consecutive failure on slot 2 triggers 120s (2 minute) backoff
        pool.recordFailure(2, KeyFailureKind.TRANSIENT, "Timeout", t35)
        val infoAfter2 = pool.publicSummaries(t35).first { it.slot == 2 }
        assertEquals(KeyHealth.COOLDOWN, infoAfter2.health)
        assertEquals(120L, infoAfter2.cooldownRemainingSecs)

        // Third consecutive failure triggers 300s (5 minute) backoff
        val t160 = t35 + 125_000L
        pool.recordFailure(2, KeyFailureKind.TRANSIENT, "Timeout again", t160)
        val infoAfter3 = pool.publicSummaries(t160).first { it.slot == 2 }
        assertEquals(300L, infoAfter3.cooldownRemainingSecs)

        // Healthiest strategy prefers lowest latency healthy slot
        pool.strategy = RotationStrategy.HEALTHIEST
        pool.recordSuccess(3, 180L, t160)
        pool.setSlotKey(4, "AIzaExampleFour_00000004")
        pool.recordSuccess(4, 90L, t160)
        assertEquals(4, pool.selectNext(emptySet(), t160).getOrThrow().first)
    }

    @Test
    fun masksAndDetectsBothAqAndAizaFormatsSafely() {
        val aq = "AQ.Ab8RN6ExamplePlaceholder1234"
        val aiza = "AIzaSyExamplePlaceholder5678"

        val mAq = ApiKeyPool.maskApiKey(aq)
        assertTrue(mAq.startsWith("AQ.Ab8"))
        assertTrue(mAq.endsWith("1234"))
        assertFalse(mAq.contains("Placeholder"))
        assertEquals("AI Studio (AQ)", ApiKeyPool.detectKeyFormat(aq))

        val mAiza = ApiKeyPool.maskApiKey(aiza)
        assertTrue(mAiza.startsWith("AIzaSy"))
        assertTrue(mAiza.endsWith("5678"))
        assertFalse(mAiza.contains("Placeholder"))
        assertEquals("AI Studio (AIza)", ApiKeyPool.detectKeyFormat(aiza))

        assertEquals("••••••••", ApiKeyPool.maskApiKey("shortKey"))
        assertEquals("", ApiKeyPool.maskApiKey("   "))
        assertEquals("Empty", ApiKeyPool.detectKeyFormat(""))
    }
}
