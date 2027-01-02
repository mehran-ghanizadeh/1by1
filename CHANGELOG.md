# Changelog

All notable changes to [1by1](https://github.com/mehran-ghanizadeh/1by1) are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).
Dates are the GitHub release publication dates (Asia/Dubai, UTC+4).

## [v1.0.13] - 2027-01-02

### Changed

- Windows: The first time the Floating Cassette opens, it starts at the minimum cassette size (width 160), centered on the monitor of the normal window. After that, it restores the last floating size and position.
- Windows: Leaving the Floating Cassette restores the exact normal window size and position, including whether it was maximized (saved in the new `window_maximized` setting).
- Android: Version updated to 1.0.30 (versionCode 32).

### Fixed

- Windows: Fixed starting the app in floating mode overwriting the saved normal window size.
- Android: Playback errors now skip to the next track. If every file fails, playback stops and shows a message. A restored paused session stays paused.
- Android: Android Auto media callbacks and notification artwork loading no longer crash on exceptions.
- Android: Invalid durations and bitrates are sanitized. The app uses a fallback duration or an MP3 estimate, and shows no length if neither is available.
- Android: Fixed an overflow in the MIDI parser when reading corrupt chunk lengths.
- Android: Malformed ID3 TLEN tags no longer throw errors (`SafeExtractorsFactory`).

### Release assets

- `1by1.exe` — Windows standalone
- `1by1.apk` — Android v1.0.30
- `1by1.vsix` — Visual Studio 2022 / VS 18 Insiders

## [v1.0.12] - 2027-01-02

### Changed

- Windows, Visual Studio, and Android: Cassette reels now spin like a real cassette. Each reel's speed comes from the constant tape speed (4.76 cm/s) and the radius of the tape wound on that reel, so an almost empty reel turns at about 41 rpm and a full reel at about 18 rpm. At the start of a track the right reel spins fast and the left reel slowly; toward the end it is the other way round.
- Android: Version updated to 1.0.29 (versionCode 31).

### Fixed

- Windows and Visual Studio: Fixed a crash on every launch when the restored folder contained an MP3 whose Xing header declares 0 frames and was written by Lavf (for example `Moein-Termeho-Atlas-(Remix).mp3`). While the track list read track lengths at startup, the Symphonia MP3 reader subtracted the encoder delay from a zero frame count, which overflowed and aborted the app. Such decoder panics are now caught and treated as a decoder error, so the file opens through the Media Foundation fallback instead.
- Android: Fixed the MetalSunburst cassette label, which was drawn at the bottom over the trapezoid; it now uses the same label panel as Windows (Android 1.0.27).
- Android: Cassette models and reel-hub colors now use the same hash formulas and geometry as Windows, so a track gets the same model and color on both platforms (Android 1.0.28).
- Windows: Fixed the taskbar thumbnail appearing horizontally stretched on the first hover. The bitmap returned to Windows is now exactly the requested size, with the cassette centered on transparent padding.

### Release assets

- `1by1.exe` — Windows standalone
- `1by1.apk` — Android v1.0.29
- `1by1.vsix` — Visual Studio 2022 / VS 18 Insiders

## [v1.0.11] - 2026-12-29

### Added

- Windows and Visual Studio: The animation preview now shows the current track's dancer with the caption "Changes with each track".

### Changed

- Windows, Visual Studio, and Android: The `Settings -> Display -> Animation` dropdown now offers only `Cassette` and `Dancer`. `Dancer` selects one of the 9 dancers per track from a salted hash of the track content, independently of the cassette shell model, consistent with per-track cassette selection.
- Windows, Visual Studio, and Android: Previously saved individual-dancer settings automatically migrate to `Dancer`.
- Windows and Visual Studio: Dancer animations are decoded lazily in the background, loading only the selected dancer when needed.
- Android: Version updated to 1.0.26 (versionCode 28).

### Fixed

- Android: Fixed dancers appearing half outside the frame and stretched. The full 576x532 frame is now centered and scaled uniformly to fit, with the feet and shadow at the bottom of the stage, above the seek slider.

### Release assets

- `1by1.exe` — Windows standalone
- `1by1.apk` — Android v1.0.26
- `1by1.vsix` — Visual Studio 2022 / VS 18 Insiders

## [v1.0.10] - 2026-12-28

### Added

- Visual Studio extension (`1by1.vsix`) that hosts 1by1 inside a Visual Studio tool window through the embedded `--embed` mode.
  - Live Visual Studio theme sync (`VSColorTheme` + `ThemeChanged`).
  - English font is taken automatically from the Visual Studio Environment settings; the Persian font selector stays available.
  - No custom titlebar, no floating/fullscreen window, and no Pin-to-Top.
- 8 pure-vector cassette shells: Classic, ClearSmoke, GoldReel, SvemaVintage, TricolorC60 (with accent reel rings), ChromeChevron (with a 3D recessed shell groove), OvalWindow (smooth capsule window), and MetalSunburst.
  - The shell model is chosen deterministically per track, with shell and label color variety and 8 toothed reel hub colors.
- 9 animated 2D vector dancers, embedded on Windows and Android, with a `Settings -> Display -> Animation` selector and preview.
  - Speed-scaled animation and a soft ground shadow, with a clean seek/transport layout.
  - Portrait `1:2` floating dancer window on Windows.
- No-repeat shuffle: Fisher-Yates shuffle bag on both Windows and Android.

### Changed

- Streamlined Settings in VSIX mode: the Theme, English font, and Integration options are hidden.

### Fixed

- Fixed Windows scrollbar thumb dragging, and eliminated scroll lag on both platforms.

### Release assets

- `1by1.exe` — Windows standalone
- `1by1.apk` — Android v1.0.25
- `1by1.vsix` — Visual Studio 2022 / VS 18 Insiders

## [v1.0.9] - 2026-12-27

### Changed

- Android: the cassette reel spindle centres and the empty part of the central window are now fully transparent, exactly like the Windows version, so the app background shows through.
- Android: on narrow screens in the track list, the controls at the right edge are ordered, from the far right moving left: Mini Cassette, Repeat, Shuffle (left to right: Shuffle, Repeat, Mini Cassette).

Android versionName 1.0.9 (versionCode 11). The Windows build is unchanged from v1.0.8.

## [v1.0.8] - 2026-12-27

### Added

- Windows: full Symphonia codec set plus a Windows Media Foundation decoder fallback, skipping broken headers/data regardless of file extension, with equalizer, speed and seek preserved.
- Android: Media3 FFmpeg decoder fallback covering M4A (ALAC/AAC), stubborn MP3s, WMA, Opus, AC-3 and DTS, with extension-independent container sniffing.

### Changed

- Pure vector cassette on Windows and Android: a pixel-faithful traced vector cassette replaces the raster assets (`1by1Rust/assets/cassette.gif` and the Android `cassette_*.png` files, all removed).
  - Exact body curves, the wide ribbed trapezoid with its matched cast shadow, the full left and top inner bevel highlight, and delicate 6-tooth reels.
  - Windows: small-size softening and a compact mipmap remove the Moiré pattern on the tape band and the overly sharp look at small sizes.
- Hash-driven cassette colors: removed the manual `Cassette shell` setting from `Settings -> Display`; colors are always chosen automatically and deterministically from the file content hash. Older settings files still load.
  - 32 shell colors x 144 label colorways (with a contrast guard) x 10 classic magnetic tape colors (cream, brown, coffee, black, burgundy, cinnamon, dark orange, navy, dark gray, charcoal), identical on Windows and Android.
- Android settings: top tabs, including the `Application` tab with `Exit`; widened dropdowns, and right-aligned Equalizer / Shuffle / Repeat controls.

Android versionName 1.0.8 (versionCode 10).

## [v1.0.7] - 2026-12-27

Android-only release, Android v1.0.7 (versionCode 9).

### Added

- Pure vector cassette rendering across all views and notification artwork (all 5 raster cassette PNGs removed).
- VLC-grade FFmpeg audio decoder fallback (`org.jellyfin.media3:media3-ffmpeg-decoder:1.5.0+1`, `EXTENSION_RENDERER_MODE_ON`) covering ALAC/AAC in M4A, MP1/MP2/MP3, WMA, Opus, Vorbis, FLAC, AC-3/E-AC-3, DTS, plus tolerant CBR/index MP3 seeking and extension-independent container sniffing.

### Changed

- Settings sidebar converted to horizontal top tabs (Display, Font, Audio, Application); Integration renamed to Application with a new icon.
- Wider Colour theme & Cassette shell dropdowns, and right-aligned Shuffle & Repeat in cassette views.

> Note: `v1.0.6` (Android v1.0.6, versionCode 8) exists only as an unpublished draft release with no git tag. It contained the pure vector cassette and settings top-tab changes listed above, which were first published in v1.0.7 together with the FFmpeg fallback.

## [v1.0.5] - 2026-12-27

### Fixed

- Android: English and Persian font switching on real Android devices, by moving all 28 bundled static TTF fonts to `res/font/*.ttf` and loading them via standard `Font(R.font.*)` (`ResourceFont` / `ResourcesCompat.getFont`), avoiding Compose's `AndroidAssetFont` variation-axis fallback on static TTFs.
- Android: `AppText.kt` now respects an explicit per-element `fontFamily` in a single pass.
- Android: the Track Details back arrow now points left (`WinIcons.Back` and corrected `ic_w_chevron_left.xml`).

### Changed

- Android: added live per-font previews inside the Settings font dropdowns.
- Android: bumped `versionCode` to `6` for smoother in-place upgrades.
- Windows: no source changes since v1.0.4; the release includes the latest Windows binary with the v1.0.4 features.

## [v1.0.4] - 2026-12-27

### Added

- Windows and Android: persisted `Item height` setting (`50%`–`200%`, 5% steps) in `Settings -> Display`.
- Android: `Exit` button under `Integration` in Settings to fully stop playback, the service, and the app.

### Changed

- Windows and Android: replaced the `Display zoom` and `Item height` sliders with compact `[ − ]  100%  [ + ]` steppers + `Reset`.
- Windows: Track Details cover art now resizes dynamically with the window, capped strictly at `min(25% width, 512 px)`.
- Android: converted `Colour theme` and `Cassette shell` to compact swatch dropdowns.
- Android: right-aligned Equalizer header controls (Preset dropdown, Reset, Close) and capped Track Details cover art at `25%` width.
- Android: Back button behavior updated — a single Back navigates to the parent folder and is ignored at the storage root; a rapid double-Back within 450 ms closes the Activity while keeping background playback running.

### Fixed

- Android: English & Persian font switching across all screens using per-script font spans (`AppText.kt`), so Latin and Persian text immediately reflect the selected Settings fonts (including mixed titles).

## [v1.0.3] - 2026-12-27

### Added

- Windows: live-animated, transparent-background taskbar hover thumbnail with spinning reels/spools, cover art, progress bar, elapsed/total time badge, and native ClearType Unicode/Persian (`Segoe UI` / `Vazirmatn`) label text.
- Windows: 6-button taskbar thumbnail toolbar (Prev, Play/Pause, Stop, Next, Shuffle, Repeat).
- Android: `AMOLED black background` toggle in Settings.
- Android: media notification & lockscreen artwork option (`Cassette` vs `Album art`), optional animated lockscreen cassette view, and wired headset / Bluetooth auto-play & pause toggle.

### Changed

- Windows: lowered the floating cassette minimum width to `160 px` with balanced compact typography.
- Windows and Android: deterministic content-based track color hash, so the same song keeps the same shell & label colors across replays, renames, and both platforms.
- Windows and Android: cleaner cassette label (ruled lines removed, bolder title).
- Android: fullscreen/expanded cassette orientation support with the Orientation Lock toggle and a minimal-margin landscape layout.
- Android: direct multi-storage root browsing (removed the SAF picker), tighter list spacing, aligned FastScroller, and a responsive Shuffle/Repeat layout.

### Fixed

- Android: English/Persian font switching.
- Windows: full persistence of window position/size (normal & floating), view mode, and last track/position across launches.
- Android: view mode & playback session persistence across cold launches; ExoPlayer `WAKE_MODE_LOCAL` for uninterrupted screen-off playback; cached cassette draw bitmaps.

## [v1.0.2] - 2026-12-26

### Added

- Windows: frameless, transparent, always-on-top floating cassette-only view, opened from a dedicated titlebar button beside Pin to top.
  - Seek slider and transport controls (Prev, Play/Pause, Stop, Next, Shuffle, Repeat; no volume slider) are drawn on the cassette itself.
  - Drag the cassette body to move the floating window (direct Win32 drag); resize from edges and corners while keeping the cassette aspect ratio.
  - Leave the floating view with a double-click on the cassette body or Esc. Entering and leaving keep the current window position and size, and the previous Pin to top state is restored.
- Android: the expanded cassette view follows the device orientation (`SCREEN_ORIENTATION_SENSOR`).
- Android: monochrome Orientation Lock toggle that locks the current orientation (`SCREEN_ORIENTATION_LOCKED`) and unlocks it again.
- Android: landscape display-cutout padding.

### Changed

- Android: rotation is seamless (`configChanges` + `rememberSaveable`) without restarting playback or leaving the cassette view.

### Fixed

- Windows: playback lag when CPU usage rises — 4096-frame WASAPI buffer, MMCSS "Pro Audio" + TIME_CRITICAL audio callback, HIGHEST producer thread, throttled wake-ups and a power-of-two ring buffer.

## [v1.0.1] - 2026-12-26

### Added

- Windows: Pin to top — a new titlebar button that keeps the 1by1 window above other windows (remembered between sessions).
- Windows and Android: Cassette shell colors in `Settings > Display > Cassette shell` — `Random` (default, a new color per track) plus `Slate`, `Charcoal`, `Ivory`, `Cobalt`, `Burgundy`, `Forest`, `Amber` and `Smoke`, applied immediately.
- Windows and Android: soft drop shadow under the cassette in the expanded view; the status bar is hidden there.

### Changed

- Windows and Android: cassette borders and outlines now follow the chosen shell color in a darker shade.
- Windows: Settings on/off options (`Taskbar progress` and the Explorer context-menu items) now use sliding toggle switches.

## [v1.0.0] - 2026-12-26

Initial release of **1by1**, a fast, lightweight folder-based audio player for Windows (`1by1.exe`) and Android (`1by1.apk`).

### Added

- Direct folder browsing.
- Animated cassette deck with progress-driven tape spools and a per-track color.
- 10-band parametric equalizer with independent speed and pitch.
- MIDI / SoundFont playback.
- Full-page Track Details with ID3 tags and cover art.
- 13 themes, English and Persian fonts, and UI zoom.
- Windows SMTC and taskbar controls; Android Auto and Open-with support.

[v1.0.11]: https://github.com/mehran-ghanizadeh/1by1/releases/tag/v1.0.11
[v1.0.10]: https://github.com/mehran-ghanizadeh/1by1/releases/tag/v1.0.10
[v1.0.9]: https://github.com/mehran-ghanizadeh/1by1/releases/tag/v1.0.9
[v1.0.8]: https://github.com/mehran-ghanizadeh/1by1/releases/tag/v1.0.8
[v1.0.7]: https://github.com/mehran-ghanizadeh/1by1/releases/tag/v1.0.7
[v1.0.5]: https://github.com/mehran-ghanizadeh/1by1/releases/tag/v1.0.5
[v1.0.4]: https://github.com/mehran-ghanizadeh/1by1/releases/tag/v1.0.4
[v1.0.3]: https://github.com/mehran-ghanizadeh/1by1/releases/tag/v1.0.3
[v1.0.2]: https://github.com/mehran-ghanizadeh/1by1/releases/tag/v1.0.2
[v1.0.1]: https://github.com/mehran-ghanizadeh/1by1/releases/tag/v1.0.1
[v1.0.0]: https://github.com/mehran-ghanizadeh/1by1/releases/tag/v1.0.0
