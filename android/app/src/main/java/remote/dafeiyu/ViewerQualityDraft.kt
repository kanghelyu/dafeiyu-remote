package remote.dafeiyu

/** Drafts are scoped to one confirmed native viewer session; this class never sends. */
internal class ViewerQualityDraft {
    enum class Field { WIDTH, HEIGHT, FPS, BITRATE }

    data class Quality(val width: Int, val height: Int, val fps: Int, val bitrate: Int) {
        companion object { val RESET = Quality(0, 0, 0, 0) }
    }

    sealed interface Request {
        data object Unavailable : Request
        data object Unchanged : Request
        data class Invalid(val field: Field) : Request
        data class Ready(val quality: Quality) : Request
    }

    private var token = 0L
    private var authorized = false
    private val edits = mutableMapOf<Field, String>()
    var reported: Quality? = null
        private set
    var lastQueued: Quality? = null
        private set
    val session: Long get() = token
    val editable: Boolean get() = token > 0 && authorized && reported != null

    fun openSession(token: Long) {
        require(token > 0)
        this.token = token
        authorized = false
        reported = null
        lastQueued = null
        edits.clear()
    }

    fun closeSession() {
        token = 0
        authorized = false
        reported = null
        lastQueued = null
        edits.clear()
    }

    fun authorization(session: Long, allowed: Boolean) {
        if (current(session)) {
            authorized = allowed
            if (!allowed) edits.clear()
        }
    }

    fun observe(session: Long, quality: Quality) {
        if (current(session) && valid(quality)) reported = quality
    }

    fun edit(field: Field, input: String) {
        if (editable) edits[field] = input
    }

    fun cancel() = edits.clear()

    fun keep(vararg fields: Field) {
        fields.forEach(edits::remove)
    }

    /** Use latest observed values for unedited fields, preserving nonpreset host settings. */
    fun prepareApply(): Request {
        val base = reported ?: return Request.Unavailable
        if (!editable) return Request.Unavailable
        if (edits.isEmpty()) return Request.Unchanged
        val values = Field.entries.associateWith { field ->
            if (edits.containsKey(field)) edits[field]?.trim()?.toIntOrNull() else base.value(field)
        }
        Field.entries.firstOrNull { !valid(it, values[it]) }?.let { return Request.Invalid(it) }
        val next = Quality(
            values.getValue(Field.WIDTH)!!, values.getValue(Field.HEIGHT)!!,
            values.getValue(Field.FPS)!!, values.getValue(Field.BITRATE)!!,
        )
        return if (next == base) Request.Unchanged else Request.Ready(next)
    }

    fun prepareReset(): Request = if (editable) Request.Ready(Quality.RESET) else Request.Unavailable

    /** Accepted local enqueue; the default preserves the existing draft-clearing contract. */
    fun queued(session: Long, quality: Quality, preserveEdits: Boolean = false) {
        if (current(session) && editable && (quality == Quality.RESET || valid(quality))) {
            lastQueued = quality
            if (!preserveEdits) edits.clear()
        }
    }

    /** The explicit action is snapshotted by the pacer; it has not been enqueued yet. */
    fun submitted(session: Long, quality: Quality) {
        if (current(session) && editable && (quality == Quality.RESET || valid(quality))) {
            edits.clear()
        }
    }

    private fun current(session: Long) = token > 0 && token == session
    private fun valid(quality: Quality) = Field.entries.all { valid(it, quality.value(it)) }

    private fun Quality.value(field: Field) = when (field) {
        Field.WIDTH -> width
        Field.HEIGHT -> height
        Field.FPS -> fps
        Field.BITRATE -> bitrate
    }

    private fun valid(field: Field, v: Int?) = when(field) {
        Field.WIDTH, Field.HEIGHT -> HostQualityPresets.validDimension(v)
        Field.FPS -> v != null && v in 1..120
        Field.BITRATE -> v != null && v in 100..100_000
    }
}
