package remote.dafeiyu

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class HostQualityPresetsTest {
    @Test fun defaultsMatchExistingHostConfiguration() {
        val width = RemoteService.DEFAULT_MAX_WIDTH
        val height = RemoteService.DEFAULT_MAX_HEIGHT
        val fps = RemoteService.DEFAULT_FPS
        val bitrate = RemoteService.DEFAULT_BITRATE_KBPS
        assertEquals(height, width)
        assertEquals(
            HostQualityPresets.Quality(width, height, fps, bitrate),
            HostQualityPresets.resolve(width, fps, bitrate, "", "", "", ""),
        )
    }

    @Test fun choicesAreIndependentAndHiddenDraftDoesNotOverridePreset() {
        assertEquals(
            HostQualityPresets.Quality(1920, 1920, 90, 6100),
            HostQualityPresets.resolve(1920, 90, null, "123", "", "garbage", "6100"),
        )
        assertEquals(
            HostQualityPresets.Quality(2560, 1440, 31, 4000),
            HostQualityPresets.resolve(null, null, 4000, "2560", "1440", " 31 ", "garbage"),
        )
    }

    @Test fun customRetainsOriginalRangeAndRejectsInvalidInputs() {
        assertEquals(
            HostQualityPresets.Quality(2, 7680, 1, 100),
            HostQualityPresets.resolve(null, null, null, "2", "7680", "1", "100"),
        )
        assertEquals(
            HostQualityPresets.Quality(7680, 2, 120, 100000),
            HostQualityPresets.resolve(null, null, null, "7680", "2", "120", "100000"),
        )
        assertNull(HostQualityPresets.resolve(null, 30, 4000, "1919", "1080", "", ""))
        assertNull(HostQualityPresets.resolve(null, 30, 4000, "", "1080", "", ""))
        assertNull(HostQualityPresets.resolve(1920, null, 4000, "", "", "121", ""))
        assertNull(HostQualityPresets.resolve(1920, 30, null, "", "", "", "99"))
        assertNull(HostQualityPresets.resolve(1920, 30, 7777, "", "", "", ""))
    }
}
