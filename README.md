# 1by1

Fast, lightweight folder-based audio player for **Windows** and **Android**.

Inspired by the classic [1by1](https://mpesch3.de/1by1.html) directory audio player by Martin Pesch.

| Platform | Folder | Stack |
| --- | --- | --- |
| Windows | [`1by1Rust/`](1by1Rust/) | Rust + GPUI + rodio + symphonia + rustysynth |
| Android | [`1by1Android/`](1by1Android/) | Kotlin + Jetpack Compose + AndroidX Media3 |

## Highlights

- Direct folder browsing: play music straight from folders, no library import
- Animated cassette deck with tape spools that move with playback progress, and a per-track color
- 10-band parametric equalizer with independent speed and pitch control
- MIDI / SoundFont playback
- Full-page Track Details with ID3 tags and cover art
- 13 themes, English and Persian fonts, and UI zoom
- Windows SMTC and taskbar controls; Android Auto and Open-with support

## Download

Prebuilt binaries are on the [GitHub Releases](https://github.com/mehran-ghanizadeh/1by1/releases) page:

- `1by1.exe` — Windows
- `1by1.apk` — Android

## Build

### Windows (`1by1Rust`)

Requires a recent stable Rust toolchain (edition 2024) and the MSVC build tools.

```powershell
cd 1by1Rust
cargo build --release
```

The executable is written to `1by1Rust/target/release/1by1.exe`.

### Android (`1by1Android`)

Requires JDK 17 and the Android SDK (compile SDK 35). Create `local.properties` with your SDK path if it is not detected automatically:

```properties
sdk.dir=C\:\\Users\\<you>\\AppData\\Local\\Android\\Sdk
```

```powershell
cd 1by1Android
.\gradlew.bat assembleRelease
```

The APK is written to `1by1Android/app/build/outputs/apk/release/`.
