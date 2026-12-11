package remote.dafeiyu

internal object HostQualityPresets {
    val resolution = listOf(960, 1280, 1600, 1920, 2560, 3840)
    val fps = listOf(15, 24, 30, 45, 60, 90, 120)
    val bitrate = listOf(500, 1000, 2000, 4000, 6000, 8000, 12000, 20000, 35000, 50000)

    data class Quality(val width: Int, val height: Int, val fps: Int, val bitrate: Int)

    fun validDimension(value: Int?) = value != null && value in 2..7680 && value % 2 == 0

    fun resolve(
        resolutionPreset: Int?, fpsPreset: Int?, bitratePreset: Int?,
        customWidth: String, customHeight: String, customFps: String, customBitrate: String,
    ): Quality? {
        if (resolutionPreset != null && resolutionPreset !in resolution ||
            fpsPreset != null && fpsPreset !in fps ||
            bitratePreset != null && bitratePreset !in bitrate
        ) return null
        val width = resolutionPreset ?: customWidth.trim().toIntOrNull() ?: return null
        val height = resolutionPreset ?: customHeight.trim().toIntOrNull() ?: return null
        val frameRate = fpsPreset ?: customFps.trim().toIntOrNull() ?: return null
        val bitRate = bitratePreset ?: customBitrate.trim().toIntOrNull() ?: return null
        return if (validateHostQuality(width, height, frameRate, bitRate)) {
            Quality(width, height, frameRate, bitRate)
        } else null
    }
}
