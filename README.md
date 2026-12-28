# 1by1

Fast, lightweight folder-based audio player for **Windows**, **Android**, and **Visual Studio**.

Inspired by the classic [1by1](https://mpesch3.de/1by1.html) directory audio player by Martin Pesch.

| Platform | Folder | Stack |
| --- | --- | --- |
| Windows | [`1by1Rust/`](1by1Rust/) | Rust + GPUI + rodio + symphonia + rustysynth |
| Android | [`1by1Android/`](1by1Android/) | Kotlin + Jetpack Compose + AndroidX Media3 |
| Visual Studio | [`1by1Rust/vsix/OneByOne.Vsix/`](1by1Rust/vsix/OneByOne.Vsix/) | VSIX extension hosting `1by1.exe` in a tool window |

## Highlights

- Direct folder browsing: play music straight from folders, no library import
- Animated cassette deck with tape spools that move with playback progress, and a per-track color
- 8 pure-vector cassette shells (Classic, ClearSmoke, GoldReel, SvemaVintage, TricolorC60, ChromeChevron, OvalWindow, MetalSunburst), picked per track with varied shell, label, and reel-hub colors
- 9 animated 2D vector dancers, selectable with a preview under Settings -> Display -> Animation
- No-repeat shuffle (Fisher-Yates shuffle bag) on Windows and Android
- 10-band parametric equalizer with independent speed and pitch control
- MIDI / SoundFont playback
- Full-page Track Details with ID3 tags and cover art
- 13 themes, English and Persian fonts, and UI zoom
- Windows SMTC and taskbar controls; Android Auto and Open-with support
- Visual Studio extension (`1by1.vsix`): embedded player with live Visual Studio theme sync and the VS environment font

## Download

Prebuilt binaries are on the [GitHub Releases](https://github.com/mehran-ghanizadeh/1by1/releases) page:

- `1by1.exe` — Windows
- `1by1.apk` — Android
- `1by1.vsix` — Visual Studio 2022 / Visual Studio 18

See [CHANGELOG.md](CHANGELOG.md) for the full release history.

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

### Visual Studio extension (`1by1Rust/vsix/OneByOne.Vsix`)

Build `1by1.exe` first, then build the extension project with MSBuild (Visual Studio 2022 or later). The extension packages `1by1.exe` and starts it with `--embed` inside a Visual Studio tool window.
