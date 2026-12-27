package com.onebyone.player.audio

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.media.AudioDeviceCallback
import android.media.AudioDeviceInfo
import android.media.AudioManager
import android.os.Handler
import android.os.Looper
import androidx.core.content.ContextCompat

/**
 * Pure JVM-testable device classifier and connect/disconnect reaction state machine for
 * wired handsfree/headsets and Bluetooth audio devices.
 *
 * Uses exact [AudioDeviceInfo] integer constants so unit tests run cleanly on JVM and
 * API 31+ BLE constants never cause NoSuchFieldError on API 26-30.
 */
class HeadsetAutoPlayStateMachine(
    @Volatile var enabled: Boolean = true,
) {
    enum class RouteAction { NONE, PLAY, PAUSE }

    private val connectedExternalIds = LinkedHashSet<Int>()

    /** Records devices already connected at registration time without emitting any action. */
    @Synchronized
    fun seedInitialDevices(deviceIds: Collection<Int>) {
        connectedExternalIds.clear()
        connectedExternalIds.addAll(deviceIds)
    }

    /** Called when external headset/Bluetooth output devices are reported added. */
    @Synchronized
    fun onDevicesAdded(addedExternalIds: Collection<Int>): RouteAction {
        var hasNew = false
        for (id in addedExternalIds) {
            if (connectedExternalIds.add(id)) {
                hasNew = true
            }
        }
        return if (enabled && hasNew) RouteAction.PLAY else RouteAction.NONE
    }

    /** Called when external headset/Bluetooth output devices are reported removed. */
    @Synchronized
    fun onDevicesRemoved(removedExternalIds: Collection<Int>): RouteAction {
        var removedKnown = false
        for (id in removedExternalIds) {
            if (connectedExternalIds.remove(id)) {
                removedKnown = true
            }
        }
        return if (enabled && removedKnown && connectedExternalIds.isEmpty()) {
            RouteAction.PAUSE
        } else {
            RouteAction.NONE
        }
    }

    /** Called on ACTION_AUDIO_BECOMING_NOISY. */
    @Synchronized
    fun onBecomingNoisy(): RouteAction {
        return if (enabled) RouteAction.PAUSE else RouteAction.NONE
    }

    @Synchronized
    fun connectedCount(): Int = connectedExternalIds.size

    companion object {
        // Standard AudioDeviceInfo.TYPE_* values (API 23+)
        const val TYPE_WIRED_HEADSET = 3
        const val TYPE_WIRED_HEADPHONES = 4
        const val TYPE_BLUETOOTH_SCO = 7
        const val TYPE_BLUETOOTH_A2DP = 8
        const val TYPE_USB_DEVICE = 11
        const val TYPE_USB_HEADSET = 22
        // API 31+ BLE audio output types
        const val TYPE_BLE_HEADSET = 26
        const val TYPE_BLE_SPEAKER = 27
        const val TYPE_BLE_BROADCAST = 30

        fun isExternalAudioOutputType(deviceType: Int): Boolean = when (deviceType) {
            TYPE_WIRED_HEADSET,
            TYPE_WIRED_HEADPHONES,
            TYPE_USB_HEADSET,
            TYPE_USB_DEVICE,
            TYPE_BLUETOOTH_A2DP,
            TYPE_BLUETOOTH_SCO,
            TYPE_BLE_HEADSET,
            TYPE_BLE_SPEAKER,
            TYPE_BLE_BROADCAST,
            -> true
            else -> false
        }
    }
}

/**
 * Monitors wired headset/USB and Bluetooth audio output connect/disconnect events using
 * [AudioManager.registerAudioDeviceCallback] (API 23+, zero Bluetooth runtime permissions required)
 * plus [AudioManager.ACTION_AUDIO_BECOMING_NOISY].
 */
class AudioRouteMonitor(
    private val context: Context,
    initialEnabled: Boolean,
    private val onPlayRequested: () -> Unit,
    private val onPauseRequested: () -> Unit,
) {
    private val audioManager = context.getSystemService(Context.AUDIO_SERVICE) as AudioManager
    private val mainHandler = Handler(Looper.getMainLooper())
    private val stateMachine = HeadsetAutoPlayStateMachine(enabled = initialEnabled)
    private var registered = false

    private val deviceCallback = object : AudioDeviceCallback() {
        override fun onAudioDevicesAdded(addedDevices: Array<out AudioDeviceInfo>) {
            val externalIds = addedDevices
                .filter { it.isSink && HeadsetAutoPlayStateMachine.isExternalAudioOutputType(it.type) }
                .map { it.id }
            if (externalIds.isEmpty()) return
            if (stateMachine.onDevicesAdded(externalIds) == HeadsetAutoPlayStateMachine.RouteAction.PLAY) {
                onPlayRequested()
            }
        }

        override fun onAudioDevicesRemoved(removedDevices: Array<out AudioDeviceInfo>) {
            val externalIds = removedDevices
                .filter { it.isSink && HeadsetAutoPlayStateMachine.isExternalAudioOutputType(it.type) }
                .map { it.id }
            if (externalIds.isEmpty()) return
            if (stateMachine.onDevicesRemoved(externalIds) == HeadsetAutoPlayStateMachine.RouteAction.PAUSE) {
                onPauseRequested()
            }
        }
    }

    private val noisyReceiver = object : BroadcastReceiver() {
        override fun onReceive(ctx: Context?, intent: Intent?) {
            if (intent?.action == AudioManager.ACTION_AUDIO_BECOMING_NOISY) {
                if (stateMachine.onBecomingNoisy() == HeadsetAutoPlayStateMachine.RouteAction.PAUSE) {
                    onPauseRequested()
                }
            }
        }
    }

    fun register() {
        if (registered) return
        registered = true
        // Snapshot currently connected external outputs first so the immediate initial
        // onAudioDevicesAdded callback does NOT falsely auto-play.
        val initialIds = try {
            audioManager.getDevices(AudioManager.GET_DEVICES_OUTPUTS)
                .filter { it.isSink && HeadsetAutoPlayStateMachine.isExternalAudioOutputType(it.type) }
                .map { it.id }
        } catch (_: Throwable) {
            emptyList()
        }
        stateMachine.seedInitialDevices(initialIds)
        audioManager.registerAudioDeviceCallback(deviceCallback, mainHandler)
        ContextCompat.registerReceiver(
            context,
            noisyReceiver,
            IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY),
            ContextCompat.RECEIVER_EXPORTED,
        )
    }

    fun setEnabled(enabled: Boolean) {
        stateMachine.enabled = enabled
    }

    fun unregister() {
        if (!registered) return
        registered = false
        runCatching { audioManager.unregisterAudioDeviceCallback(deviceCallback) }
        runCatching { context.unregisterReceiver(noisyReceiver) }
    }
}
