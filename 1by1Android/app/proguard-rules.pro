# Keep Media3, custom AudioProcessor, MIDI/SF2, and FileProvider classes
-keep class com.onebyone.player.audio.** { *; }
-keep class androidx.core.content.FileProvider { *; }

# FFmpeg decoder extension: loaded reflectively by DefaultRenderersFactory, JNI binds by name
-keep class androidx.media3.decoder.ffmpeg.** { *; }
-keepclasseswithmembernames class * {
    native <methods>;
}
