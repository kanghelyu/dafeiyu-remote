package remote.dafeiyu

import remote.dafeiyu.ViewerQualityDraft.Quality

/**
 * Pure spacing seam for viewer quality controls.
 *
 * Observed on the loopback fixture: two controls sent back-to-back produced
 * controls=2 errors=1, while 1250 ms local waits produced controls=3 errors=0.
 * The host keeps one `last_quality_request` instant per authenticated session and
 * silently ignores any request less than 1 s after the previous accepted one.
 *
 * Consequences encoded here:
 *  - pacing starts when the client accepts an enqueue, never when the host's
 *    video-config ack arrives, so a fast ack cannot shorten the window;
 *  - only the latest explicitly submitted action is held, and it is snapshotted,
 *    so later draft edits cannot change what will be sent;
 *  - delivery is the caller's job: this class never retries and exposes
 *    [canDeliver] so session/permission/epoch loss drops rather than replays.
 *
 * Clock limitation: 1250 ms is a local monotonic gap. It is larger than the host's
 * 1 s window, but it cannot prove the host-side gap if both requests are delayed
 * and delivered in one network burst. With the ordered control stream and immediate
 * writes, the observed rapid failure is the local spacing above; this seam removes
 * that cause without weakening host auth/throttling.
 */
internal class ViewerQualityPacer(private val intervalMs: Long = MIN_INTERVAL_MS) {
    init {
        require(intervalMs > 0)
    }

    data class Pending(
        val session: Long,
        val epoch: Long,
        val quality: Quality,
        val submittedAtMs: Long,
        val sendAtMs: Long,
    )

    sealed interface Plan {
        data class Now(
            val session: Long,
            val epoch: Long,
            val quality: Quality,
            val atMs: Long,
        ) : Plan

        data class Later(
            val session: Long,
            val epoch: Long,
            val quality: Quality,
            val sendAtMs: Long,
            val remainingMs: Long,
        ) : Plan
    }

    var epoch: Long = 0L
        private set
    var lastAcceptedAtMs: Long? = null
        private set
    var lastAcceptedSession: Long = 0L
        private set
    var pending: Pending? = null
        private set

    /**
     * Decide whether an explicit action may be submitted now or must wait.
     *
     * [nowMs] must be monotonic. A backward jump cannot grant an early send; it is
     * treated conservatively as still inside the window.
     */
    fun plan(nowMs: Long, session: Long, quality: Quality): Plan {
        if (session != lastAcceptedSession) {
            lastAcceptedAtMs = null
            lastAcceptedSession = session
            pending = null
        }
        val last = lastAcceptedAtMs
        if (last == null || nowMs - last >= intervalMs) {
            // A newer explicit action supersedes a due-but-not-yet-flushed one.
            pending = null
            return Plan.Now(session, epoch, quality, nowMs)
        }
        val sendAt = last + intervalMs
        pending = Pending(session, epoch, quality, nowMs, sendAt)
        return Plan.Later(session, epoch, quality, sendAt, sendAt - nowMs)
    }

    /** Record an enqueue the native side accepted for [session]. */
    fun markAccepted(nowMs: Long, session: Long) {
        if (session != lastAcceptedSession) pending = null
        lastAcceptedAtMs = nowMs
        lastAcceptedSession = session
    }

    /** The pending action whose window has elapsed, or null. */
    fun due(nowMs: Long): Pending? = pending?.takeIf { it.epoch == epoch && nowMs >= it.sendAtMs }

    /** Consume [entry] exactly once, if it is still the current pending action. */
    fun take(entry: Pending): Boolean {
        if (pending !== entry || entry.epoch != epoch) return false
        pending = null
        return true
    }

    /** Drop the pending action without sending it. */
    fun discard(): Pending? = pending.also { pending = null }

    /** New session or disconnect: invalidate callbacks and forget old spacing. */
    fun reset() {
        epoch++
        lastAcceptedAtMs = null
        lastAcceptedSession = 0L
        pending = null
    }

    /**
     * Final gate immediately before enqueueing a due action. A lost permission,
     * changed session/generation, or closed draft must drop the action, not retry.
     */
    fun canDeliver(entry: Pending, session: Long, draftSession: Long, allowed: Boolean): Boolean =
        entry.epoch == epoch &&
            entry.session == session &&
            session == draftSession &&
            allowed

    companion object {
        /** Host throttles a second control within 1 s; 250 ms covers local scheduling. */
        const val MIN_INTERVAL_MS = 1_250L
    }
}
