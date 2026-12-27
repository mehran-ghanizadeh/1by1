package com.onebyone.player

import com.onebyone.player.audio.HeadsetAutoPlayStateMachine
import com.onebyone.player.audio.HeadsetAutoPlayStateMachine.RouteAction
import com.onebyone.player.model.NotificationArtworkMode
import com.onebyone.player.model.PlayerSettings
import com.onebyone.player.ui.cassette.NotificationArtworkSelector
import com.onebyone.player.ui.theme.OneByOneThemes
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class LockscreenNotificationAndHeadsetTest {

    @Test
    fun notificationArtworkMode_parsesAndFallsBackToCassette() {
        assertEquals(NotificationArtworkMode.CASSETTE, NotificationArtworkMode.fromStored("CASSETTE"))
        assertEquals(NotificationArtworkMode.ALBUM_ART, NotificationArtworkMode.fromStored("ALBUM_ART"))
        assertEquals(NotificationArtworkMode.ALBUM_ART, NotificationArtworkMode.fromStored("album_art"))
        assertEquals(NotificationArtworkMode.CASSETTE, NotificationArtworkMode.fromStored(null))
        assertEquals(NotificationArtworkMode.CASSETTE, NotificationArtworkMode.fromStored(""))
        assertEquals(NotificationArtworkMode.CASSETTE, NotificationArtworkMode.fromStored("unknown_value"))
    }

    @Test
    fun playerSettings_defaultsAndCopyRoundTrip() {
        val defaults = PlayerSettings()
        assertEquals(NotificationArtworkMode.CASSETTE, defaults.notificationArtwork)
        assertTrue(defaults.lockscreenCassette)
        assertTrue(defaults.headsetAutoPlay)
        assertFalse(defaults.amoledCassetteBg)

        val updated = defaults.copy(
            notificationArtwork = NotificationArtworkMode.ALBUM_ART,
            lockscreenCassette = false,
            headsetAutoPlay = false,
            amoledCassetteBg = true,
        )
        assertEquals(NotificationArtworkMode.ALBUM_ART, updated.notificationArtwork)
        assertFalse(updated.lockscreenCassette)
        assertFalse(updated.headsetAutoPlay)
        assertTrue(updated.amoledCassetteBg)
    }

    @Test
    fun notificationArtworkSelector_albumArtSkipsCassetteRender() {
        val cover = byteArrayOf(1, 2, 3, 4)
        var renderCalled = false
        val selected = NotificationArtworkSelector.selectArtworkBytes(
            mode = NotificationArtworkMode.ALBUM_ART,
            embeddedCover = cover,
            renderCassette = {
                renderCalled = true
                byteArrayOf(9, 9, 9)
            },
        )
        assertFalse(renderCalled)
        assertArrayEquals(cover, selected)
        assertEquals(NotificationArtworkSelector.Source.ALBUM_ART, NotificationArtworkSelector.resolveSource(NotificationArtworkMode.ALBUM_ART))
    }

    @Test
    fun notificationArtworkSelector_albumArtReturnsNullWhenNoCover() {
        assertNull(
            NotificationArtworkSelector.selectArtworkBytes(
                mode = NotificationArtworkMode.ALBUM_ART,
                embeddedCover = null,
                renderCassette = { byteArrayOf(9) },
            )
        )
        assertNull(
            NotificationArtworkSelector.selectArtworkBytes(
                mode = NotificationArtworkMode.ALBUM_ART,
                embeddedCover = ByteArray(0),
                renderCassette = { byteArrayOf(9) },
            )
        )
    }

    @Test
    fun notificationArtworkSelector_cassetteRendersAndFallsBackToCover() {
        val cover = byteArrayOf(1, 2, 3)
        val cassette = byteArrayOf(7, 8, 9, 10)
        val rendered = NotificationArtworkSelector.selectArtworkBytes(
            mode = NotificationArtworkMode.CASSETTE,
            embeddedCover = cover,
            renderCassette = { cassette },
        )
        assertArrayEquals(cassette, rendered)
        assertEquals(NotificationArtworkSelector.Source.CASSETTE, NotificationArtworkSelector.resolveSource(NotificationArtworkMode.CASSETTE))

        val fallback = NotificationArtworkSelector.selectArtworkBytes(
            mode = NotificationArtworkMode.CASSETTE,
            embeddedCover = cover,
            renderCassette = { null },
        )
        assertArrayEquals(cover, fallback)
    }

    @Test
    fun headsetClassifier_recognizesWiredUsbAndBluetoothOutputsOnly() {
        val externalTypes = listOf(
            HeadsetAutoPlayStateMachine.TYPE_WIRED_HEADSET,
            HeadsetAutoPlayStateMachine.TYPE_WIRED_HEADPHONES,
            HeadsetAutoPlayStateMachine.TYPE_USB_HEADSET,
            HeadsetAutoPlayStateMachine.TYPE_USB_DEVICE,
            HeadsetAutoPlayStateMachine.TYPE_BLUETOOTH_A2DP,
            HeadsetAutoPlayStateMachine.TYPE_BLUETOOTH_SCO,
            HeadsetAutoPlayStateMachine.TYPE_BLE_HEADSET,
            HeadsetAutoPlayStateMachine.TYPE_BLE_SPEAKER,
            HeadsetAutoPlayStateMachine.TYPE_BLE_BROADCAST,
        )
        for (t in externalTypes) {
            assertTrue("Expected type $t to be external", HeadsetAutoPlayStateMachine.isExternalAudioOutputType(t))
        }
        // Built-in earpiece (1), built-in speaker (2), built-in mic (15), telephony (18), unknown (0)
        for (t in listOf(0, 1, 2, 15, 18)) {
            assertFalse("Expected type $t to be internal/non-external", HeadsetAutoPlayStateMachine.isExternalAudioOutputType(t))
        }
    }

    @Test
    fun headsetStateMachine_initialSnapshotIgnoredThenConnectPlaysAndDisconnectPauses() {
        val sm = HeadsetAutoPlayStateMachine(enabled = true)
        sm.seedInitialDevices(listOf(101))

        // Immediate initial callback reporting already-connected device must NOT trigger PLAY.
        assertEquals(RouteAction.NONE, sm.onDevicesAdded(listOf(101)))
        assertEquals(1, sm.connectedCount())

        // Connecting a new Bluetooth headset triggers PLAY.
        assertEquals(RouteAction.PLAY, sm.onDevicesAdded(listOf(202)))
        assertEquals(2, sm.connectedCount())

        // Disconnecting one while another external device stays connected does NOT pause.
        assertEquals(RouteAction.NONE, sm.onDevicesRemoved(listOf(101)))
        assertEquals(1, sm.connectedCount())

        // Disconnecting the last external device triggers PAUSE.
        assertEquals(RouteAction.PAUSE, sm.onDevicesRemoved(listOf(202)))
        assertEquals(0, sm.connectedCount())

        // Reconnecting triggers PLAY again.
        assertEquals(RouteAction.PLAY, sm.onDevicesAdded(listOf(202)))
        assertEquals(RouteAction.PAUSE, sm.onBecomingNoisy())
    }

    @Test
    fun headsetStateMachine_disabledIgnoresConnectDisconnectAndNoisy() {
        val sm = HeadsetAutoPlayStateMachine(enabled = false)
        assertEquals(RouteAction.NONE, sm.onDevicesAdded(listOf(10)))
        assertEquals(1, sm.connectedCount())
        assertEquals(RouteAction.NONE, sm.onDevicesRemoved(listOf(10)))
        assertEquals(0, sm.connectedCount())
        assertEquals(RouteAction.NONE, sm.onBecomingNoisy())
    }

    @Test
    fun amoledOverridePalette_enforcesPureBlackAndPreservesAccent() {
        val lightOverride = LockscreenCassetteActivity.amoledOverridePalette(OneByOneThemes.LIGHT)
        assertEquals(0x000000, lightOverride.bgHex)
        assertTrue(lightOverride.isDark)
        assertEquals(OneByOneThemes.LIGHT.accentHex, lightOverride.accentHex)
    }
}
