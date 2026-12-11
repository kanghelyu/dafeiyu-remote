package remote.dafeiyu

import org.junit.Assert.*
import org.junit.Test
import remote.dafeiyu.ViewerQualityDraft.*

class ViewerQualityDraftTest {
    private val base = Quality(1366, 768, 37, 7333)

    private fun active() = ViewerQualityDraft().also {
        it.openSession(8)
        it.authorization(8, true)
        it.observe(8, base)
    }

    @Test fun singleEditsPreserveUntouchedHostFields() {
        val draft = active()
        draft.edit(Field.FPS, "90")
        assertEquals(Request.Ready(base.copy(fps = 90)), draft.prepareApply())
        draft.cancel()
        draft.edit(Field.BITRATE, "6000")
        assertEquals(Request.Ready(base.copy(bitrate = 6000)), draft.prepareApply())
    }

    @Test fun observationRebasesUntouchedFieldsWithoutAckOrDraftOverwrite() {
        val draft = active()
        draft.edit(Field.FPS, "60")
        val observed = base.copy(bitrate = 6111, fps = 41)
        draft.observe(8, observed)
        assertEquals(Request.Ready(observed.copy(fps = 60)), draft.prepareApply())
        assertNull(draft.lastQueued)
        assertEquals(observed, draft.reported)
    }

    @Test fun newSessionDiscardsOldEventsAndRequiresFreshAuthAndVideoConfig() {
        val draft = active()
        draft.openSession(9)
        draft.authorization(8, true)
        draft.observe(8, base)
        draft.edit(Field.FPS, "60")
        assertNull(draft.reported)
        assertEquals(Request.Unavailable, draft.prepareApply())
        draft.authorization(9, true)
        draft.observe(9, base)
        assertEquals(Request.Unchanged, draft.prepareApply())
        draft.closeSession()
        assertEquals(Request.Unavailable, draft.prepareReset())
    }

    @Test fun resetIsExplicitAndDoesNotPoisonDraftOrPretendToBeObserved() {
        val draft = active()
        draft.edit(Field.BITRATE, "bad")
        assertEquals(Request.Invalid(Field.BITRATE), draft.prepareApply())
        assertNull(draft.lastQueued)
        assertEquals(Request.Ready(Quality.RESET), draft.prepareReset())
        draft.queued(8, Quality.RESET)
        assertEquals(Quality.RESET, draft.lastQueued)
        assertEquals(base, draft.reported)
        draft.edit(Field.FPS, "73")
        assertEquals(Request.Ready(base.copy(fps = 73)), draft.prepareApply())
    }
}
