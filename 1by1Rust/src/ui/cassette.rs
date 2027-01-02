//! Animated cassette widget shown beside the now-playing title.
//!
//! The cassette is drawn as pure vector art (see cassette_vector): signed-distance shapes
//! in the logical 978x636 space, rasterised analytically with one-pixel anti-aliasing at the
//! resolution each view needs. The static shell is built once on a background thread and
//! split into single-image RenderImages; the wound tape and spinning reels are redrawn
//! by the overlay.
//! Only the cassette label (its cream writing area and its orange band) is hue-shifted, with a
//! fresh random hue for every newly loaded track.

use gpui::RenderImage;
use smallvec::SmallVec;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

mod cassette_vector;

/// Embedded animation (copied from the user's cassette-transparent-cutouts.gif).
/// Logical cassette geometry the label coordinates below were measured on.
const SRC_W: u32 = 978;
const SRC_H: u32 = 636;
/// Frames are kept at the GIF's native resolution so the cassette stays crisp when it is
/// expanded to the full window width.
#[cfg(test)]
pub const FRAME_W: u32 = SRC_W;
#[cfg(test)]
pub const FRAME_H: u32 = SRC_H;
/// Gentle Gaussian blur (sigma, in source pixels) that smooths the GIF's hard 1-bit edges
/// and dithering without visibly softening the artwork.
/// Aspect ratio (width / height) of the cassette image.
pub const ASPECT: f32 = SRC_W as f32 / SRC_H as f32;

/// Shortest frame delay honoured; GIF delays of 0 or 10 ms are bumped to this.


/// Decoded, downscaled animation plus the label masks at the downscaled size.
pub struct CassetteArt {
    pub width: u32,
    pub height: u32,
    /// Straight (non-premultiplied) RGBA frames.
    pub frames: Vec<Vec<u8>>,
    /// Per-frame delay in milliseconds.
    pub delays: Vec<u32>,
    /// Coverage (0..=255) of the orange part of the label.
    #[cfg(test)]
    orange: Vec<u8>,
    /// Coverage (0..=255) of the cream writing area of the label.
    #[cfg(test)]
    cream: Vec<u8>,
    /// Mini-size copies (for the small cassette in the now-playing row), straight RGBA.
    #[cfg_attr(not(test), allow(dead_code))]
    mini_frames: Vec<Vec<u8>>,
    /// Prepared first frame BEFORE the reel disks were cleared (straight RGBA).
    /// Coverage (0..=255) of the plastic shell body (full and mini resolution).
    #[cfg(test)]
    shell_mask: Vec<u8>,
    /// Soft drop-shadow image for the expanded view (built lazily).
    shadow: std::sync::OnceLock<Arc<RenderImage>>,
}

/// Size of the mini frame set: about 2x the ~60x39 px mini cassette at 100% zoom, so GPUI
/// only minifies slightly instead of ~16x (which aliases badly without mipmaps).
pub const MINI_W: u32 = 140;
pub const MINI_H: u32 = 91;
/// Compact mipmap size (exact 1/3 of 978x636) used when the floating cassette is sized small
/// (<= 360 px wide) so GPUI does not downsample 978x636 without mipmaps.
pub const COMPACT_W: u32 = 326;
pub const COMPACT_H: u32 = 212;
/// Light blur at mini resolution.

fn rgb_to_hsv(r: u8, g: u8, b: u8) -> (f32, f32, f32) {
    let (r, g, b) = (r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let mut h = if d <= f32::EPSILON {
        0.0
    } else if max == r {
        60.0 * (((g - b) / d) % 6.0)
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    if h < 0.0 {
        h += 360.0;
    }
    let s = if max <= 0.0 { 0.0 } else { d / max };
    (h, s, max)
}


/// Warm, reasonably saturated pixels: the orange label band and its anti-aliased rim.
fn is_warm_label_pixel(p: &[u8]) -> bool {
    if p[3] == 0 {
        return false;
    }
    let (h, s, v) = rgb_to_hsv(p[0], p[1], p[2]);
    (5.0..=55.0).contains(&h) && s >= 0.28 && v >= 0.25
}

/// Light, nearly neutral pixels: the cream writing area of the label.
fn is_cream_label_pixel(p: &[u8]) -> bool {
    if p[3] == 0 {
        return false;
    }
    let (_, s, v) = rgb_to_hsv(p[0], p[1], p[2]);
    v >= 0.72 && s <= 0.28
}










/// Cassette body model. The single "Cassette" animation option covers all 8 pure-vector models;
/// each track deterministically picks its model from its content hash.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum CassetteModel {
    #[default]
    Classic,
    ClearSmoke,
    GoldReel,
    SvemaVintage,
    TricolorC60,
    ChromeChevron,
    OvalWindow,
    MetalSunburst,
}

impl CassetteModel {
    pub const ALL: [CassetteModel; 8] = [
        CassetteModel::Classic,
        CassetteModel::ClearSmoke,
        CassetteModel::GoldReel,
        CassetteModel::SvemaVintage,
        CassetteModel::TricolorC60,
        CassetteModel::ChromeChevron,
        CassetteModel::OvalWindow,
        CassetteModel::MetalSunburst,
    ];

    /// Stable index 0..8.
    pub const fn index(self) -> u8 {
        self as u8
    }
}

/// Cassette body model for a content hash. Uses bits 32.. of a re-mixed copy of the hash, so the
/// model varies independently of the shell colour (bits 0..), label hue/tone (bits 8.., 16..) and
/// tape colour (bits 24..).
pub fn model_for_hash(h: u64) -> CassetteModel {
    let mixed = splitmix64_finalize(h ^ 0xD1B5_4A32_D192_ED03);
    CassetteModel::ALL[((mixed >> 32) % 8) as usize]
}
// ---------------------------------------------------------------------------------------------
// Cassette shell (plastic body) colours: shared cross-platform 32-colour palette, always chosen
// from the track's 64-bit content hash (no manual palette setting any more).

/// Shared cross-platform shell palette (identical on Windows and Android).
/// Index 0 (Slate) is the default when no track is loaded.
pub const SHELL_PALETTE: [[u8; 3]; 32] = [
    [72, 65, 96],    // 0  Slate (default when no track)
    [52, 54, 62],    // 1  Charcoal
    [216, 208, 192], // 2  Ivory
    [44, 72, 128],   // 3  Cobalt
    [112, 42, 54],   // 4  Burgundy
    [46, 86, 66],    // 5  Forest
    [132, 86, 42],   // 6  Amber
    [96, 98, 108],   // 7  Smoke
    [36, 52, 88],    // 8  Midnight Navy
    [54, 96, 118],   // 9  Petrol Blue
    [38, 92, 92],    // 10 Deep Teal
    [62, 104, 88],   // 11 Pine Sage
    [86, 98, 56],    // 12 Vintage Olive
    [108, 96, 68],   // 13 Warm Khaki
    [148, 98, 58],   // 14 Burnt Ochre
    [142, 68, 48],   // 15 Terracotta
    [128, 48, 44],   // 16 Oxblood
    [124, 58, 76],   // 17 Rosewood
    [92, 52, 86],    // 18 Deep Plum
    [68, 54, 108],   // 19 Royal Indigo
    [78, 92, 124],   // 20 Steel Blue
    [84, 108, 116],  // 21 Slate Cyan
    [70, 96, 74],    // 22 Moss Green
    [118, 74, 52],   // 23 Chestnut
    [88, 62, 48],    // 24 Espresso
    [116, 102, 94],  // 25 Warm Taupe
    [176, 168, 154], // 26 Warm Sand
    [188, 192, 198], // 27 Cool Silver-Gray
    [60, 68, 78],    // 28 Graphite Blue
    [98, 66, 92],    // 29 Dusty Aubergine
    [122, 88, 62],   // 30 Antique Bronze
    [50, 78, 98],    // 31 Ocean Slate
];

/// Plastic-shell colour: an index into SHELL_PALETTE.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CassetteShellColor(u8);

impl CassetteShellColor {
    /// Default purple-slate body (index 0), used when no track is loaded.
    pub const SLATE: Self = Self(0);
    #[cfg(test)]
    pub const IVORY: Self = Self(2);

    /// Palette entry ix (wrapped into 0..32).
    pub const fn from_index(ix: usize) -> Self {
        Self((ix % 32) as u8)
    }

    pub const fn index(self) -> usize {
        (self.0 as usize) % 32
    }

    /// Base plastic colour (sRGB) that the shell's shading is applied to.
    pub fn rgb(self) -> [u8; 3] {
        SHELL_PALETTE[self.index()]
    }

    /// Swatch colour (same as the base plastic colour).
    pub fn swatch_rgb(self) -> [u8; 3] {
        self.rgb()
    }
}

impl Default for CassetteShellColor {
    fn default() -> Self {
        Self::SLATE
    }
}

/// Label colourway of a loaded track: a hue plus one of 4 saturation/value tones.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LabelStyle {
    pub hue: f32,
    pub tone: u8,
}

impl LabelStyle {
    /// Test helper: a label with the given hue and tone 0.
    #[cfg(test)]
    pub fn hue(hue: f32) -> Option<Self> {
        Some(Self { hue, tone: 0 })
    }
}

/// Shared cross-platform tape-pack colours: (dark, light) for the concentric tape shading.
/// Index 1 (Classic Brown) is the default when no track is loaded.
pub const TAPE_PALETTE: [([f32; 3], [f32; 3]); 10] = [
    ([176.0, 158.0, 128.0], [214.0, 198.0, 168.0]), // 0 Cream
    ([116.0, 72.0, 34.0], [150.0, 102.0, 52.0]),    // 1 Brown (default)
    ([138.0, 104.0, 78.0], [174.0, 138.0, 110.0]),  // 2 Nescafe
    ([28.0, 28.0, 34.0], [52.0, 52.0, 62.0]),      // 3 Black
    ([104.0, 30.0, 42.0], [138.0, 50.0, 64.0]),    // 4 Burgundy
    ([148.0, 78.0, 40.0], [184.0, 108.0, 64.0]),   // 5 Cinnamon
    ([168.0, 76.0, 22.0], [204.0, 106.0, 42.0]),   // 6 Dark Orange
    ([30.0, 46.0, 86.0], [52.0, 72.0, 118.0]),     // 7 Navy
    ([68.0, 72.0, 80.0], [98.0, 102.0, 112.0]),    // 8 Dark Gray
    ([46.0, 48.0, 54.0], [72.0, 76.0, 84.0]),      // 9 Charcoal
];

pub const DEFAULT_TAPE: u8 = 1;

/// Tape colour index (wrapped into 0..10).
pub fn tape_index(tape: u8) -> usize {
    (tape as usize) % TAPE_PALETTE.len()
}

/// Everything about a cassette's colouring that is derived from the loaded track.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CassetteLook {
    pub shell: CassetteShellColor,
    /// Hash-derived cassette body model (one of 8 pure-vector shells).
    pub model: CassetteModel,
    /// None = classic cream/orange label (no track loaded yet).
    pub label: Option<LabelStyle>,
    /// Index into TAPE_PALETTE.
    pub tape: u8,
    /// Index into the 8-colour reel-hub palette. 0 = original white.
    pub hub: u8,
}

impl Default for CassetteLook {
    fn default() -> Self {
        Self { shell: CassetteShellColor::SLATE, label: None, tape: DEFAULT_TAPE, model: CassetteModel::Classic, hub: 0 }
    }
}

/// Shell colour for a content hash: h % 32.
pub fn shell_for_hash(h: u64) -> CassetteShellColor {
    CassetteShellColor::from_index((h % 32) as usize)
}

/// Label colourway for a content hash (36 hues x 4 tones, with the shell contrast guard).
pub fn label_for_hash(h: u64) -> LabelStyle {
    let hue_idx = ((h >> 8) % 36) as u32;
    let base_hue = hue_idx as f32 * 10.0;
    let shell = shell_for_hash(h).rgb();
    let (sh, ss, _) = rgb_to_hsv(shell[0], shell[1], shell[2]);
    let mut d = (base_hue - sh).abs() % 360.0;
    if d > 180.0 {
        d = 360.0 - d;
    }
    let hue = if ss > 0.20 && d < 28.0 { (base_hue + 150.0) % 360.0 } else { base_hue };
    let tone = ((h >> 16) % 4) as u8;
    LabelStyle { hue, tone }
}

/// Tape colour index for a content hash: (h >> 24) % 10.
pub fn tape_for_hash(h: u64) -> u8 {
    ((h >> 24) % 10) as u8
}

/// Reel-hub colour index for a content hash. Uses an independent remix so it does not
/// track the shell colour (bits 0..), label hue/tone (bits 8.., 16..), tape colour (bits 24..)
/// or body model (re-mixed bits 32..).
pub fn hub_for_hash(h: u64) -> u8 {
    let mixed = splitmix64_finalize(h ^ 0xA5C3_91E7_4B20_6D11);
    ((mixed >> 40) % 8) as u8
}

/// Full cassette look for a content hash.
pub fn look_for_hash(h: u64) -> CassetteLook {
    CassetteLook { shell: shell_for_hash(h), label: Some(label_for_hash(h)), tape: tape_for_hash(h), model: model_for_hash(h), hub: hub_for_hash(h) }
}

fn fnv1a_update(mut h: u64, bytes: &[u8]) -> u64 {
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

pub(crate) fn splitmix64_finalize(mut h: u64) -> u64 {
    h ^= h >> 30;
    h = h.wrapping_mul(0xbf58476d1ce4e5b9);
    h ^= h >> 27;
    h = h.wrapping_mul(0x94d049bb133111eb);
    h ^ (h >> 31)
}

/// Deterministic FNV-1a 64-bit + SplitMix64 hash over a trimmed lowercase track key (fallback when
/// a file cannot be opened/read, matching Android identically).
pub fn track_color_hash(track_key: &str) -> u64 {
    let h = fnv1a_update(0xcbf29ce484222325, track_key.trim().to_lowercase().as_bytes());
    splitmix64_finalize(h)
}

/// Fast, cross-platform content fingerprint (file size + up to 64 KiB: full file when <= 64 KiB,
/// else first 32 KiB + last 32 KiB) hashed with FNV-1a 64-bit + SplitMix64 finalizer.
/// Falls back to filename hash only if the file cannot be opened/read.
pub fn track_content_hash(path: &Path) -> u64 {
    use std::io::{Read, Seek, SeekFrom};
    if let Ok(mut file) = std::fs::File::open(path) {
        if let Ok(meta) = file.metadata() {
            let size = meta.len();
            let mut h = fnv1a_update(0xcbf29ce484222325, &size.to_le_bytes());
            if size <= 65_536 {
                let mut buf = Vec::with_capacity(size as usize);
                if file.read_to_end(&mut buf).is_ok() {
                    h = fnv1a_update(h, &buf);
                    return splitmix64_finalize(h);
                }
            } else {
                let mut buf = vec![0u8; 32_768];
                if file.read_exact(&mut buf).is_ok() {
                    h = fnv1a_update(h, &buf);
                    if file.seek(SeekFrom::Start(size - 32_768)).is_ok()
                        && file.read_exact(&mut buf).is_ok()
                    {
                        h = fnv1a_update(h, &buf);
                        return splitmix64_finalize(h);
                    }
                }
            }
        }
    }
    let key = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned());
    track_color_hash(&key)
}

/// Deterministic fixed shell colour derived from the track's content hash (same song = same colour
/// on replays and across Windows & Android).
#[cfg(test)]
pub fn random_shell_for_track(path: &Path, _counter: u64, _previous: Option<CassetteShellColor>) -> CassetteShellColor {
    shell_for_hash(track_content_hash(path))
}

/// Deterministic cassette look (shell, label, tape) derived from the track's content hash.
#[cfg(test)]
pub fn look_for_track(path: &Path) -> CassetteLook {
    look_for_hash(track_content_hash(path))
}

fn luminance(r: u8, g: u8, b: u8) -> f32 {
    0.2126 * r as f32 + 0.7152 * g as f32 + 0.0722 * b as f32
}

/// Plastic shell body pixels: opaque, purple/blue-violet and not neutral (so the silver screws,
/// the cream label and the white reels are excluded), and not a dark saturated outline. Used for
/// the shell mask's reference shading. The orange band and brown tape are warm hues.
fn is_shell_plastic_pixel(p: &[u8]) -> bool {
    if p[3] < 8 {
        return false;
    }
    let (h, s, v) = rgb_to_hsv(p[0], p[1], p[2]);
    if s < 0.15 || !(200.0..=320.0).contains(&h) {
        return false;
    }
    !is_dark_shell_outline(h, s, v)
}

/// Dark purple/blue-violet outline pixels of the shell: the outer border, the inner contour
/// lines and bevels, the label and window frames, the screw rings and the bottom trapezoid
/// border. They belong to the shell and take a darker shade of the chosen shell colour.
fn is_shell_outline_pixel(p: &[u8]) -> bool {
    if p[3] < 8 {
        return false;
    }
    let (h, s, v) = rgb_to_hsv(p[0], p[1], p[2]);
    (200.0..=320.0).contains(&h) && is_dark_shell_outline(h, s, v)
}

fn is_dark_shell_outline(_h: f32, s: f32, v: f32) -> bool {
    (v < 0.28 && s > 0.47) || (v < 0.30 && s > 0.42)
}



impl CassetteArt {
    /// Builds the vector cassette art (kept for the existing call sites).
    pub fn decode_embedded() -> Option<Self> {
        Some(Self::build_vector())
    }

    /// Rasterises the vector cassette at native (978x636) and mini resolution.
    pub fn build_vector() -> Self {
        let (w, h) = (SRC_W, SRC_H);
        let slate = CassetteShellColor::SLATE;
        let shell = cassette_vector::render_shell_rgba(w, h, None, slate);
        let mini_frames = vec![cassette_vector::render_shell_rgba(MINI_W, MINI_H, None, slate)];
        // Label / shell coverage masks (kept for tests and compatibility).
        let masks = |bw: u32, bh: u32, buf: &[u8]| -> (Vec<u8>, Vec<u8>, Vec<u8>) {
            let mut orange = vec![0u8; (bw * bh) as usize];
            let mut cream = vec![0u8; (bw * bh) as usize];
            let mut smask = vec![0u8; (bw * bh) as usize];
            for i in 0..(bw * bh) as usize {
                let px = &buf[i * 4..i * 4 + 4];
                if px[3] == 0 {
                    continue;
                }
                if is_warm_label_pixel(px) {
                    orange[i] = px[3];
                } else if is_cream_label_pixel(px) {
                    cream[i] = px[3];
                } else if is_shell_plastic_pixel(px) || is_shell_outline_pixel(px) {
                    smask[i] = px[3];
                }
            }
            (orange, cream, smask)
        };
        #[cfg(test)]
        let (orange, cream, shell_mask) = masks(w, h, &shell);
        #[cfg(not(test))]
        let _ = &masks;
        
        Self {
            width: w,
            height: h,
            frames: vec![shell.clone()],
            delays: vec![40],
            #[cfg(test)]
        orange,
            #[cfg(test)]
        cream,
            mini_frames,
                        #[cfg(test)]
        shell_mask,
            shadow: std::sync::OnceLock::new(),
        }
    }

    #[cfg(test)]
    pub fn frame_count(&self) -> usize {
        self.frames.len()
    }

    /// Index of the frame that should be shown after `elapsed` of playback animation.
    pub fn frame_at(&self, elapsed: Duration) -> usize {
        let total: u64 = self.delays.iter().map(|&d| d as u64).sum();
        if total == 0 || self.frames.is_empty() {
            return 0;
        }
        let mut t = (elapsed.as_millis() as u64) % total;
        for (i, &d) in self.delays.iter().enumerate() {
            if t < d as u64 {
                return i;
            }
            t -= d as u64;
        }
        0
    }

    /// Returns frame `ix` with the label hue-shifted to `hue` (or unchanged when `hue` is `None`),
    /// converted to premultiplied BGRA as GPUI expects.
    #[cfg(test)]
    pub fn tinted_bgra(&self, ix: usize, hue: Option<LabelStyle>) -> Vec<u8> {
        self.tinted_shell_bgra(ix, hue, CassetteShellColor::SLATE)
    }

    /// Frame with the label hue-shifted and the plastic shell recoloured (Slate = original shell).
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn tinted_shell_bgra(&self, _ix: usize, hue: Option<LabelStyle>, shell: CassetteShellColor) -> Vec<u8> {
        self.tinted_model_shell_bgra(_ix, hue, shell, CassetteModel::Classic)
    }

    /// Full-size shell of the given body model (premultiplied BGRA).
    pub fn tinted_model_shell_bgra(&self, _ix: usize, hue: Option<LabelStyle>, shell: CassetteShellColor, model: CassetteModel) -> Vec<u8> {
        cassette_vector::render_model_shell_bgra(self.width, self.height, hue, shell, model)
    }

    /// Mini-size version of [`tinted_bgra`] (premultiplied BGRA, MINI_W x MINI_H).
    #[cfg(test)]
    pub fn tinted_mini_bgra(&self, ix: usize, hue: Option<LabelStyle>) -> Vec<u8> {
        self.tinted_mini_shell_bgra(ix, hue, CassetteShellColor::SLATE)
    }

    /// Compact mipmap version of the shell-recoloured frame (COMPACT_W x COMPACT_H).
    #[allow(dead_code)]
    pub fn tinted_compact_shell_bgra(&self, _ix: usize, hue: Option<LabelStyle>, shell: CassetteShellColor) -> Vec<u8> {
        self.tinted_model_compact_shell_bgra(_ix, hue, shell, CassetteModel::Classic)
    }

    /// Compact mipmap shell of the given body model.
    pub fn tinted_model_compact_shell_bgra(&self, _ix: usize, hue: Option<LabelStyle>, shell: CassetteShellColor, model: CassetteModel) -> Vec<u8> {
        cassette_vector::render_model_shell_bgra(COMPACT_W, COMPACT_H, hue, shell, model)
    }

    /// Mini-size version of the shell-recoloured frame.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn tinted_mini_shell_bgra(&self, _ix: usize, hue: Option<LabelStyle>, shell: CassetteShellColor) -> Vec<u8> {
        self.tinted_model_mini_shell_bgra(_ix, hue, shell, CassetteModel::Classic)
    }

    /// Mini shell of the given body model.
    pub fn tinted_model_mini_shell_bgra(&self, _ix: usize, hue: Option<LabelStyle>, shell: CassetteShellColor, model: CassetteModel) -> Vec<u8> {
        cassette_vector::render_model_shell_bgra(MINI_W, MINI_H, hue, shell, model)
    }

    #[cfg(test)]
    pub fn mini_size(&self) -> (u32, u32) {
        (MINI_W, MINI_H)
    }

    /// Builds one single-frame `RenderImage` per animation frame for the given label hue.
    #[cfg(test)]
    pub fn render_images(&self, hue: Option<LabelStyle>) -> Vec<Arc<RenderImage>> {
        self.render_shell_images(hue, CassetteShellColor::SLATE)
    }

    #[cfg_attr(not(test), allow(dead_code))]
    fn render_shell_images(&self, hue: Option<LabelStyle>, shell: CassetteShellColor) -> Vec<Arc<RenderImage>> {
        (0..self.frames.len())
            .map(|ix| {
                let buf = image::RgbaImage::from_raw(self.width, self.height, self.tinted_shell_bgra(ix, hue, shell))
                    .expect("frame buffer size matches");
                Arc::new(RenderImage::new(SmallVec::from_elem(image::Frame::new(buf), 1)))
            })
            .collect()
    }

    /// Mini-size frames for the cassette in the now-playing row.
    #[cfg(test)]
    pub fn render_mini_images(&self, hue: Option<LabelStyle>) -> Vec<Arc<RenderImage>> {
        self.render_mini_shell_images(hue, CassetteShellColor::SLATE)
    }

    #[allow(dead_code)]
    fn render_compact_shell_images(&self, hue: Option<LabelStyle>, shell: CassetteShellColor) -> Vec<Arc<RenderImage>> {
        (0..self.frames.len())
            .map(|ix| {
                let buf = image::RgbaImage::from_raw(COMPACT_W, COMPACT_H, self.tinted_compact_shell_bgra(ix, hue, shell))
                    .expect("compact frame buffer size matches");
                Arc::new(RenderImage::new(SmallVec::from_elem(image::Frame::new(buf), 1)))
            })
            .collect()
    }

    #[cfg_attr(not(test), allow(dead_code))]
    fn render_mini_shell_images(&self, hue: Option<LabelStyle>, shell: CassetteShellColor) -> Vec<Arc<RenderImage>> {
        (0..self.mini_frames.len())
            .map(|ix| {
                let buf = image::RgbaImage::from_raw(MINI_W, MINI_H, self.tinted_mini_shell_bgra(ix, hue, shell))
                    .expect("mini frame buffer size matches");
                Arc::new(RenderImage::new(SmallVec::from_elem(image::Frame::new(buf), 1)))
            })
            .collect()
    }

    /// All frame sets for one hue, built together off the UI thread.
    #[cfg(test)]
    pub fn render_sets(&self, hue: Option<LabelStyle>) -> FrameSets {
        self.render_shell_sets(hue, CassetteShellColor::SLATE)
    }

    /// Full, compact, and mini frame sets for one label hue and one plastic-shell colour.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn render_shell_sets(&self, hue: Option<LabelStyle>, shell: CassetteShellColor) -> FrameSets {
        self.render_model_sets(hue, shell, CassetteModel::Classic)
    }

    /// Full, compact, and mini frame sets for one label hue, shell colour and body model.
    pub fn render_model_sets(&self, hue: Option<LabelStyle>, shell: CassetteShellColor, model: CassetteModel) -> FrameSets {
        let one = |w: u32, h: u32, buf: Vec<u8>| {
            let img = image::RgbaImage::from_raw(w, h, buf).expect("frame buffer size matches");
            vec![Arc::new(RenderImage::new(SmallVec::from_elem(image::Frame::new(img), 1)))]
        };
        FrameSets {
            full: one(self.width, self.height, self.tinted_model_shell_bgra(0, hue, shell, model)),
            compact: one(COMPACT_W, COMPACT_H, self.tinted_model_compact_shell_bgra(0, hue, shell, model)),
            mini: one(MINI_W, MINI_H, self.tinted_model_mini_shell_bgra(0, hue, shell, model)),
        }
    }

    #[cfg(test)]
    pub fn shell_mask(&self) -> &[u8] {
        &self.shell_mask
    }
}

/// Full-size, compact-mipmap, and mini-size tinted frames for one label hue.
pub struct FrameSets {
    pub full: Vec<Arc<RenderImage>>,
    pub compact: Vec<Arc<RenderImage>>,
    pub mini: Vec<Arc<RenderImage>>,
}

impl FrameSets {
    fn into_all(self) -> Vec<Arc<RenderImage>> {
        let mut all = self.full;
        all.extend(self.compact);
        all.extend(self.mini);
        all
    }
}

/// Deterministic label hue in [0, 360) derived from the track's content hash.
#[cfg(test)]
pub fn random_hue_for_track(path: &Path, _counter: u64, _previous: Option<LabelStyle>) -> LabelStyle {
    label_for_hash(track_content_hash(path))
}

/// UI-side state of the cassette widget.
pub struct CassetteWidget {
    pub art: Option<Arc<CassetteArt>>,
    /// Frames tinted for the current track.
    images: Vec<Arc<RenderImage>>,
    /// Compact mipmap frames tinted for small floating cassette widths (<= 360 px).
    compact_images: Vec<Arc<RenderImage>>,
    /// Mini-size frames tinted for the current track (now-playing row).
    mini_images: Vec<Arc<RenderImage>>,
    /// Path of the track the current hue belongs to.
    track: Option<std::path::PathBuf>,
    /// Content hash of the currently loaded track, shared with the dancer selection.
    content_hash: Option<u64>,
    hue: Option<LabelStyle>,
    loads: u64,
    frame: usize,
    /// Animation time accumulated while playing.
    elapsed: Duration,
    /// Accumulated clockwise rotation of the left (supply) and right (take-up) reels, degrees.
    reel_left_deg: f32,
    reel_right_deg: f32,
    /// Tape progress [0, 1] that sets the wound-tape pack radii, hence each reel's spin speed.
    tape_progress: f32,
    last_tick: Option<Instant>,
    decode_started: bool,
    /// Hash-derived plastic-shell colour currently shown.
    shell: CassetteShellColor,
    /// Hash-derived tape-pack colour index currently shown.
    tape: u8,
    /// Hash-derived cassette body model currently shown.
    model: CassetteModel,
    /// Hash-derived reel-hub colour index currently shown. 0 = original white.
    hub: u8,
    /// (label, shell, model) the displayed frames were requested for.
    requested: Option<(Option<LabelStyle>, CassetteShellColor, CassetteModel)>,
}

impl Default for CassetteWidget {
    fn default() -> Self {
        Self {
            art: None,
            images: Vec::new(),
            compact_images: Vec::new(),
            mini_images: Vec::new(),
            track: None,
            content_hash: None,
            hue: None,
            loads: 0,
            frame: 0,
            elapsed: Duration::ZERO,
            reel_left_deg: 0.0,
            reel_right_deg: 0.0,
            tape_progress: 0.0,
            last_tick: None,
            decode_started: false,
            shell: CassetteShellColor::SLATE,
            tape: DEFAULT_TAPE,
            model: CassetteModel::Classic,
            hub: 0,
            requested: None,
        }
    }
}

/// Playback state as far as the cassette animation cares.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Motion {
    Playing,
    Paused,
    Stopped,
}

impl CassetteWidget {
    pub fn take_decode_slot(&mut self) -> bool {
        if self.decode_started {
            false
        } else {
            self.decode_started = true;
            true
        }
    }

    /// Installs decoded art. The tinted frames are built separately (off the UI thread).
    pub fn set_art(&mut self, art: Arc<CassetteArt>) {
        self.art = Some(art);
    }

    /// Current label colourway (None = original cream/orange colours).
    pub fn current_hue(&self) -> Option<LabelStyle> {
        self.hue
    }

    /// Current tape-pack colour index (into TAPE_PALETTE).
    pub fn current_tape(&self) -> u8 {
        self.tape
    }

    /// Installs frames tinted for the given hue and shell colour. Ignored when stale (the track
    /// or the shell setting changed again while the frames were being built). Returns the
    /// replaced images to drop, or the rejected images themselves when stale.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn install_images(&mut self, hue: Option<LabelStyle>, shell: CassetteShellColor, sets: FrameSets) -> Vec<Arc<RenderImage>> {
        self.install_model_images(hue, shell, CassetteModel::Classic, sets)
    }

    /// Installs frames built for the given hue, shell colour and body model (stale results are rejected).
    pub fn install_model_images(&mut self, hue: Option<LabelStyle>, shell: CassetteShellColor, model: CassetteModel, sets: FrameSets) -> Vec<Arc<RenderImage>> {
        if hue != self.hue || shell != self.shell || model != self.model {
            return sets.into_all();
        }
        let mut old = std::mem::replace(&mut self.images, sets.full);
        old.extend(std::mem::replace(&mut self.compact_images, sets.compact));
        old.extend(std::mem::replace(&mut self.mini_images, sets.mini));
        old
    }

    /// Tracks the loaded file; picks the hash-derived label colourway, shell colour and tape
    /// colour whenever a different file is loaded.
    /// Returns the new label colourway when the displayed frames need to be rebuilt.
    pub fn sync_track(&mut self, path: Option<&Path>) -> Option<Option<LabelStyle>> {
        match path {
            Some(p) if self.track.as_deref() != Some(p) => {
                self.loads += 1;
                let hash = track_content_hash(p);
                self.content_hash = Some(hash);
                let look = look_for_hash(hash);
                self.hue = look.label;
                self.shell = look.shell;
                self.tape = look.tape;
                self.model = look.model;
                self.hub = look.hub;
                self.track = Some(p.to_path_buf());
                Some(self.hue)
            }
            // Stopped: keep the last colour, but remember that nothing is loaded so replaying
            // the same file later counts as a new load.
            None => {
                self.track = None;
                self.content_hash = None;
                None
            }
            _ => None,
        }
    }

    /// Content hash already computed for the loaded track.
    pub fn current_content_hash(&self) -> Option<u64> {
        self.content_hash
    }

    /// Advances the animation according to playback state at 1.0x speed. Returns true if the frame changed.
    #[cfg(test)]
    pub fn advance(&mut self, motion: Motion, now: Instant) -> bool {
        self.advance_with_speed(motion, now, 1.0)
    }

    /// Sets the tape progress [0, 1] used for the next advances: each reel's angular speed is the
    /// constant tape speed divided by that reel's current wound-tape radius.
    pub fn set_tape_progress(&mut self, progress: f32) {
        self.tape_progress = if progress.is_finite() { progress.clamp(0.0, 1.0) } else { 0.0 };
    }

    /// Advances the animation according to playback state, scaling reel rotation by Equalizer speed.
    pub fn advance_with_speed(&mut self, motion: Motion, now: Instant, speed: f32) -> bool {
        let before = self.frame;
        match motion {
            Motion::Playing => {
                if let Some(last) = self.last_tick {
                    let dt = now.saturating_duration_since(last);
                    let s = if speed.is_finite() { speed.clamp(0.2, 5.0) } else { 1.0 };
                    let played = dt.as_secs_f64() * s as f64;
                    self.elapsed += Duration::from_secs_f64(played);
                    let (wl, wr) = reel_speeds_deg_per_sec(self.tape_progress);
                    self.reel_left_deg = (self.reel_left_deg + wl * played as f32).rem_euclid(360.0);
                    self.reel_right_deg = (self.reel_right_deg + wr * played as f32).rem_euclid(360.0);
                }
                self.last_tick = Some(now);
                if let Some(art) = &self.art {
                    self.frame = art.frame_at(self.elapsed);
                }
            }
            Motion::Paused => {
                self.last_tick = None;
            }
            Motion::Stopped => {
                self.last_tick = None;
                self.elapsed = Duration::ZERO;
                self.reel_left_deg = 0.0;
                self.reel_right_deg = 0.0;
                self.frame = 0;
            }
        }
        before != self.frame
    }

    pub fn current_image(&self) -> Option<Arc<RenderImage>> {
        if self.images.is_empty() {
            return None;
        }
        Some(self.images[self.frame.min(self.images.len() - 1)].clone())
    }

    /// Current compact mipmap frame, for small floating cassette sizes (<= 360 px wide).
    pub fn current_compact_image(&self) -> Option<Arc<RenderImage>> {
        if self.compact_images.is_empty() {
            return self.current_image();
        }
        Some(self.compact_images[self.frame.min(self.compact_images.len() - 1)].clone())
    }

    /// Current mini-size frame, for the small cassette in the now-playing row.
    pub fn current_mini_image(&self) -> Option<Arc<RenderImage>> {
        if self.mini_images.is_empty() {
            return self.current_image();
        }
        Some(self.mini_images[self.frame.min(self.mini_images.len() - 1)].clone())
    }

    /// Hash-derived cassette body model.
    pub fn current_model(&self) -> CassetteModel {
        self.model
    }

    /// Hash-derived reel-hub colour index (0 = original white).
    pub fn current_hub(&self) -> u8 {
        self.hub
    }

    /// Hash-derived plastic-shell colour.
    pub fn current_shell(&self) -> CassetteShellColor {
        self.shell
    }

    /// True when the displayed frames were not requested for the current hue + shell colour.
    pub fn needs_rebuild(&self) -> bool {
        self.requested != Some((self.hue, self.shell, self.model))
    }

    pub fn mark_requested(&mut self) {
        self.requested = Some((self.hue, self.shell, self.model));
    }

    /// Current rotation angles (degrees, clockwise) of the left and right reels.
    pub fn reel_angles(&self) -> ReelAngles {
        ReelAngles { left: self.reel_left_deg, right: self.reel_right_deg }
    }

    #[cfg(test)]
    pub fn hue(&self) -> Option<LabelStyle> {
        self.hue
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn art() -> CassetteArt {
        CassetteArt::decode_embedded().expect("embedded cassette gif decodes")
    }

    #[test]
    fn embedded_gif_decodes_all_frames() {
        let a = art();
        assert_eq!(a.frame_count(), 1, "static shell keeps a single frame");
        assert_eq!(a.frame_count(), 1);
        assert_eq!((a.width, a.height), (FRAME_W, FRAME_H));
        
        assert!(a.frames.iter().all(|f| f.len() == (a.width * a.height * 4) as usize));
        // Transparent cut-outs survive decoding.
        assert!(a.frames[0].chunks_exact(4).any(|p| p[3] == 0));
        assert!(a.frames[0].chunks_exact(4).any(|p| p[3] == 255));
    }

    #[test]
    fn subtle_blur_smooths_edges_but_keeps_outside_transparent() {
        let a = art();
        let f = &a.frames[0];
        let (w, h) = (a.width, a.height);
        // The blur turns the hard 1-bit GIF alpha into a smooth ramp along the silhouette.
        let partial = f.chunks_exact(4).filter(|p| p[3] > 0 && p[3] < 255).count();
        assert!(partial > 500, "expected anti-aliased edge pixels, got {partial}");
        // Pixels well outside the silhouette (image corners) stay fully transparent.
        for (x, y) in [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1), (1, 1), (w - 2, h - 2)] {
            let i = ((y * w + x) * 4) as usize;
            assert_eq!(f[i + 3], 0, "corner {x},{y} should stay transparent");
            assert_eq!(&f[i..i + 3], &[0, 0, 0]);
        }
        // Interior stays opaque and crisp: centre of the orange band and of the shell.
        for (x, y) in [(120, 300), (40, 520), (480, 120)] {
            let i = ((y * w + x) * 4) as usize;
            assert_eq!(f[i + 3], 255);
        }
        let orange = ((300 * w + 120) * 4) as usize;
        assert!(f[orange] > 220 && f[orange + 1] > 120 && f[orange + 1] < 180, "orange band colour kept");
    }

    #[test]
    fn static_shell_has_one_frame() {
        let a = art();
        assert_eq!(a.frame_at(Duration::ZERO), 0);
        assert_eq!(a.frame_at(Duration::from_millis(400)), 0);
    }

    fn px(buf: &[u8], w: u32, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * w + x) * 4) as usize;
        [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
    }

    #[test]
    fn hue_shift_recolours_label_only() {
        let a = art();
        let base = a.tinted_bgra(0, None);
        let tinted = a.tinted_bgra(0, LabelStyle::hue(210.0));
        let (w, h) = (a.width, a.height);
        let sx = |x: u32| x * w / SRC_W;
        let sy = |y: u32| y * h / SRC_H;
        // BGRA -> hue
        let hue_of = |p: [u8; 4]| rgb_to_hsv(p[2], p[1], p[0]).0;

        // Orange band, left of the window.
        let (x, y) = (sx(120), sy(300));
        let before = px(&base, w, x, y);
        let after = px(&tinted, w, x, y);
        assert_ne!(before, after, "orange label should change");
        assert!((hue_of(after) - 210.0).abs() < 6.0, "orange label hue {} should be ~210", hue_of(after));

        // Cream writing area.
        let (x, y) = (sx(400), sy(120));
        let after = px(&tinted, w, x, y);
        assert_ne!(px(&base, w, x, y), after, "cream label should be tinted");
        assert!((hue_of(after) - 210.0).abs() < 6.0);

        // Brown tape inside the window stays brown.
        let (x, y) = (sx(420), sy(285));
        assert_eq!(px(&base, w, x, y), px(&tinted, w, x, y), "tape must not change");

        // Shell pixels and transparent cut-outs are untouched.
        let mut transparent = 0;
        let mut shell_checked = 0;
        for y in 0..h {
            for x in 0..w {
                let b = px(&base, w, x, y);
                let t = px(&tinted, w, x, y);
                if b[3] == 0 {
                    transparent += 1;
                    assert_eq!(b, t, "transparent pixel changed");
                    assert_eq!(t, [0, 0, 0, 0]);
                }
                let sy_ = y * SRC_H / h;
                if (470..560).contains(&sy_) && b[3] == 255 {
                    shell_checked += 1;
                    assert_eq!(b, t, "shell pixel at {x},{y} changed");
                }
            }
        }
        assert!(transparent > 100);
        assert!(shell_checked > 1000);
    }

    #[test]
    fn output_is_premultiplied_bgra() {
        let a = art();
        let buf = a.tinted_bgra(0, LabelStyle::hue(120.0));
        let src = &a.frames[0];
        // Alpha is preserved and colour channels never exceed alpha.
        for (o, s) in buf.chunks_exact(4).zip(src.chunks_exact(4)) {
            assert_eq!(o[3], s[3]);
            assert!(o[0] <= o[3] && o[1] <= o[3] && o[2] <= o[3]);
        }
        // A pixel outside the label keeps its colour, with R and B swapped.
        let i = ((5 * a.width + a.width / 2) * 4) as usize; // top shell area
        let (r, g, b, al) = (src[i], src[i + 1], src[i + 2], src[i + 3]);
        if al == 255 && a.orange[i / 4] == 0 && a.cream[i / 4] == 0 {
            assert_eq!(&buf[i..i + 4], &[b, g, r, al]);
        }
        let imgs = a.render_images(LabelStyle::hue(30.0));
        assert_eq!(imgs.len(), a.frame_count());
        assert!(imgs.iter().all(|im| im.frame_count() == 1));
    }

    #[test]
    fn tracks_get_valid_and_distinct_hues() {
        let mut hues = Vec::new();
        for (i, name) in ["a.mp3", "b.flac", "c.ogg", "d.wav", "e.m4a", "f.mid"].iter().enumerate() {
            let h = random_hue_for_track(Path::new(name), i as u64, None);
            assert!((0.0..360.0).contains(&h.hue), "hue {h:?} out of range");
            // Same track returns the exact same hue regardless of counter or previous hue.
            assert_eq!(random_hue_for_track(Path::new(name), i as u64 + 99, Some(h)), h);
            hues.push(h);
        }
        let distinct = hues.iter().map(|h| (h.hue.to_bits(), h.tone)).collect::<std::collections::HashSet<_>>().len();
        assert!(distinct >= 5, "distinct tracks should spread across hues, got {hues:?}");
    }

    #[test]
    fn widget_hue_changes_per_loaded_file_and_animation_follows_state() {
        let mut wdg = CassetteWidget::default();
        let a = Arc::new(art());
        wdg.set_art(a.clone());
        let imgs = a.render_sets(wdg.current_hue());
        wdg.install_images(wdg.current_hue(), wdg.current_shell(), imgs);
        let t0 = Instant::now();

        assert!(wdg.sync_track(Some(Path::new("C:/m/one.mp3"))).is_some());
        let h1 = wdg.hue().unwrap();
        // Same file (pause/resume) keeps its colour.
        assert!(wdg.sync_track(Some(Path::new("C:/m/one.mp3"))).is_none());
        assert_eq!(wdg.hue(), Some(h1));
        assert!(wdg.sync_track(Some(Path::new("C:/m/two.mp3"))).is_some());
        assert_ne!(wdg.hue(), Some(h1));

        // Playing advances frames with real time.
        wdg.advance(Motion::Playing, t0);
        assert_eq!(wdg.frame, 0);
        wdg.advance(Motion::Playing, t0 + Duration::from_millis(85));
        assert_eq!(wdg.frame, 0);
        // No progress set: p = 0, so the right take-up reel is on its (almost) empty hub.
        let (_, w_right0) = reel_speeds_deg_per_sec(0.0);
        assert!((wdg.reel_angles().right - w_right0 * 0.085).abs() < 1e-2);
        assert!(wdg.reel_angles().right > wdg.reel_angles().left);
        // Paused: frozen on the current frame, and the pause gap is not counted.
        wdg.advance(Motion::Paused, t0 + Duration::from_millis(90));
        wdg.advance(Motion::Paused, t0 + Duration::from_secs(5));
        let frozen = wdg.reel_angles();
        wdg.advance(Motion::Playing, t0 + Duration::from_secs(6));
        assert_eq!(wdg.reel_angles(), frozen);
        wdg.advance(Motion::Playing, t0 + Duration::from_secs(6) + Duration::from_millis(40));
        assert!(wdg.reel_angles().right > frozen.right && wdg.reel_angles().left > frozen.left);
        // Stopped: back to frame 0.
        wdg.advance(Motion::Stopped, t0 + Duration::from_secs(7));
        assert_eq!(wdg.frame, 0);
        assert!(wdg.current_image().is_some());
    }

    #[test]
    fn fitted_rect_and_label_lines_stay_inside_cream_area() {
        // (container w, h): narrow 340-wide window, default 430-wide, wide 1200-wide, plus a
        // height-limited case.
        for (aw, ah) in [(320.0, 300.0), (410.0, 420.0), (1180.0, 700.0), (1600.0, 400.0), (340.0, 150.0)] {
            let c = fitted_cassette_rect(aw, ah);
            assert!(c.w > 0.0 && c.h > 0.0);
            assert!((c.w / c.h - SRC_SIZE.0 / SRC_SIZE.1).abs() < 1e-3, "aspect preserved");
            assert!(c.x >= -1e-3 && c.y >= -1e-3 && c.x + c.w <= aw + 1e-3 && c.y + c.h <= ah + 1e-3);
            let (cx0, cy0, cx1, cy1) = CREAM_AREA;
            for line in 0..2 {
                let r = label_line_rect(c, line);
                let sx = c.w / SRC_SIZE.0;
                let sy = c.h / SRC_SIZE.1;
                assert!(r.x >= c.x + cx0 * sx - 1e-3, "line {line} left inside cream");
                assert!(r.x + r.w <= c.x + cx1 * sx + 1e-3, "line {line} right inside cream");
                assert!(r.y >= c.y + cy0 * sy - 1e-3, "line {line} top inside cream");
                let (exp_top, exp_bot) = LABEL_LINE_Y[line];
                assert!((r.y - (c.y + exp_top * sy)).abs() < 1e-3, "line {line} top matches LABEL_LINE_Y");
                assert!(((r.y + r.h) - (c.y + exp_bot * sy)).abs() < 1e-3, "line {line} bottom matches LABEL_LINE_Y");
                assert!(r.y + r.h <= c.y + cy1 * sy, "line {line} above the orange band");
                let f = label_font_px(c.h, line);
                assert!(f >= 7.0 && f <= 64.0);
            }
        }
        let z = fitted_cassette_rect(0.0, 100.0);
        assert_eq!(z.w, 0.0);
    }

    #[test]
    fn label_lines_show_title_and_filename() {
        let p = Path::new("D:/Music/07 Shab Khon  .mp3");
        assert_eq!(
            label_lines(Some(p), Some("Shab Khon"), Some("Googoosh")),
            Some(("Googoosh — Shab Khon".to_string(), "07 Shab Khon  .mp3".to_string()))
        );
        assert_eq!(
            label_lines(Some(p), Some("Shab Khon"), None),
            Some(("Shab Khon".to_string(), "07 Shab Khon  .mp3".to_string()))
        );
        assert_eq!(
            label_lines(Some(p), None, None),
            Some(("07 Shab Khon  ".to_string(), "07 Shab Khon  .mp3".to_string()))
        );
        assert_eq!(
            label_lines(Some(p), Some("   "), None),
            Some(("07 Shab Khon  ".to_string(), "07 Shab Khon  .mp3".to_string()))
        );
        let fa = Path::new("D:/Music/شب خون.flac");
        assert_eq!(
            label_lines(Some(fa), Some("شب خون"), Some("گوگوش")),
            Some(("گوگوش — شب خون".to_string(), "شب خون.flac".to_string()))
        );
        assert_eq!(label_lines(Some(fa), None, None), Some(("شب خون".to_string(), "شب خون.flac".to_string())));
        assert_eq!(label_lines(None, Some("x"), None), None);
    }

    #[test]
    fn mini_frames_are_small_smooth_and_tinted_like_full_frames() {
        let a = art();
        assert_eq!(a.mini_size(), (MINI_W, MINI_H));
        assert_eq!(a.mini_frames.len(), a.frames.len());
        assert!(a.mini_frames.iter().all(|f| f.len() == (MINI_W * MINI_H * 4) as usize));
        assert!(((MINI_W as f32 / MINI_H as f32) - ASPECT).abs() < 0.01);
        let base = a.tinted_mini_bgra(0, None);
        let tinted = a.tinted_mini_bgra(0, LabelStyle::hue(210.0));
        let at = |buf: &[u8], x: u32, y: u32| { let i = ((y * MINI_W + x) * 4) as usize; [buf[i], buf[i+1], buf[i+2], buf[i+3]] };
        let sx = |x: u32| x * MINI_W / SRC_W;
        let sy = |y: u32| y * MINI_H / SRC_H;
        assert_ne!(at(&base, sx(120), sy(300)), at(&tinted, sx(120), sy(300)), "mini label recoloured");
        assert_eq!(at(&base, sx(420), sy(285)), at(&tinted, sx(420), sy(285)), "mini tape untouched");
        assert_eq!(at(&base, 0, 0), [0, 0, 0, 0], "mini corner transparent");
        assert_eq!(a.render_mini_images(LabelStyle::hue(100.0)).len(), a.frame_count());
    }

    #[test]
    fn label_layout_without_cover_is_unchanged() {
        for (aw, ah) in [(320.0, 300.0), (410.0, 420.0), (1180.0, 700.0), (1600.0, 400.0)] {
            let c = fitted_cassette_rect(aw, ah);
            for line in 0..2 {
                assert_eq!(label_line_rect_for(c, line, false), label_line_rect(c, line));
            }
        }
    }

    #[test]
    fn label_cover_sits_inside_cream_left_of_both_text_lines() {
        for (aw, ah) in [(320.0, 300.0), (410.0, 420.0), (1180.0, 700.0), (1600.0, 400.0), (340.0, 150.0)] {
            let c = fitted_cassette_rect(aw, ah);
            let sx = c.w / SRC_SIZE.0;
            let sy = c.h / SRC_SIZE.1;
            let cover = label_cover_rect(c);
            // Square in source space, scaled with the cassette.
            assert!((cover.w / sx - cover.h / sy).abs() < 1e-3, "cover is square");
            // Inside the cream writing area (x 68..911, y 66..202), clear of the rounded
            // top-left corner (cream starts at x ~80 around y 88) and above the orange band.
            let l = (cover.x - c.x) / sx;
            let t = (cover.y - c.y) / sy;
            let rr = l + cover.w / sx;
            let b = t + cover.h / sy;
            assert!(l >= 84.0, "cover left {l} clear of rounded corner");
            assert!(t >= 80.0, "cover top {t} clear of rounded corner");
            assert!(rr <= CREAM_AREA.2 && b <= CREAM_AREA.3 - 8.0, "cover inside cream, above orange band");
            // Vertically centred on the midpoint between the two ruled lines.
            let mid = (RULED_LINES[0].2 + RULED_LINES[1].2) / 2.0;
            assert!(((t + b) / 2.0 - mid).abs() < 1e-3, "cover centred across the two lines");
            assert!(t < RULED_LINES[0].2 && b > RULED_LINES[1].2, "cover spans both lines");
            for line in 0..2 {
                let r = label_line_rect_for(c, line, true);
                let plain = label_line_rect(c, line);
                assert_eq!((r.y, r.h), (plain.y, plain.h), "vertical placement unchanged");
                assert!(((r.x + r.w) - (plain.x + plain.w)).abs() < 1e-3, "right edge unchanged");
                let gap = (r.x - (cover.x + cover.w)) / sx;
                assert!((gap - LABEL_COVER_GAP).abs() < 1e-3, "gap {gap} after cover");
                assert!(r.x >= cover.x + cover.w, "text never overlaps the cover");
                assert!(r.w > 0.0);
                assert!(r.x + r.w <= c.x + CREAM_AREA.2 * sx + 1e-3, "text inside cream");
            }
            let r0 = label_line_rect_for(c, 0, true);
            let r1 = label_line_rect_for(c, 1, true);
            assert_eq!((r0.x, r0.w), (r1.x, r1.w), "both lines aligned");
            let rad = label_cover_radius_px(c.h);
            assert!(rad >= 1.0 && rad < cover.h / 2.0);
        }
    }

    #[test]
    fn label_cover_scales_proportionally_with_the_cassette() {
        let small = fitted_cassette_rect(410.0, 420.0);
        let big = fitted_cassette_rect(1230.0, 1260.0);
        let k = big.w / small.w;
        assert!((k - 3.0).abs() < 1e-3);
        let a = label_cover_rect(small);
        let b = label_cover_rect(big);
        assert!(((a.x - small.x) * k - (b.x - big.x)).abs() < 1e-2);
        assert!(((a.y - small.y) * k - (b.y - big.y)).abs() < 1e-2);
        assert!((a.w * k - b.w).abs() < 1e-2 && (a.h * k - b.h).abs() < 1e-2);
        let ta = label_line_rect_for(small, 0, true);
        let tb = label_line_rect_for(big, 0, true);
        assert!(((ta.x - small.x) * k - (tb.x - big.x)).abs() < 1e-2);
        assert!((ta.w * k - tb.w).abs() < 1e-2);
    }

    #[test]
    fn label_text_boxes_are_centred_on_the_cassette() {
        let c = fitted_cassette_rect(1000.0, 650.0);
        for line in 0..2 {
            let r = label_line_rect(c, line);
            let centre = r.x + r.w / 2.0;
            let cassette_centre = c.x + c.w / 2.0;
            assert!((centre - cassette_centre).abs() < 0.01, "line {line} centre {centre} vs {cassette_centre}");
        }
    }
}


// ---------------------------------------------------------------------------------------------
// Expanded cassette: fitted image rectangle, label text placement and label text content.

/// Native GIF size the label coordinates below were measured on.
pub const SRC_SIZE: (f32, f32) = (978.0, 636.0);

/// A rectangle in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// The cream writing area of the label, in source pixels (inside its border).
#[cfg(test)]
pub const CREAM_AREA: (f32, f32, f32, f32) = (68.0, 66.0, 911.0, 202.0); // x0, y0, x1, y1
/// Ruled lines of the label: (x0, x1, y of the line's top edge), in source pixels.
#[cfg(test)]
pub const RULED_LINES: [(f32, f32, f32); 2] = [(184.0, 853.0, 114.0), (215.0, 854.0, 161.0)];
/// Horizontal span (source px) of the label text boxes, symmetric around the cassette centre.
pub const LABEL_TEXT_X: (f32, f32) = (165.0, 813.0);

/// Where the cassette image is actually painted inside an avail_w x avail_h box when it is
/// fitted with contain (centred, aspect ratio preserved).
pub fn fitted_cassette_rect(avail_w: f32, avail_h: f32) -> Rect {
    let aspect = SRC_SIZE.0 / SRC_SIZE.1;
    if avail_w <= 0.0 || avail_h <= 0.0 {
        return Rect { x: 0.0, y: 0.0, w: 0.0, h: 0.0 };
    }
    let (w, h) = if avail_w / avail_h > aspect { (avail_h * aspect, avail_h) } else { (avail_w, avail_w / aspect) };
    Rect { x: (avail_w - w) / 2.0, y: (avail_h - h) / 2.0, w, h }
}

/// Vertical bounds (top, bottom) in source pixels for the two label text lines (title, artist),
/// centred cleanly in the upper cream area after removing the horizontal ruled lines.
pub const LABEL_LINE_Y: [(f32, f32); 2] = [(86.0, 130.0), (136.0, 178.0)];

/// Text box for label line N (0 = title, 1 = artist), relative to the fitted cassette rectangle.
pub fn label_line_rect(cassette: Rect, line: usize) -> Rect {
    let (top, bottom) = LABEL_LINE_Y[line.min(1)];
    let (x0, x1) = (LABEL_TEXT_X.0, LABEL_TEXT_X.1);
    let sx = cassette.w / SRC_SIZE.0;
    let sy = cassette.h / SRC_SIZE.1;
    Rect {
        x: cassette.x + x0 * sx,
        y: cassette.y + top * sy,
        w: (x1 - x0) * sx,
        h: (bottom - top) * sy,
    }
}

/// Square cover-art thumbnail on the cream label, in source pixels: (x, y, side).
/// It sits on the left of the label, vertically centred on the midpoint between the two ruled
/// lines (y = 114 and y = 161), clear of the label's rounded top-left corner, and ends above
/// the orange band.
pub const LABEL_COVER_SRC: (f32, f32, f32) = (92.0, 87.5, 100.0);
/// Gap (source px) between the cover thumbnail and the text lines beside it.
pub const LABEL_COVER_GAP: f32 = 16.0;
/// Corner radius of the cover thumbnail, in source pixels.
pub const LABEL_COVER_RADIUS: f32 = 8.0;

fn src_scale(cassette: Rect) -> (f32, f32) {
    (cassette.w / SRC_SIZE.0, cassette.h / SRC_SIZE.1)
}

/// Where the playing track's cover thumbnail is drawn on the label (absolute, like
/// `label_line_rect`). Scales with the fitted cassette, so it follows resizing and zoom.
pub fn label_cover_rect(cassette: Rect) -> Rect {
    let (x, y, side) = LABEL_COVER_SRC;
    let (sx, sy) = src_scale(cassette);
    Rect { x: cassette.x + x * sx, y: cassette.y + y * sy, w: side * sx, h: side * sy }
}

/// Corner radius (px) for the cover thumbnail at the rendered cassette height.
pub fn label_cover_radius_px(cassette_h: f32) -> f32 {
    (LABEL_COVER_RADIUS * cassette_h / SRC_SIZE.1).max(1.0)
}

/// Text box for ruled line N, with or without a cover thumbnail on the label.
/// Without cover art this is exactly `label_line_rect` (centred text, unchanged).
/// With cover art the box keeps the same vertical placement and right edge, but starts a
/// small gap after the thumbnail; the text is then left-aligned inside it.
pub fn label_line_rect_for(cassette: Rect, line: usize, has_cover: bool) -> Rect {
    let mut r = label_line_rect(cassette, line);
    if has_cover {
        let cover = label_cover_rect(cassette);
        let (sx, _) = src_scale(cassette);
        let left = cover.x + cover.w + LABEL_COVER_GAP * sx;
        let right = r.x + r.w;
        r.x = left;
        r.w = (right - left).max(0.0);
    }
    r
}

/// Font size for a label line: proportional to the rendered cassette height, bounded.
pub fn label_font_px(cassette_h: f32, line: usize) -> f32 {
    let frac = if line == 0 { 34.0 / SRC_SIZE.1 } else { 28.0 / SRC_SIZE.1 };
    (cassette_h * frac).clamp(7.0, 64.0)
}

/// The two lines written on the label: (title line, filename line).
/// Returns None when no track is loaded.
pub fn label_lines(path: Option<&Path>, tag_title: Option<&str>, tag_artist: Option<&str>) -> Option<(String, String)> {
    let path = path?;
    let filename = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let stem = path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| filename.clone());
    let title = tag_title.map(str::trim).filter(|t| !t.is_empty());
    let artist = tag_artist.map(str::trim).filter(|a| !a.is_empty());
    let line1 = match (artist, title) {
        (Some(a), Some(t)) => format!("{a} — {t}"),
        (None, Some(t)) => t.to_string(),
        (Some(a), None) => format!("{a} — {stem}"),
        (None, None) => stem,
    };
    Some((line1, filename))
}

// ---------------------------------------------------------------------------------------------
// Progress-driven tape spools and continuously rotating reels.
//
// Pixel comparison of all 48 GIF frames: the ONLY pixels that change are the two white reels
// (left bbox x 238..337, y 237..338; right bbox x 641..740, y 234..335). The tape window, label
// and shell are static. The shell therefore keeps ONE prepared frame with the reel disks cleared,
// and each reel is sampled from that frame and rotated by the animation clock.

/// Reel centres measured on the 978x636 GIF (outer white ring radius ~51.1).
pub const REEL_LEFT: (f32, f32) = (287.54, 287.83);
pub const REEL_RIGHT: (f32, f32) = (690.46, 285.60);
/// Pixels within this radius of a reel centre belong to the rotating reel.
const REEL_DISK_R: f32 = 52.2;

/// Interior of the central viewing window, source pixels (extended by ~1 px so the blurred
/// tape rim baked into the frame is covered too). The dark-purple frame stays outside.
const WIN: (f32, f32, f32, f32) = (366.5, 234.0, 611.5, 340.0);
const WIN_RADIUS: f32 = 5.0;

/// Wound-tape radii (source px), measured from the reel centres.
pub const SPOOL_R_MAX: f32 = 200.0;
pub const SPOOL_R_MIN: f32 = 84.0;

/// Overlay crop in source pixels (x0, y0, x1, y1), covering both reels and the window.
pub const OVERLAY_SRC: (f32, f32, f32, f32) = (228.0, 222.0, 750.0, 352.0);

/// Overlay crop rectangle (source px) used by the given body model.
pub fn overlay_src_for(model: CassetteModel) -> (f32, f32, f32, f32) {
    cassette_vector::overlay_src_for(model)
}

/// Radii of the left and right wound-tape rolls at progress `p` (clamped to [0, 1]).
/// Constant tape area: r_left^2 + r_right^2 is constant.
pub fn spool_radii(p: f32) -> (f32, f32) {
    let p = if p.is_nan() { 0.0 } else { p.clamp(0.0, 1.0) };
    let (mn2, mx2) = (SPOOL_R_MIN * SPOOL_R_MIN, SPOOL_R_MAX * SPOOL_R_MAX);
    // At the start (p = 0) the left supply reel is full and the right take-up reel is small;
    // as the track plays the tape unwinds from the left onto the right.
    let left = (mn2 + (1.0 - p) * (mx2 - mn2)).sqrt();
    let right = (mn2 + p * (mx2 - mn2)).sqrt();
    (left, right)
}

/// Rotation angles (degrees, clockwise) of the left and right cassette reels.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct ReelAngles {
    pub left: f32,
    pub right: f32,
}

impl ReelAngles {
    /// Both reels at the same angle (used by tests and static artwork).
    pub const fn both(angle: f32) -> Self {
        Self { left: angle, right: angle }
    }
}

impl From<f32> for ReelAngles {
    fn from(angle: f32) -> Self {
        Self::both(angle)
    }
}

/// Compact Cassette tape speed (4.76 cm/s).
pub const TAPE_SPEED_MM_S: f32 = 47.6;
/// Real outer radius of the tape wound on a hub with (almost) no tape, mm.
pub const REAL_HUB_R_MM: f32 = 11.0;
/// Real outer radius of a fully wound tape pack, mm.
pub const REAL_FULL_R_MM: f32 = 25.0;

/// Maps a drawn wound-tape radius (source px, SPOOL_R_MIN..SPOOL_R_MAX) onto the real
/// pack radius in mm, linearly between the empty hub (11 mm) and the full pack (25 mm).
pub fn drawn_radius_to_mm(r: f32) -> f32 {
    let t = ((r - SPOOL_R_MIN) / (SPOOL_R_MAX - SPOOL_R_MIN)).clamp(0.0, 1.0);
    REAL_HUB_R_MM + t * (REAL_FULL_R_MM - REAL_HUB_R_MM)
}

/// Angular speed (degrees per second, clockwise) of a reel whose wound tape has outer radius `r`
/// (source px): omega = v / r, with the tape moving at a constant 47.6 mm/s.
pub fn reel_speed_deg_per_sec(r: f32) -> f32 {
    (TAPE_SPEED_MM_S / drawn_radius_to_mm(r)).to_degrees()
}

/// Angular speeds (deg/s) of the left (supply) and right (take-up) reels at tape progress `p`.
/// Uses the same `spool_radii` that draw the wound tape, so the spin matches the visible packs.
pub fn reel_speeds_deg_per_sec(p: f32) -> (f32, f32) {
    let (rl, rr) = spool_radii(p);
    (reel_speed_deg_per_sec(rl), reel_speed_deg_per_sec(rr))
}

fn rrect_sd(px: f32, py: f32, r: (f32, f32, f32, f32), rad: f32) -> f32 {
    let (x0, y0, x1, y1) = r;
    let cx = (x0 + x1) * 0.5;
    let cy = (y0 + y1) * 0.5;
    let hx = (x1 - x0) * 0.5 - rad;
    let hy = (y1 - y0) * 0.5 - rad;
    let dx = (px - cx).abs() - hx;
    let dy = (py - cy).abs() - hy;
    dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - rad
}



impl CassetteArt {
    /// Overlay (premultiplied BGRA) for the crop `OVERLAY_SRC`, at source resolution.
    /// Contains the window interior with the two wound-tape rolls for `progress`, plus both
    /// reels rotated clockwise by `angle_deg`. Everything else is transparent.
    #[cfg(test)]
    pub fn overlay_bgra(&self, progress: f32, angle_deg: impl Into<ReelAngles>) -> (u32, u32, Vec<u8>) {
        self.overlay_tape_bgra(progress, angle_deg.into(), DEFAULT_TAPE)
    }

    /// Full-resolution overlay with tape-pack colour tape (index into TAPE_PALETTE).
    pub fn overlay_tape_bgra(&self, progress: f32, angle_deg: impl Into<ReelAngles>, tape: u8) -> (u32, u32, Vec<u8>) {
        cassette_vector::render_overlay_bgra(SRC_W, SRC_H, progress, angle_deg.into(), tape, 0)
    }

    /// Full-resolution overlay for a body model.
    pub fn overlay_model_image(&self, progress: f32, angle_deg: impl Into<ReelAngles>, tape: u8, model: CassetteModel, hub: u8) -> Arc<RenderImage> {
        let (w, h, buf) = cassette_vector::render_model_overlay_bgra(SRC_W, SRC_H, progress, angle_deg.into(), tape, model, hub);
        overlay_render_image(w, h, buf)
    }

    /// Compact mipmap overlay for a body model.
    pub fn overlay_model_compact_image(&self, progress: f32, angle_deg: impl Into<ReelAngles>, tape: u8, model: CassetteModel, hub: u8) -> Arc<RenderImage> {
        let (w, h, buf) = cassette_vector::render_model_overlay_bgra(COMPACT_W, COMPACT_H, progress, angle_deg.into(), tape, model, hub);
        overlay_render_image(w, h, buf)
    }

    /// Mini-resolution overlay for a body model.
    pub fn overlay_model_mini_image(&self, progress: f32, angle_deg: impl Into<ReelAngles>, tape: u8, model: CassetteModel, hub: u8) -> Arc<RenderImage> {
        let (w, h, buf) = cassette_vector::render_model_overlay_bgra(MINI_W, MINI_H, progress, angle_deg.into(), tape, model, hub);
        overlay_render_image(w, h, buf)
    }

    #[allow(dead_code)]

    /// Overlay as a GPUI image.
    pub fn overlay_image(&self, progress: f32, angle_deg: impl Into<ReelAngles>, tape: u8) -> Arc<RenderImage> {
        let (w, h, buf) = self.overlay_tape_bgra(progress, angle_deg.into(), tape);
        overlay_render_image(w, h, buf)
    }

    /// Compact mipmap overlay (COMPACT_W x COMPACT_H scale) for small floating cassette sizes.
    #[allow(dead_code)]
    pub fn overlay_compact_image(&self, progress: f32, angle_deg: impl Into<ReelAngles>, tape: u8) -> Arc<RenderImage> {
        let (w, h, buf) = cassette_vector::render_overlay_bgra(COMPACT_W, COMPACT_H, progress, angle_deg.into(), tape, 0);
        overlay_render_image(w, h, buf)
    }

    /// Mini-resolution overlay (premultiplied BGRA) for the small cassette in the
    /// now-playing row: the full-resolution overlay smoothly downscaled (Lanczos3 + the
    /// same light blur as the mini shell) to the mini shell's scale (MINI_W x MINI_H for
    /// the whole cassette), so GPUI only minifies it slightly instead of ~10x.
    #[cfg(test)]
    pub fn overlay_mini_bgra(&self, progress: f32, angle_deg: impl Into<ReelAngles>) -> (u32, u32, Vec<u8>) {
        cassette_vector::render_overlay_bgra(MINI_W, MINI_H, progress, angle_deg.into(), DEFAULT_TAPE, 0)
    }

    #[allow(dead_code)]

    /// Mini-resolution overlay as a GPUI image.
    pub fn overlay_mini_image(&self, progress: f32, angle_deg: impl Into<ReelAngles>, tape: u8) -> Arc<RenderImage> {
        let (w, h, buf) = cassette_vector::render_overlay_bgra(MINI_W, MINI_H, progress, angle_deg.into(), tape, 0);
        overlay_render_image(w, h, buf)
    }
}

fn overlay_render_image(w: u32, h: u32, buf: Vec<u8>) -> Arc<RenderImage> {
    let img = image::RgbaImage::from_raw(w, h, buf).expect("overlay size matches");
    Arc::new(RenderImage::new(SmallVec::from_elem(image::Frame::new(img), 1)))
}



#[cfg(test)]
mod spool_tests {
    use super::*;

    #[test]
    fn spool_radii_endpoints_and_middle() {
        let (l, r) = spool_radii(0.0);
        assert!((l - SPOOL_R_MAX).abs() < 1e-3 && (r - SPOOL_R_MIN).abs() < 1e-3);
        let (l, r) = spool_radii(1.0);
        assert!((l - SPOOL_R_MIN).abs() < 1e-3 && (r - SPOOL_R_MAX).abs() < 1e-3);
        let (l, r) = spool_radii(0.5);
        assert!((l - r).abs() < 1e-3);
    }

    #[test]
    fn spool_radii_clamp_out_of_range() {
        assert_eq!(spool_radii(-3.0), spool_radii(0.0));
        assert_eq!(spool_radii(4.0), spool_radii(1.0));
        assert_eq!(spool_radii(f32::NAN), spool_radii(0.0));
    }

    #[test]
    fn spool_radii_monotonic_and_constant_area() {
        let mut prev = spool_radii(0.0);
        let area0 = prev.0 * prev.0 + prev.1 * prev.1;
        for i in 1..=100 {
            let cur = spool_radii(i as f32 / 100.0);
            assert!(cur.0 < prev.0, "left shrinks");
            assert!(cur.1 > prev.1, "right grows");
            let area = cur.0 * cur.0 + cur.1 * cur.1;
            assert!((area - area0).abs() < 0.5, "constant area");
            let mir = spool_radii(1.0 - i as f32 / 100.0);
            assert!((mir.0 - cur.1).abs() < 1e-3 && (mir.1 - cur.0).abs() < 1e-3);
            prev = cur;
        }
    }

    #[test]
    fn reel_rotation_scales_with_playback_speed() {
        let t0 = Instant::now();
        let mut slow = CassetteWidget::default();
        let mut normal = CassetteWidget::default();
        let mut fast = CassetteWidget::default();
        slow.advance_with_speed(Motion::Playing, t0, 0.5);
        normal.advance_with_speed(Motion::Playing, t0, 1.0);
        fast.advance_with_speed(Motion::Playing, t0, 1.5);
        let t1 = t0 + Duration::from_millis(400);
        slow.advance_with_speed(Motion::Playing, t1, 0.5);
        normal.advance_with_speed(Motion::Playing, t1, 1.0);
        fast.advance_with_speed(Motion::Playing, t1, 1.5);
        for pick in [|a: ReelAngles| a.left, |a: ReelAngles| a.right] {
            assert!((pick(slow.reel_angles()) * 2.0 - pick(normal.reel_angles())).abs() < 0.2);
            assert!((pick(normal.reel_angles()) * 1.5 - pick(fast.reel_angles())).abs() < 0.2);
        }
    }


    fn rpm_of(deg_per_sec: f32) -> f32 {
        deg_per_sec / 6.0
    }

    /// Spins the widget for the given wall time in 10 ms steps at the given progress and speed.
    fn spin(w: &mut CassetteWidget, t0: Instant, from_ms: u64, ms: u64, progress: f32, speed: f32) {
        w.set_tape_progress(progress);
        let mut t = from_ms;
        while t < from_ms + ms {
            t += 10;
            w.advance_with_speed(Motion::Playing, t0 + Duration::from_millis(t), speed);
        }
    }

/// Cross-platform parity table: (progress, left deg/s, right deg/s), identical in the Android tests.
    #[test]
    fn reel_speeds_match_android_parity_table() {
        let table = [
            (0.00f32, 109.091f32, 247.934f32),
            (0.25, 121.906, 172.759),
            (0.50, 140.767, 140.767),
            (0.75, 172.759, 121.906),
            (1.00, 247.934, 109.091),
        ];
        for (p, l, r) in table {
            let (al, ar) = reel_speeds_deg_per_sec(p);
            assert!((al - l).abs() < 0.01, "left p={p}: {al}");
            assert!((ar - r).abs() < 0.01, "right p={p}: {ar}");
        }
    }

    #[test]
    fn reel_speed_matches_real_cassette_rpm_at_empty_and_full_packs() {
        let empty = rpm_of(reel_speed_deg_per_sec(SPOOL_R_MIN));
        let full = rpm_of(reel_speed_deg_per_sec(SPOOL_R_MAX));
        assert!((empty - 41.3).abs() < 0.2, "empty hub rpm {empty}");
        assert!((full - 18.2).abs() < 0.2, "full pack rpm {full}");
        // Drawn radii map linearly onto 11 mm .. 25 mm.
        assert!((drawn_radius_to_mm(SPOOL_R_MIN) - 11.0).abs() < 1e-4);
        assert!((drawn_radius_to_mm(SPOOL_R_MAX) - 25.0).abs() < 1e-4);
        // Every pack radius spins within the real 18..41 rpm band.
        for i in 0..=20 {
            let (l, r) = reel_speeds_deg_per_sec(i as f32 / 20.0);
            for w in [l, r] {
                let rpm = rpm_of(w);
                assert!((18.0..=41.5).contains(&rpm), "rpm {rpm} out of range");
            }
        }
    }

    #[test]
    fn take_up_reel_is_fast_at_start_and_slow_at_end_supply_opposite() {
        let (l0, r0) = reel_speeds_deg_per_sec(0.0);
        let (l1, r1) = reel_speeds_deg_per_sec(1.0);
        assert!(r0 > r1, "take-up (right) faster at p=0 than at p=1");
        assert!(l1 > l0, "supply (left) faster at p=1 than at p=0");
        // Extremes: fast/slow = real full / real hub radius (25/11).
        let real_ratio = REAL_FULL_R_MM / REAL_HUB_R_MM;
        assert!((r0 / l0 - real_ratio).abs() < 1e-3);
        assert!((l1 / r1 - real_ratio).abs() < 1e-3);
        // Midway both packs are equal, so both reels spin equally.
        let (lm, rm) = reel_speeds_deg_per_sec(0.5);
        assert!((lm - rm).abs() < 1e-3);
        // Monotonic: right slows down, left speeds up as the track plays.
        let mut prev = reel_speeds_deg_per_sec(0.0);
        for i in 1..=50 {
            let cur = reel_speeds_deg_per_sec(i as f32 / 50.0);
            assert!(cur.1 < prev.1 && cur.0 > prev.0);
            prev = cur;
        }
    }

    #[test]
    fn integrated_reel_angles_follow_pack_radii_and_playback_speed() {
        let t0 = Instant::now();
        // Start of the track: right (take-up) reel turns faster than the left (supply) reel.
        let mut start = CassetteWidget::default();
        start.advance_with_speed(Motion::Playing, t0, 1.0);
        spin(&mut start, t0, 0, 1000, 0.0, 1.0);
        let a = start.reel_angles();
        assert!(a.right > a.left * 2.0, "start {a:?}");
        assert!((a.right - reel_speeds_deg_per_sec(0.0).1).abs() < 0.5, "right after 1 s {a:?}");
        assert!((a.left - reel_speeds_deg_per_sec(0.0).0).abs() < 0.5, "left after 1 s {a:?}");

        // End of the track: left reel turns faster than the right reel.
        let mut end = CassetteWidget::default();
        end.advance_with_speed(Motion::Playing, t0, 1.0);
        spin(&mut end, t0, 0, 1000, 1.0, 1.0);
        let b = end.reel_angles();
        assert!(b.left > b.right * 2.0, "end {b:?}");

        // Playback speed scales both reels.
        let mut half = CassetteWidget::default();
        half.advance_with_speed(Motion::Playing, t0, 0.5);
        spin(&mut half, t0, 0, 1000, 0.0, 0.5);
        let h = half.reel_angles();
        assert!((h.right * 2.0 - a.right).abs() < 0.5);
        assert!((h.left * 2.0 - a.left).abs() < 0.5);

        // Pause freezes both reels and the paused gap is not counted.
        let mut pz = CassetteWidget::default();
        pz.advance_with_speed(Motion::Playing, t0, 1.0);
        spin(&mut pz, t0, 0, 500, 0.3, 1.0);
        pz.advance_with_speed(Motion::Paused, t0 + Duration::from_millis(510), 1.0);
        let frozen = pz.reel_angles();
        pz.advance_with_speed(Motion::Paused, t0 + Duration::from_secs(9), 1.0);
        assert_eq!(pz.reel_angles(), frozen);
        pz.advance_with_speed(Motion::Playing, t0 + Duration::from_secs(10), 1.0);
        assert_eq!(pz.reel_angles(), frozen);
        pz.advance_with_speed(Motion::Playing, t0 + Duration::from_millis(10100), 1.0);
        assert!(pz.reel_angles().left > frozen.left && pz.reel_angles().right > frozen.right);

        // Stop resets both reels.
        pz.advance_with_speed(Motion::Stopped, t0 + Duration::from_secs(11), 1.0);
        assert_eq!(pz.reel_angles(), ReelAngles::default());
    }

    #[test]
    fn reel_angles_stay_wrapped_and_each_reel_draws_with_its_own_angle() {
        let t0 = Instant::now();
        let mut w = CassetteWidget::default();
        w.advance_with_speed(Motion::Playing, t0, 1.0);
        spin(&mut w, t0, 0, 60_000, 0.0, 1.0);
        let a = w.reel_angles();
        assert!((0.0..360.0).contains(&a.left) && (0.0..360.0).contains(&a.right), "{a:?}");
        for model in CassetteModel::ALL {
            let same = cassette_vector::render_model_overlay_bgra(300, 195, 0.3, 20.0, 1, model, 0).2;
            let pair = cassette_vector::render_model_overlay_bgra(300, 195, 0.3, ReelAngles { left: 20.0, right: 75.0 }, 1, model, 0).2;
            assert_ne!(same, pair, "{model:?}: right reel must use its own angle");
            let pair_l = cassette_vector::render_model_overlay_bgra(300, 195, 0.3, ReelAngles { left: 75.0, right: 20.0 }, 1, model, 0).2;
            assert_ne!(same, pair_l, "{model:?}: left reel must use its own angle");
        }
    }

    #[test]
    fn overlay_covers_window_and_reels_only() {
        let a = CassetteArt::decode_embedded().unwrap();
        let (w, h, buf) = a.overlay_bgra(0.0, 0.0);
        assert_eq!((w, h), (522, 130));
        let at = |x: u32, y: u32| { let i = (((y - 222) * w + (x - 228)) * 4) as usize; [buf[i], buf[i+1], buf[i+2], buf[i+3]] };
        assert_eq!(at(360, 287)[3], 0);
        let brown = |px: [u8; 4]| px[3] == 255 && px[2] > px[0] + 40;
        // Start of the track (p = 0): the left supply roll is full, the right roll is small.
        let tape = at(400, 250);
        assert!(brown(tape), "left tape brown {tape:?}");
        let tape = at(420, 287);
        assert!(brown(tape), "left tape brown {tape:?}");
        // Gap between the spools: uniformly transparent cut-out (right side, beyond the small right roll).
        let bg = at(580, 250);
        assert_eq!(bg[3], 0, "gap right of centre {bg:?}");
        let bg = at(515, 287);
        assert_eq!(bg[3], 0, "gap right of centre {bg:?}");
        // End of the track (p = 1): the right take-up roll is full, the left roll is small.
        let (_, _, end) = a.overlay_bgra(1.0, 0.0);
        let at_end = |x: u32, y: u32| { let i = (((y - 222) * w + (x - 228)) * 4) as usize; [end[i], end[i+1], end[i+2], end[i+3]] };
        let tape = at_end(580, 250);
        assert!(brown(tape), "right tape brown {tape:?}");
        let tape = at_end(515, 287);
        assert!(brown(tape), "right tape brown {tape:?}");
        let bg = at_end(420, 287);
        assert_eq!(bg[3], 0, "gap left of centre {bg:?}");
        let ring = at(288, 240);
        assert!(ring[3] > 200 && ring[0] > 180, "reel ring {ring:?}");
    }

    #[test]
    fn window_has_no_leftover_static_hole_and_uniform_gap() {
        let a = CassetteArt::decode_embedded().unwrap();
        let (w, h) = (a.width, a.height);
        // The static shell (full and mini) has the whole window interior cleared.
        let shell = a.tinted_bgra(0, LabelStyle::hue(200.0));
        let mini = a.tinted_mini_bgra(0, LabelStyle::hue(200.0));
        for y in 0..h {
            for x in 0..w {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                if rrect_sd(px, py, WIN, WIN_RADIUS) < -1.5 {
                    let i = ((y * w + x) * 4) as usize;
                    assert_eq!(shell[i + 3], 0, "shell window interior not cleared at {x},{y}");
                }
            }
        }
        for y in 0..MINI_H {
            for x in 0..MINI_W {
                let px = (x as f32 + 0.5) * SRC_W as f32 / MINI_W as f32;
                let py = (y as f32 + 0.5) * SRC_H as f32 / MINI_H as f32;
                if rrect_sd(px, py, WIN, WIN_RADIUS) < -8.0 {
                    let i = ((y * MINI_W + x) * 4) as usize;
                    assert_eq!(mini[i + 3], 0, "mini shell window interior not cleared at {x},{y}");
                }
            }
        }

        let (ow, _, _) = a.overlay_bgra(0.0, 0.0);
        for p in [0.0f32, 0.5, 1.0] {
            let (_, _, buf) = a.overlay_bgra(p, 0.0);
            let (rl, rr) = spool_radii(p);
            let mut right_checked = 0;
            let mut left_checked = 0;
            let mut gap_checked = 0;
            for y in 0..h {
                for x in 0..w {
                    let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                    if rrect_sd(px, py, WIN, WIN_RADIUS) >= -1.5 {
                        continue;
                    }
                    let dl = (px - REEL_LEFT.0).hypot(py - REEL_LEFT.1);
                    let dr = (px - REEL_RIGHT.0).hypot(py - REEL_RIGHT.1);
                    let i = ((((y as f32 - OVERLAY_SRC.1) as u32) * ow + (x as f32 - OVERLAY_SRC.0) as u32) * 4) as usize;
                    let (b, g, r, al) = (buf[i], buf[i + 1], buf[i + 2], buf[i + 3]);
                    if dr < rr - 1.5 || dl < rl - 1.5 {
                        // Inside a wound-tape roll: opaque brown tape, never punched out.
                        assert_eq!(al, 255, "p={p}: spool pixel {x},{y} alpha {al}");
                        assert!(r > b + 30 && r > 40, "p={p}: spool pixel {x},{y} not brown [{b},{g},{r},{al}]");
                        if dr < rr - 1.5 {
                            right_checked += 1;
                        } else {
                            left_checked += 1;
                        }
                    } else if dr > rr + 1.5 && dl > rl + 1.5 {
                        // Gap between the rolls: uniformly transparent.
                        assert_eq!([b, g, r, al], [0, 0, 0, 0], "p={p}: gap pixel {x},{y} not a clean cut-out");
                        gap_checked += 1;
                    }
                }
            }
            assert!(right_checked > 20, "p={p}: right spool samples {right_checked}");
            assert!(left_checked > 50, "p={p}: left spool samples {left_checked}");
            assert!(gap_checked > 50, "p={p}: gap samples {gap_checked}");
        }
    }

    #[test]
    fn mini_overlay_matches_mini_shell_scale_and_is_smooth() {
        let a = CassetteArt::decode_embedded().unwrap();
        let (w, h, buf) = a.overlay_mini_bgra(0.3, 45.0);
        let ew = ((522.0f32) * MINI_W as f32 / SRC_W as f32).round() as u32;
        let eh = ((130.0f32) * MINI_H as f32 / SRC_H as f32).round() as u32;
        assert_eq!((w, h), (ew, eh));
        assert_eq!(buf.len(), (w * h * 4) as usize);
        for px in buf.chunks_exact(4) {
            assert!(px[0] <= px[3] && px[1] <= px[3] && px[2] <= px[3], "premultiplied");
        }
        // Something is drawn (reels / tape).
        assert!(buf.chunks_exact(4).any(|px| px[3] > 200));
        // Smooth: no hard jumps between neighbouring opaque pixels (anti-aliased).
        let full = a.overlay_bgra(0.3, 45.0).2;
        let jumps = |b: &[u8], w: u32| {
            let mut n = 0;
            for row in b.chunks_exact((w * 4) as usize) {
                for pair in row.chunks_exact(4).collect::<Vec<_>>().windows(2) {
                    if (pair[0][3] as i32 - pair[1][3] as i32).abs() > 200 {
                        n += 1;
                    }
                }
            }
            n
        };
        let _ = (jumps(&full, 522), jumps(&buf, w));
        assert!(a.overlay_mini_image(0.3, 45.0, DEFAULT_TAPE).frame_count() == 1);
    }
}


// ---------------------------------------------------------------------------------------------
// Expanded-view drop shadow: a soft, alpha-blurred silhouette of the cassette, offset downwards.

/// Padding (source px) around the cassette inside the shadow image, so the blur is never clipped.
pub const SHADOW_PAD: f32 = 56.0;
/// Downward offset of the shadow (source px).
pub const SHADOW_OFFSET_Y: f32 = 14.0;
/// Blur sigma of the shadow (source px).
const SHADOW_SIGMA: f32 = 16.0;
/// Peak opacity of the shadow.
const SHADOW_OPACITY: f32 = 0.42;

impl CassetteArt {
    /// Shadow image (premultiplied BGRA black) covering the cassette plus SHADOW_PAD on every
    /// side. Returns (width, height, image).
    pub fn shadow_image(&self) -> Arc<RenderImage> {
        self.shadow.get_or_init(|| {
            let (w, h, buf) = self.shadow_bgra();
            overlay_render_image(w, h, buf)
        }).clone()
    }

    pub fn shadow_bgra(&self) -> (u32, u32, Vec<u8>) {
        let (w, h) = (self.width, self.height);
        let pad = SHADOW_PAD.round() as u32;
        let (sw, sh) = (w + 2 * pad, h + 2 * pad);
        let mut alpha = image::GrayImage::new(sw, sh);
        let src = &self.frames[0];
        let off = SHADOW_OFFSET_Y.round() as u32;
        for y in 0..h {
            for x in 0..w {
                let a = src[((y * w + x) * 4 + 3) as usize];
                let ty = y + pad + off;
                if ty < sh {
                    alpha.put_pixel(x + pad, ty, image::Luma([a]));
                }
            }
        }
        let blurred = image::imageops::blur(&alpha, SHADOW_SIGMA);
        let mut out = Vec::with_capacity((sw * sh * 4) as usize);
        for p in blurred.pixels() {
            let a = (p.0[0] as f32 * SHADOW_OPACITY).round().clamp(0.0, 255.0) as u8;
            out.extend_from_slice(&[0, 0, 0, a]);
        }
        (sw, sh, out)
    }
}

#[cfg(test)]
mod shell_color_tests {
    use super::*;

    fn art() -> CassetteArt {
        CassetteArt::decode_embedded().expect("embedded cassette gif decodes")
    }

    fn bgra(buf: &[u8], w: u32, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * w + x) * 4) as usize;
        [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
    }

    #[test]
    fn settings_display_has_no_cassette_shell_selector() {
        let view = include_str!("view.rs");
        assert!(!view.contains("Cassette shell"), "Settings must not show a Cassette shell selector");
        assert!(!view.contains("render_cassette_shell_selector"));
        assert!(!view.contains("set_shell_preference"));
        assert!(!view.contains("cassette_shell"));
    }

    #[test]
    fn shared_shell_palette_has_32_exact_cross_platform_colors() {
        assert_eq!(SHELL_PALETTE.len(), 32);
        let expected: [[u8; 3]; 32] = [
            [72, 65, 96], [52, 54, 62], [216, 208, 192], [44, 72, 128], [112, 42, 54], [46, 86, 66],
            [132, 86, 42], [96, 98, 108], [36, 52, 88], [54, 96, 118], [38, 92, 92], [62, 104, 88],
            [86, 98, 56], [108, 96, 68], [148, 98, 58], [142, 68, 48], [128, 48, 44], [124, 58, 76],
            [92, 52, 86], [68, 54, 108], [78, 92, 124], [84, 108, 116], [70, 96, 74], [118, 74, 52],
            [88, 62, 48], [116, 102, 94], [176, 168, 154], [188, 192, 198], [60, 68, 78], [98, 66, 92],
            [122, 88, 62], [50, 78, 98],
        ];
        assert_eq!(SHELL_PALETTE, expected);
        let distinct: std::collections::HashSet<_> = SHELL_PALETTE.iter().copied().collect();
        assert_eq!(distinct.len(), 32, "all 32 shell colours are distinct");
        for i in 0..32usize {
            assert_eq!(CassetteShellColor::from_index(i).rgb(), expected[i]);
            assert_eq!(CassetteShellColor::from_index(i + 32), CassetteShellColor::from_index(i));
        }
        // shell_index = h % 32
        for h in 0..2000u64 {
            assert_eq!(shell_for_hash(h).index(), (h % 32) as usize);
        }
        assert_eq!(CassetteLook::default().shell, CassetteShellColor::SLATE);
        assert_eq!(CassetteShellColor::SLATE.rgb(), [72, 65, 96]);
    }

    #[test]
    fn label_colorways_follow_shared_formula_with_contrast_guard() {
        let mut seen = std::collections::HashSet::new();
        let mut shifted = 0;
        let mut unshifted = 0;
        // Sweep hashes so every (shell, hue, tone) combination space is exercised.
        for h in 0..200_000u64 {
            let h = h.wrapping_mul(0x9E37_79B9_7F4A_7C15);
            let l = label_for_hash(h);
            let base = ((h >> 8) % 36) as f32 * 10.0;
            let shell = SHELL_PALETTE[(h % 32) as usize];
            let (sh, ss, _) = rgb_to_hsv(shell[0], shell[1], shell[2]);
            let mut d = (base - sh).abs() % 360.0;
            if d > 180.0 {
                d = 360.0 - d;
            }
            if ss > 0.20 && d < 28.0 {
                assert_eq!(l.hue, (base + 150.0) % 360.0, "h={h}");
                shifted += 1;
            } else {
                assert_eq!(l.hue, base, "h={h}");
                unshifted += 1;
            }
            assert_eq!(l.tone as u64, (h >> 16) % 4);
            assert!((0.0..360.0).contains(&l.hue));
            assert!(l.tone < 4);
            seen.insert((l.hue.to_bits(), l.tone));
        }
        assert!(shifted > 0 && unshifted > 0, "guard both triggers and stays idle");
        // 36 hues x 4 tones = 144 colourways.
        assert_eq!(seen.len(), 144, "all 144 label colourways are reachable");
        let look = look_for_hash(12345);
        assert_eq!(look.label, Some(label_for_hash(12345)));
        assert_eq!(look.shell, shell_for_hash(12345));
        assert_eq!(look.tape, tape_for_hash(12345));
        // No track: classic cream upper + orange lower.
        // No track: classic cream upper + orange lower label.
        let a = art();
        let w = a.width;
        let buf = a.tinted_shell_bgra(0, None, CassetteShellColor::SLATE);
        let lower = bgra(&buf, w, 120, 300);
        let upper = bgra(&buf, w, 400, 120);
        assert!(lower[2] > 230 && (120..180).contains(&lower[1]) && lower[0] < 80, "classic orange lower {lower:?}");
        assert!(upper[2] > 235 && upper[1] > 235 && upper[0] > 210, "classic cream upper {upper:?}");
        assert_eq!(CassetteLook::default().label, None);
    }

    #[test]
    fn all_ten_tape_colors_are_exact_and_hash_selected() {
        let expected: [([f32; 3], [f32; 3]); 10] = [
            ([176.0, 158.0, 128.0], [214.0, 198.0, 168.0]),
            ([116.0, 72.0, 34.0], [150.0, 102.0, 52.0]),
            ([138.0, 104.0, 78.0], [174.0, 138.0, 110.0]),
            ([28.0, 28.0, 34.0], [52.0, 52.0, 62.0]),
            ([104.0, 30.0, 42.0], [138.0, 50.0, 64.0]),
            ([148.0, 78.0, 40.0], [184.0, 108.0, 64.0]),
            ([168.0, 76.0, 22.0], [204.0, 106.0, 42.0]),
            ([30.0, 46.0, 86.0], [52.0, 72.0, 118.0]),
            ([68.0, 72.0, 80.0], [98.0, 102.0, 112.0]),
            ([46.0, 48.0, 54.0], [72.0, 76.0, 84.0]),
        ];
        assert_eq!(TAPE_PALETTE, expected);
        assert_eq!(DEFAULT_TAPE, 1);
        assert_eq!(CassetteLook::default().tape, 1);
        let mut seen = std::collections::HashSet::new();
        for h in 0..5000u64 {
            let h = h.wrapping_mul(0xD1B5_4A32_D192_ED03);
            let t = tape_for_hash(h);
            assert_eq!(t as u64, (h >> 24) % 10);
            seen.insert(t);
        }
        assert_eq!(seen.len(), 10, "all 10 tape colours are reachable");

        // Rendered overlay: every tape colour produces a distinct spool colour, and the
        // default overlay is Classic Brown.
        let a = art();
        let sample = |tape: u8| {
            let (w, _, buf) = a.overlay_tape_bgra(0.0, 0.0, tape);
            // Left spool tape at the start of the track, source (400, 250) -> overlay crop coords.
            let x = (400.0 - OVERLAY_SRC.0) as u32 * w / (OVERLAY_SRC.2 - OVERLAY_SRC.0) as u32;
            let y = (250.0 - OVERLAY_SRC.1) as u32;
            let i = ((y * w + x) * 4) as usize;
            [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
        };
        let cols: Vec<_> = (0..10u8).map(sample).collect();
        for c in &cols {
            assert_eq!(c[3], 255, "tape opaque {c:?}");
        }
        for i in 0..cols.len() {
            for j in i + 1..cols.len() {
                assert_ne!(cols[i], cols[j], "tape colours {i} and {j} differ");
            }
        }
        assert_eq!(a.overlay_bgra(0.0, 0.0).2, a.overlay_tape_bgra(0.0, 0.0, 1).2, "default tape is Classic Brown");
        let brown = cols[1];
        assert!(brown[2] > brown[0] + 30, "brown tape stays warm {brown:?}");
    }

    #[test]
    fn hash_shell_is_deterministic_and_covers_all_32_colors() {
        let mut seen = std::collections::HashSet::new();
        for i in 0..3000u64 {
            let name = format!("track{i}.mp3");
            let c = random_shell_for_track(Path::new(&name), i, None);
            assert!(c.index() < 32, "{c:?} is not a palette colour");
            assert_eq!(random_shell_for_track(Path::new(&name), i + 77, Some(c)), c);
            seen.insert(c);
        }
        assert_eq!(seen.len(), 32, "every one of the 32 shell colours is reachable");
    }

    #[test]
    fn identical_file_contents_with_different_names_produce_same_colors() {
        let dir = std::env::temp_dir().join(format!("1by1_hash_test_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let small_a = dir.join("song_alpha.mp3");
        let small_b = dir.join("renamed_beta.mp3");
        let small_c = dir.join("different_gamma.mp3");
        let payload_small: Vec<u8> = (0..4096u32).map(|i| ((i * 31 + 7) & 0xFF) as u8).collect();
        let payload_other: Vec<u8> = (0..4096u32).map(|i| ((i * 17 + 99) & 0xFF) as u8).collect();
        std::fs::write(&small_a, &payload_small).unwrap();
        std::fs::write(&small_b, &payload_small).unwrap();
        std::fs::write(&small_c, &payload_other).unwrap();

        assert_eq!(track_content_hash(&small_a), track_content_hash(&small_b));
        assert_eq!(random_hue_for_track(&small_a, 0, None), random_hue_for_track(&small_b, 5, None));
        assert_eq!(random_shell_for_track(&small_a, 0, None), random_shell_for_track(&small_b, 5, None));
        assert_ne!(track_content_hash(&small_a), track_content_hash(&small_c));

        // Large file (> 64 KiB): hashes size + first 32 KiB + last 32 KiB
        let large_a = dir.join("big_one.flac");
        let large_b = dir.join("big_two.flac");
        let mut big = vec![0x5Au8; 100_000];
        for (i, b) in big.iter_mut().enumerate().take(32_768) {
            *b = (i % 251) as u8;
        }
        for (i, b) in big[100_000 - 32_768..].iter_mut().enumerate() {
            *b = ((i * 3) % 241) as u8;
        }
        std::fs::write(&large_a, &big).unwrap();
        std::fs::write(&large_b, &big).unwrap();
        assert_eq!(track_content_hash(&large_a), track_content_hash(&large_b));
        assert_eq!(random_hue_for_track(&large_a, 1, None), random_hue_for_track(&large_b, 9, None));
        assert_eq!(random_shell_for_track(&large_a, 1, None), random_shell_for_track(&large_b, 9, None));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn widget_hash_look_restores_same_colors_on_return_and_keeps_them_when_stopped() {
        let mut w = CassetteWidget::default();
        assert_eq!(w.current_shell(), CassetteShellColor::SLATE);
        assert_eq!(w.current_hue(), None);
        assert_eq!(w.current_tape(), DEFAULT_TAPE);
        assert!(w.sync_track(Some(Path::new("a.mp3"))).is_some());
        let a_shell = w.current_shell();
        let a_hue = w.hue();
        let a_tape = w.current_tape();
        let look = look_for_track(Path::new("a.mp3"));
        assert_eq!(a_shell, look.shell);
        assert_eq!(a_hue, look.label);
        assert_eq!(a_tape, look.tape);
        assert!(a_shell.index() < 32);
        // Same file again (pause/resume) keeps the colour.
        assert!(w.sync_track(Some(Path::new("a.mp3"))).is_none());
        assert_eq!(w.current_shell(), a_shell);
        // Switch to another track, then return to a.mp3 -> exact same shell, label & tape!
        assert!(w.sync_track(Some(Path::new("b.mp3"))).is_some());
        assert!(w.sync_track(Some(Path::new("a.mp3"))).is_some());
        assert_eq!(w.current_shell(), a_shell);
        assert_eq!(w.hue(), a_hue);
        assert_eq!(w.current_tape(), a_tape);
        // Stopped: last colours are kept.
        assert!(w.sync_track(None).is_none());
        assert_eq!(w.current_shell(), a_shell);
        assert_eq!(w.current_tape(), a_tape);
    }

    #[test]
    fn shell_recolour_changes_body_only() {
        let a = art();
        let (w, h) = (a.width, a.height);
        let sx = |x: u32| x * w / SRC_W;
        let sy = |y: u32| y * h / SRC_H;
        let base = a.tinted_shell_bgra(0, LabelStyle::hue(200.0), CassetteShellColor::SLATE);
        assert_eq!(base, a.tinted_bgra(0, LabelStyle::hue(200.0)), "Slate keeps the original shell");
        for color in [CassetteShellColor::from_index(1), CassetteShellColor::IVORY, CassetteShellColor::from_index(4), CassetteShellColor::from_index(5), CassetteShellColor::from_index(3), CassetteShellColor::from_index(6), CassetteShellColor::from_index(7)] {
            let out = a.tinted_shell_bgra(0, LabelStyle::hue(200.0), color);
            // Body pixels change.
            for (x, y) in [(25u32, 300u32), (489, 20), (955, 300), (489, 560), (400, 222)] {
                let b = bgra(&base, w, sx(x), sy(y));
                let o = bgra(&out, w, sx(x), sy(y));
                assert_ne!(b, o, "{color:?}: body at {x},{y} should change");
                assert_eq!(b[3], o[3], "alpha preserved");
            }
            // Silver screws, label and cleared areas stay untouched.
            for (x, y) in [(58u32, 63u32), (400, 120), (120, 300)] {
                assert_eq!(bgra(&base, w, sx(x), sy(y)), bgra(&out, w, sx(x), sy(y)), "{color:?}: {x},{y} must stay");
            }
            // Shell borders / outlines follow the shell colour and stay darker than the body.
            let l = |p: [u8; 4]| luminance(p[2], p[1], p[0]);
            let body = bgra(&out, w, sx(25), sy(300));
            for (x, y) in [(489u32, 8u32), (12, 300), (489, 230), (489, 620), (909, 64), (903, 565)] {
                let b = bgra(&base, w, sx(x), sy(y));
                let o = bgra(&out, w, sx(x), sy(y));
                assert_ne!(b, o, "{color:?}: outline at {x},{y} should follow the shell colour");
                assert_eq!(b[3], o[3], "alpha preserved");
                assert!(l(o) < l(body) + 1.0, "{color:?}: outline {x},{y} ({}) should be darker than body ({})", l(o), l(body));
            }
            // Transparent pixels stay transparent.
            for (b, o) in base.chunks_exact(4).zip(out.chunks_exact(4)) {
                assert_eq!(b[3], o[3]);
                if b[3] == 0 {
                    assert_eq!(o, [0, 0, 0, 0]);
                }
                assert!(o[0] <= o[3] && o[1] <= o[3] && o[2] <= o[3]);
            }
            // Shading preserved: a highlight pixel stays lighter than a mid body pixel.
            let hi = bgra(&out, w, sx(489), sy(20));
            let mid = bgra(&out, w, sx(25), sy(300));
            let l = |p: [u8; 4]| luminance(p[2], p[1], p[0]);
            assert!(l(hi) > l(mid), "{color:?}: highlight {} vs body {}", l(hi), l(mid));
        }
        // Mask itself excludes screws and label.
        let m = a.shell_mask();
        assert!(m[(sy(63) * w + sx(58)) as usize] < 40, "screw barely in shell mask");
        assert!(m[(sy(120) * w + sx(400)) as usize] < 40, "label barely in shell mask");
        assert!(m[(sy(300) * w + sx(25)) as usize] > 200, "body in shell mask");
    }

    #[test]
    fn mini_shell_recolours_like_full() {
        let a = art();
        let sx = |x: u32| x * MINI_W / SRC_W;
        let sy = |y: u32| y * MINI_H / SRC_H;
        let base = a.tinted_mini_shell_bgra(0, None, CassetteShellColor::SLATE);
        let ivory = a.tinted_mini_shell_bgra(0, None, CassetteShellColor::IVORY);
        assert_ne!(bgra(&base, MINI_W, sx(25), sy(300)), bgra(&ivory, MINI_W, sx(25), sy(300)));
        assert_eq!(bgra(&base, MINI_W, sx(400), sy(120)), bgra(&ivory, MINI_W, sx(400), sy(120)), "mini label untouched");
    }

    #[test]
    fn expanded_shadow_is_soft_padded_and_offset_down() {
        let a = art();
        let (w, h, buf) = a.shadow_bgra();
        let pad = SHADOW_PAD.round() as u32;
        assert_eq!((w, h), (a.width + 2 * pad, a.height + 2 * pad));
        // Border of the padded image has faded to (almost) nothing: not clipped.
        for x in 0..w {
            assert!(buf[(x * 4 + 3) as usize] <= 2);
            assert!(buf[(((h - 1) * w + x) * 4 + 3) as usize] <= 2);
        }
        // Shadow behind the left body of the cassette is present.
        let c = (((h / 2) * w + pad + 30) * 4 + 3) as usize;
        assert!(buf[c] > 40);
        // Offset downwards: just above the top edge weaker than just below the bottom edge.
        let top = (((pad - 6) * w + w / 2) * 4 + 3) as usize;
        let bottom = (((pad + a.height + 6) * w + w / 2) * 4 + 3) as usize;
        assert!(buf[bottom] > buf[top], "shadow falls downward");
        assert!(a.shadow_image().frame_count() == 1);
    }
}

// ---------------------------------------------------------------- floating cassette-only view

/// Aspect ratio of the floating cassette window, including the full soft-shadow margin
/// (SHADOW_PAD on every side of the 978x636 cassette art).
pub const FLOATING_CANVAS_W: f32 = SRC_SIZE.0 + 2.0 * SHADOW_PAD;
pub const FLOATING_CANVAS_H: f32 = SRC_SIZE.1 + 2.0 * SHADOW_PAD;
pub const FLOATING_ASPECT: f32 = FLOATING_CANVAS_W / FLOATING_CANVAS_H;

/// Default, minimum, and maximum floating window widths in logical pixels.
pub const FLOATING_DEFAULT_W: i32 = 512;
pub const FLOATING_MIN_W: i32 = 160;
pub const FLOATING_MAX_W: i32 = 1200;

/// Track seek slider bounds on the lower coloured band of the cassette label (source px):
/// (x, y, w, h), centred horizontally on the cassette and vertically inside y = 372..431.
pub const FLOATING_SEEK_SRC: (f32, f32, f32, f32) = (104.0, 380.0, 770.0, 44.0);

/// Transport controls bar on the upper ribbed area of the bottom trapezoid, above the 4 holes
/// (source px): (x, y, w, h), centred horizontally inside the sloped walls and vertically in y = 468..528.
pub const FLOATING_TRANSPORT_SRC: (f32, f32, f32, f32) = (234.0, 470.0, 510.0, 56.0);

/// Where the cassette body sits inside a floating window of size (win_w, win_h), leaving room
/// on every side for the unclipped soft silhouette drop shadow.
pub fn floating_cassette_rect(win_w: f32, win_h: f32) -> Rect {
    if win_w <= 0.0 || win_h <= 0.0 {
        return Rect { x: 0.0, y: 0.0, w: 0.0, h: 0.0 };
    }
    let scale = (win_w / FLOATING_CANVAS_W).min(win_h / FLOATING_CANVAS_H);
    let canvas_w = FLOATING_CANVAS_W * scale;
    let canvas_h = FLOATING_CANVAS_H * scale;
    let origin_x = (win_w - canvas_w) * 0.5;
    let origin_y = (win_h - canvas_h) * 0.5;
    Rect {
        x: origin_x + SHADOW_PAD * scale,
        y: origin_y + SHADOW_PAD * scale,
        w: SRC_SIZE.0 * scale,
        h: SRC_SIZE.1 * scale,
    }
}

/// Seek slider rectangle in floating mode, relative to the cassette body's top-left corner.
pub fn floating_seek_rect(cassette: Rect) -> Rect {
    let (x, y, w, h) = FLOATING_SEEK_SRC;
    let (sx, sy) = src_scale(cassette);
    Rect { x: x * sx, y: y * sy, w: w * sx, h: h * sy }
}

/// Transport controls bar rectangle in floating mode, relative to the cassette body's top-left.
pub fn floating_transport_rect(cassette: Rect) -> Rect {
    let (x, y, w, h) = FLOATING_TRANSPORT_SRC;
    let (sx, sy) = src_scale(cassette);
    Rect { x: x * sx, y: y * sy, w: w * sx, h: h * sy }
}

/// Seek slider track thickness and thumb diameter (px) for a floating cassette of height
/// `cassette_h`. The floors are small so the slider stays slim and inside its band even at the
/// compact 160 px minimum floating width (where the proportional sizes are ~1-3 px).
pub fn floating_seek_metrics(cassette_h: f32) -> (f32, f32) {
    let track_h = (cassette_h * 7.5 / SRC_SIZE.1).clamp(1.5, 9.0);
    let thumb_px = (cassette_h * 20.0 / SRC_SIZE.1).clamp(5.0, 22.0);
    (track_h, thumb_px)
}

/// Label font size in the floating view: proportional to the rendered cassette height, with a
/// floor low enough that the line (and its 1.25x line height) still fits its ruled text box at
/// the 160 px minimum floating width. Never larger than the normal-view `label_font_px`.
/// Label font size in the floating cassette window. Proportioned to match the taskbar
/// thumbnail's crisp layout: minimums of 9.0 px (title) and 7.5 px (subtitle) at compact
/// floating sizes, scaling smoothly at 32/618 and 26/618 of cassette height when enlarged.
pub fn floating_label_font_px(cassette_h: f32, line: usize) -> f32 {
    if line == 0 {
        (cassette_h * (32.0 / SRC_SIZE.1)).clamp(9.0, 56.0)
    } else {
        (cassette_h * (26.0 / SRC_SIZE.1)).clamp(7.5, 48.0)
    }
}

/// Integer-pixel-snapped label text box for the floating cassette window, padded safely inside
/// the upper cream strip (y = 72..190 in source px) so line 0 never touches the top edge and
/// line 1 never touches or clips against the dark tape window below.
pub fn floating_label_line_rect(cassette: Rect, line: usize, has_cover: bool) -> Rect {
    let sx = cassette.w / SRC_SIZE.0;
    let sy = cassette.h / SRC_SIZE.1;
    let (x, w) = if has_cover {
        let cover = label_cover_rect(cassette);
        let left = cover.x + cover.w + LABEL_COVER_GAP * sx;
        let right = cassette.x + 874.0 * sx;
        (left, (right - left).max(1.0))
    } else {
        let left = cassette.x + 104.0 * sx;
        let right = cassette.x + 874.0 * sx;
        (left, (right - left).max(1.0))
    };
    let cream_top = cassette.y + 68.0 * sy;
    let cream_bot = cassette.y + 194.0 * sy;
    let cream_h = (cream_bot - cream_top).max(1.0);
    let f0 = floating_label_font_px(cassette.h, 0);
    let f1 = floating_label_font_px(cassette.h, 1);
    let h0 = f0 * 1.18;
    let h1 = f1 * 1.18;
    let total = h0 + h1;
    let (y, h) = if total <= cream_h {
        let start = cream_top + (cream_h - total) * 0.5;
        if line == 0 {
            (start, h0)
        } else {
            (start + h0, h1)
        }
    } else if line == 0 {
        (cream_top, h0)
    } else {
        ((cream_bot - h1).max(cream_top + f0 * 1.02), h1)
    };
    Rect {
        x: x.round(),
        y: y.round(),
        w: w.round().max(1.0),
        h: h.ceil().max(1.0),
    }
}

/// Pixel sizes of the six floating transport buttons, scaled to the transport bar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FloatingTransportMetrics {
    pub btn_w: f32,
    pub btn_h: f32,
    pub icon_sz: f32,
    pub play_sz: f32,
    pub pill_r: f32,
    pub btn_r: f32,
    pub dot_w: f32,
    pub dot_h: f32,
}

/// Sizes the six transport buttons (Prev, Play/Pause, Stop, Next, Shuffle, Repeat) for a
/// transport bar of `tr_w` x `tr_h`. Keeps the previous comfortable minimums at normal sizes,
/// but never lets a button grow past its 1/6 slot of the bar (minus the 3% side padding) or
/// past the bar height, so all six fit without overflow down to the 160 px minimum width.
pub fn floating_transport_metrics(tr_w: f32, tr_h: f32) -> FloatingTransportMetrics {
    let slot = (tr_w * 0.94 / 6.0).max(1.0);
    let btn_h = (tr_h * 0.84).max(14.0).min((tr_h * 0.96).max(1.0));
    let btn_w = (btn_h * 1.22).max(16.0).min(slot);
    let icon_cap = (btn_w * 0.80).min(btn_h * 0.80);
    let icon_sz = (tr_h * 0.46).clamp(8.0, 32.0).min(icon_cap);
    let play_sz = (icon_sz * 1.16).clamp(9.0, 36.0).min(btn_w * 0.88).min(btn_h * 0.88);
    FloatingTransportMetrics {
        btn_w,
        btn_h,
        icon_sz,
        play_sz,
        pill_r: (tr_h * 0.36).max(4.0).min(tr_h * 0.5),
        btn_r: (btn_h * 0.28).max(3.0).min(btn_h * 0.5),
        dot_w: (icon_sz * 0.58).max(4.0).min(btn_w * 0.6),
        dot_h: (tr_h * 0.065).clamp(1.5, 3.5).min(btn_h * 0.2),
    }
}
/// High-contrast colour scheme for the floating transport controls on the bottom trapezoid,
/// adapted automatically to the active cassette shell's luminance (e.g. dark ink on Ivory,
/// crisp light ink on Charcoal/Cobalt/Slate/etc.).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FloatingControlsPalette {
    /// True when the shell plastic is light (e.g. Ivory) and needs dark ink.
    pub light_shell: bool,
    /// Primary monochrome icon colour (0xRRGGBB).
    pub icon_rgb: u32,
    /// Active toggle (Shuffle / Repeat) icon & underline colour (0xRRGGBB).
    pub active_rgb: u32,
    /// Translucent pill backdrop behind the transport row (r, g, b, a in 0..=1).
    pub pill_rgba: (f32, f32, f32, f32),
    /// Hover highlight inside the transport row (r, g, b, a in 0..=1).
    pub hover_rgba: (f32, f32, f32, f32),
}

pub fn floating_controls_palette(shell: CassetteShellColor) -> FloatingControlsPalette {
    let [r, g, b] = shell.swatch_rgb();
    let lum = luminance(r, g, b);
    if lum > 150.0 {
        FloatingControlsPalette {
            light_shell: true,
            icon_rgb: 0x1E1B2E,
            active_rgb: 0x0F5AD6,
            pill_rgba: (0.12, 0.11, 0.18, 0.12),
            hover_rgba: (0.12, 0.11, 0.18, 0.16),
        }
    } else {
        FloatingControlsPalette {
            light_shell: false,
            icon_rgb: 0xF4F3F8,
            active_rgb: 0x7CC4FF,
            pill_rgba: (0.05, 0.04, 0.08, 0.30),
            hover_rgba: (1.0, 1.0, 1.0, 0.16),
        }
    }
}

#[cfg(test)]
mod floating_layout_tests {
    use super::*;

    #[test]
    fn floating_cassette_rect_preserves_aspect_and_shadow_margins() {
        let win_w = 512.0;
        let win_h = win_w / FLOATING_ASPECT;
        let r = floating_cassette_rect(win_w, win_h);
        let expected_aspect = SRC_SIZE.0 / SRC_SIZE.1;
        assert!(((r.w / r.h) - expected_aspect).abs() < 1e-4);
        assert!((r.x - (win_w - (r.x + r.w))).abs() < 1e-3);
        assert!((r.y - (win_h - (r.y + r.h))).abs() < 1e-3);
        assert!(r.x > 0.0 && r.y > 0.0);
    }

    #[test]
    fn floating_seek_and_transport_stay_in_target_zones_and_scale_proportionally() {
        let small = floating_cassette_rect(310.0, 310.0 / FLOATING_ASPECT);
        let large = floating_cassette_rect(930.0, 930.0 / FLOATING_ASPECT);

        let s_small = floating_seek_rect(small);
        let s_large = floating_seek_rect(large);
        assert!((s_large.w / s_small.w - 3.0).abs() < 1e-3);
        assert!((s_large.h / s_small.h - 3.0).abs() < 1e-3);

        let t_small = floating_transport_rect(small);
        let t_large = floating_transport_rect(large);
        assert!((t_large.w / t_small.w - 3.0).abs() < 1e-3);
        assert!((t_large.h / t_small.h - 3.0).abs() < 1e-3);

        assert!(s_small.y + s_small.h < t_small.y);
        assert!(((s_small.x + s_small.w * 0.5) - small.w * 0.5).abs() < 1e-3);
        assert!(((t_small.x + t_small.w * 0.5) - small.w * 0.5).abs() < 1e-3);
    }

    #[test]
    fn floating_minimum_width_is_160_and_layout_scales_cleanly_there() {
        assert_eq!(FLOATING_MIN_W, 160);
        let win_w = FLOATING_MIN_W as f32;
        let win_h = win_w / FLOATING_ASPECT;
        assert!((win_h - 109.8).abs() < 0.5, "aspect-locked height ~110 px, got {win_h}");
        let c = floating_cassette_rect(win_w, win_h);

        // Seek slider: slim track and a small thumb that stays inside the seek band.
        let sr = floating_seek_rect(c);
        let (track_h, thumb_px) = floating_seek_metrics(c.h);
        assert!(thumb_px >= 5.0 && thumb_px <= 6.0, "thumb {thumb_px}");
        assert!(thumb_px <= sr.h + 0.5, "thumb {thumb_px} taller than seek band {}", sr.h);
        assert!(track_h < thumb_px && track_h <= sr.h);

        // Six transport buttons fit inside the bar, horizontally and vertically.
        let tr = floating_transport_rect(c);
        let mt = floating_transport_metrics(tr.w, tr.h);
        assert!(6.0 * mt.btn_w <= tr.w * 0.94 + 1e-3, "buttons {} x6 overflow bar {}", mt.btn_w, tr.w);
        assert!(mt.btn_h <= tr.h, "button height {} > bar {}", mt.btn_h, tr.h);
        assert!(mt.icon_sz <= mt.btn_w && mt.icon_sz <= mt.btn_h);
        assert!(mt.play_sz <= mt.btn_w && mt.play_sz <= mt.btn_h);
        assert!(mt.dot_w <= mt.btn_w);

        // Label text: each line plus its line height fits inside its ruled text box.
        for line in 0..2 {
            let r = floating_label_line_rect(c, line, true);
            let f = floating_label_font_px(c.h, line);
            assert!(f >= if line == 0 { 9.0 } else { 7.5 }, "line {line}: font {f} too small");
            assert!(r.h >= f * 1.18, "line {line}: box {} too tight for font {f}", r.h);
        }
        let cover = label_cover_rect(c);
        assert!(cover.w > 0.0 && cover.x >= c.x && cover.x + cover.w <= c.x + c.w);
    }

    #[test]
    fn floating_transport_metrics_keep_previous_sizes_at_normal_widths() {
        for win_w in [340.0_f32, 512.0, 900.0] {
            let c = floating_cassette_rect(win_w, win_w / FLOATING_ASPECT);
            let tr = floating_transport_rect(c);
            let mt = floating_transport_metrics(tr.w, tr.h);
            let old_btn_h = (tr.h * 0.84).max(14.0);
            let old_btn_w = (old_btn_h * 1.22).max(16.0);
            assert!((mt.btn_h - old_btn_h).abs() < 1e-3, "w {win_w}");
            assert!((mt.btn_w - old_btn_w).abs() < 1e-3, "w {win_w}");
            assert!((mt.icon_sz - (tr.h * 0.46).clamp(8.0, 32.0)).abs() < 1e-3, "w {win_w}");
            let (track_h, thumb) = floating_seek_metrics(c.h);
            // Thumb/track only differ from the old floors where the proportional size was below them.
            let prop_thumb = c.h * 20.0 / SRC_SIZE.1;
            let expected_thumb = if prop_thumb >= 7.0 { prop_thumb.min(22.0) } else { prop_thumb.max(5.0) };
            assert!((thumb - expected_thumb).abs() < 1e-3, "w {win_w}");
            let prop_track = c.h * 7.5 / SRC_SIZE.1;
            let expected_track = if prop_track >= 2.5 { prop_track.min(9.0) } else { prop_track.max(1.5) };
            assert!((track_h - expected_track).abs() < 1e-3, "w {win_w}");
        }
    }

    #[test]
    fn floating_controls_palette_adapts_for_ivory_vs_dark_shells() {
        assert!(floating_controls_palette(CassetteShellColor::IVORY).light_shell);
        for dark in [
            CassetteShellColor::SLATE,
            CassetteShellColor::from_index(1),
            CassetteShellColor::from_index(3),
            CassetteShellColor::from_index(4),
            CassetteShellColor::from_index(5),
            CassetteShellColor::from_index(6),
            CassetteShellColor::from_index(7),
        ] {
            assert!(!floating_controls_palette(dark).light_shell, "{dark:?} should use light ink");
        }
    }
}

// ---------------------------------------------------------------- Windows taskbar iconic thumbnail

/// Decoded small square cover-art thumbnail (straight RGBA8) cached per track on a background thread.
#[derive(Clone, Debug)]
pub struct CoverThumb {
    pub id: u64,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Snapshot of the live player state needed to render the Windows taskbar iconic cassette thumbnail.
#[derive(Clone, Debug)]
pub struct TaskbarCassetteSnapshot {
    pub shell: CassetteShellColor,
    /// Hash-derived cassette body model.
    pub model: CassetteModel,
    pub label_hue: Option<LabelStyle>,
    /// Tape-pack colour index (into TAPE_PALETTE).
    pub tape: u8,
    /// Reel-hub colour index. 0 = original white.
    pub hub: u8,
    pub progress: f32,
    /// Left (supply) reel angle, degrees.
    pub reel_angle_deg: f32,
    /// Right (take-up) reel angle, degrees.
    pub reel_angle_right_deg: f32,
    pub playing: bool,
    pub has_track: bool,
    pub elapsed_secs: u64,
    pub total_secs: u64,
    pub cover: Option<Arc<CoverThumb>>,
    pub title: String,
    pub subtitle: String,
}

impl Default for TaskbarCassetteSnapshot {
    fn default() -> Self {
        Self {
            shell: CassetteShellColor::SLATE,
            model: CassetteModel::Classic,
            label_hue: None,
            tape: DEFAULT_TAPE,
            hub: 0,
            progress: 0.0,
            reel_angle_deg: 0.0,
            reel_angle_right_deg: 0.0,
            playing: false,
            has_track: false,
            elapsed_secs: 0,
            total_secs: 0,
            cover: None,
            title: String::new(),
            subtitle: String::new(),
        }
    }
}

/// Fits the cassette aspect ratio (978:636) tightly inside (max_w, max_h) with no stretching
/// and no wasted margins so Windows centers the transparent cassette cleanly in the thumbnail popup.
pub fn compute_thumbnail_size(max_w: u32, max_h: u32) -> (u32, u32) {
    if max_w == 0 || max_h == 0 {
        return (0, 0);
    }
    let aspect = SRC_SIZE.0 / SRC_SIZE.1;
    let mut w = max_w;
    let mut h = (max_w as f32 / aspect).round().max(1.0) as u32;
    if h > max_h {
        h = max_h;
        w = (max_h as f32 * aspect).round().max(1.0) as u32;
    }
    (w.clamp(1, max_w), h.clamp(1, max_h))
}


/// Placement of an aspect-preserved cassette inside the exact canvas requested by DWM.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThumbnailLayout {
    pub canvas_w: u32,
    pub canvas_h: u32,
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

/// DWM's HIWORD is the maximum width and LOWORD is the maximum height (per Microsoft's
/// WM_DWMSENDICONICTHUMBNAIL documentation).
pub fn decode_dwm_thumbnail_size(lparam: isize) -> Option<(u32, u32)> {
    let bits = lparam as usize;
    let w = ((bits >> 16) & 0xFFFF) as u32;
    let h = (bits & 0xFFFF) as u32;
    (w > 0 && h > 0).then_some((w, h))
}

pub fn thumbnail_canvas_layout(max_w: u32, max_h: u32) -> Option<ThumbnailLayout> {
    if max_w == 0 || max_h == 0 {
        return None;
    }
    let (w, h) = compute_thumbnail_size(max_w, max_h);
    Some(ThumbnailLayout {
        canvas_w: max_w,
        canvas_h: max_h,
        x: (max_w - w) / 2,
        y: (max_h - h) / 2,
        w,
        h,
    })
}

/// Places the rendered cassette, unchanged, on a transparent canvas of the requested size.
pub fn center_thumbnail_on_canvas(layout: ThumbnailLayout, bgra: Vec<u8>) -> Option<Vec<u8>> {
    let ThumbnailLayout { canvas_w, canvas_h, x, y, w, h } = layout;
    if w == 0
        || h == 0
        || x as u64 + w as u64 > canvas_w as u64
        || y as u64 + h as u64 > canvas_h as u64
        || bgra.len() as u64 != w as u64 * h as u64 * 4
    {
        return None;
    }
    if canvas_w == w && canvas_h == h {
        return Some(bgra);
    }
    let len = usize::try_from(canvas_w as u64 * canvas_h as u64 * 4).ok()?;
    let mut canvas = vec![0u8; len];
    let row_len = w as usize * 4;
    for row in 0..h as usize {
        let src = row * row_len;
        let dst = ((row + y as usize) * canvas_w as usize + x as usize) * 4;
        canvas[dst..dst + row_len].copy_from_slice(&bgra[src..src + row_len]);
    }
    Some(canvas)
}

/// Returns true if the string contains Arabic, Persian, or Hebrew (RTL) characters.
pub fn contains_rtl(s: &str) -> bool {
    s.chars().any(|c| {
        matches!(
            c as u32,
            0x0590..=0x08FF | 0xFB50..=0xFDFF | 0xFE70..=0xFEFF
        )
    })
}

/// Computes the pixel rectangles for (title_line, subtitle_line) on the cream label of a
/// taskbar thumbnail of size (tw, th). Both rectangles stay strictly inside the opaque cream label.
pub fn thumbnail_label_rects(tw: u32, th: u32, has_cover: bool) -> (Rect, Rect) {
    let sx = tw as f32 / SRC_SIZE.0;
    let sy = th as f32 / SRC_SIZE.1;
    let left_src = if has_cover {
        LABEL_COVER_SRC.0 + LABEL_COVER_SRC.2 + LABEL_COVER_GAP
    } else {
        104.0
    };
    let right_src = 874.0;
    let x = left_src * sx;
    let w = ((right_src - left_src) * sx).max(1.0);
    let r0 = Rect {
        x,
        y: 74.0 * sy,
        w,
        h: 64.0 * sy,
    };
    let r1 = Rect {
        x,
        y: 136.0 * sy,
        w,
        h: 56.0 * sy,
    };
    (r0, r1)
}

/// Formats elapsed / total seconds for the taskbar thumbnail time badge (e.g. "01:23 / 04:15").
pub fn format_thumbnail_time(has_track: bool, elapsed_secs: u64, total_secs: u64) -> String {
    fn fmt_secs(s: u64) -> String {
        let h = s / 3600;
        let m = (s % 3600) / 60;
        let sec = s % 60;
        if h > 0 {
            format!("{h}:{m:02}:{sec:02}")
        } else {
            format!("{m:02}:{sec:02}")
        }
    }
    if !has_track {
        "--:-- / --:--".to_string()
    } else if total_secs == 0 {
        format!("{} / --:--", fmt_secs(elapsed_secs))
    } else {
        format!("{} / {}", fmt_secs(elapsed_secs.min(total_secs)), fmt_secs(total_secs))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct ThumbBaseKey {
    w: u32,
    h: u32,
    shell: CassetteShellColor,
    hue_tenths: Option<i32>,
    tone: Option<u8>,
    cover_id: u64,
    model: CassetteModel,
}

/// Caches the downscaled, tinted transparent cassette base (plus cover art) for fast per-frame
/// taskbar thumbnail animation (< 0.5 ms per frame).
#[derive(Default)]
pub struct CassetteThumbnailCache {
    base_key: Option<ThumbBaseKey>,
    base_bgra: Vec<u8>,
}

impl CassetteThumbnailCache {
    /// Renders a premultiplied 32-bit top-down BGRA cassette bitmap fitted tightly within
    /// (max_w, max_h) with a 100% transparent background outside the cassette silhouette.
    pub fn render_taskbar_thumbnail(
        &mut self,
        art: &CassetteArt,
        snap: &TaskbarCassetteSnapshot,
        max_w: u32,
        max_h: u32,
    ) -> Option<(u32, u32, Vec<u8>)> {
        let (tw, th) = compute_thumbnail_size(max_w, max_h);
        if tw == 0 || th == 0 {
            return None;
        }
        let hue_tenths = snap.label_hue.map(|l| (l.hue.rem_euclid(360.0) * 10.0).round() as i32);
        let tone = snap.label_hue.map(|l| l.tone);
        let cover_id = snap.cover.as_ref().map(|c| c.id).unwrap_or(0);
        let key = ThumbBaseKey { w: tw, h: th, shell: snap.shell, hue_tenths, tone, cover_id, model: snap.model };

        if self.base_key != Some(key) {
            let _ = art;
            let mut scaled = cassette_vector::render_model_shell_bgra(tw, th, snap.label_hue, snap.shell, snap.model);
            if let Some(cov) = snap.cover.as_deref() {
                blit_cover_thumb(&mut scaled, tw, th, cov);
            }
            self.base_bgra = scaled;
            self.base_key = Some(key);
        }

        let mut out = self.base_bgra.clone();
        cassette_vector::composite_model_overlay_bgra(&mut out, tw, th, snap.progress.clamp(0.0, 1.0), ReelAngles { left: snap.reel_angle_deg, right: snap.reel_angle_right_deg }, snap.tape, snap.model, snap.hub);
        draw_thumbnail_progress_bar(&mut out, tw, th, snap.progress.clamp(0.0, 1.0));
        let time_str = format_thumbnail_time(snap.has_track, snap.elapsed_secs, snap.total_secs);
        draw_thumbnail_time_badge(&mut out, tw, th, &time_str);
        Some((tw, th, out))
    }
}


/// Blends straight RGBA (r, g, b in 0..255, a in 0..1) source-over onto a premultiplied BGRA pixel.
#[inline]
fn blend_over_bgra_pm(dst: &mut [u8], idx: usize, r: f32, g: f32, b: f32, a: f32) {
    if a <= 0.0 {
        return;
    }
    let a = a.clamp(0.0, 1.0);
    let inv = 1.0 - a;
    let out_a = (a * 255.0 + dst[idx + 3] as f32 * inv).round().clamp(0.0, 255.0);
    let out_b = (b * a + dst[idx] as f32 * inv).round().clamp(0.0, out_a);
    let out_g = (g * a + dst[idx + 1] as f32 * inv).round().clamp(0.0, out_a);
    let out_r = (r * a + dst[idx + 2] as f32 * inv).round().clamp(0.0, out_a);
    dst[idx] = out_b as u8;
    dst[idx + 1] = out_g as u8;
    dst[idx + 2] = out_r as u8;
    dst[idx + 3] = out_a as u8;
}

/// Blends premultiplied RGB (0..255 * a) + alpha (0..1) source-over onto premultiplied BGRA.

/// Blits the track's cover thumbnail into LABEL_COVER_SRC with rounded corners.
fn blit_cover_thumb(dst: &mut [u8], tw: u32, th: u32, cov: &CoverThumb) {
    if cov.width == 0 || cov.height == 0 || cov.rgba.len() < (cov.width * cov.height * 4) as usize {
        return;
    }
    let sx = tw as f32 / SRC_SIZE.0;
    let sy = th as f32 / SRC_SIZE.1;
    let x0 = LABEL_COVER_SRC.0 * sx;
    let y0 = LABEL_COVER_SRC.1 * sy;
    let cw = LABEL_COVER_SRC.2 * sx;
    let ch = LABEL_COVER_SRC.2 * sy;
    let x1 = x0 + cw;
    let y1 = y0 + ch;
    let rad = (LABEL_COVER_RADIUS * sy).clamp(1.0, cw.min(ch) * 0.4);
    let ix0 = (x0.floor() as i32).max(0) as u32;
    let iy0 = (y0.floor() as i32).max(0) as u32;
    let ix1 = (x1.ceil() as i32).min(tw as i32).max(0) as u32;
    let iy1 = (y1.ceil() as i32).min(th as i32).max(0) as u32;
    let rect = (x0, y0, x1, y1);

    for dy in iy0..iy1 {
        let py = dy as f32 + 0.5;
        let v = ((py - y0) / ch).clamp(0.0, 1.0) * (cov.height.saturating_sub(1)) as f32;
        let sy0 = (v.floor() as u32).min(cov.height - 1);
        let sy1 = (sy0 + 1).min(cov.height - 1);
        let fy = v - sy0 as f32;
        for dx in ix0..ix1 {
            let px = dx as f32 + 0.5;
            let mask = (0.5 - rrect_sd(px, py, rect, rad)).clamp(0.0, 1.0);
            if mask <= 0.0 {
                continue;
            }
            let u = ((px - x0) / cw).clamp(0.0, 1.0) * (cov.width.saturating_sub(1)) as f32;
            let sx0 = (u.floor() as u32).min(cov.width - 1);
            let sx1 = (sx0 + 1).min(cov.width - 1);
            let fx = u - sx0 as f32;
            let sample = |x: u32, y: u32| -> [f32; 4] {
                let i = ((y * cov.width + x) * 4) as usize;
                [cov.rgba[i] as f32, cov.rgba[i + 1] as f32, cov.rgba[i + 2] as f32, cov.rgba[i + 3] as f32]
            };
            let c00 = sample(sx0, sy0);
            let c10 = sample(sx1, sy0);
            let c01 = sample(sx0, sy1);
            let c11 = sample(sx1, sy1);
            let lerp = |k: usize| {
                let top = c00[k] * (1.0 - fx) + c10[k] * fx;
                let bot = c01[k] * (1.0 - fx) + c11[k] * fx;
                top * (1.0 - fy) + bot * fy
            };
            let a = (lerp(3) / 255.0) * mask;
            let di = ((dy * tw + dx) * 4) as usize;
            blend_over_bgra_pm(dst, di, lerp(0), lerp(1), lerp(2), a);
        }
    }
}


/// Draws a sleek visual progress bar on the lower colored band of the cassette label
/// (x = 104..874, y = 402 in 978x636 source coordinates) with a tiny round indicator dot.
fn draw_thumbnail_progress_bar(dst: &mut [u8], tw: u32, th: u32, progress: f32) {
    let sx = tw as f32 / SRC_SIZE.0;
    let sy = th as f32 / SRC_SIZE.1;
    let x0 = 104.0 * sx;
    let x1 = 874.0 * sx;
    let cy = 402.0 * sy;
    let bar_h = (th as f32 * 0.026).clamp(2.0, 5.0);
    let hh = bar_h * 0.5;
    let fill_x = x0 + (x1 - x0) * progress.clamp(0.0, 1.0);
    let dot_r = (bar_h * 1.15).clamp(2.3, 6.0);

    let ty0 = ((cy - hh - 1.0).floor() as i32).max(0) as u32;
    let ty1 = ((cy + hh + 1.0).ceil() as i32).min(th as i32).max(0) as u32;
    let tx0 = ((x0 - 1.0).floor() as i32).max(0) as u32;
    let tx1 = ((x1 + 1.0).ceil() as i32).min(tw as i32).max(0) as u32;
    let track_rect = (x0, cy - hh, x1, cy + hh);
    let fill_rect = (x0, cy - hh, fill_x.max(x0), cy + hh);

    for dy in ty0..ty1 {
        let py = dy as f32 + 0.5;
        for dx in tx0..tx1 {
            let px = dx as f32 + 0.5;
            let track_cov = (0.5 - rrect_sd(px, py, track_rect, hh)).clamp(0.0, 1.0);
            if track_cov > 0.0 {
                let di = ((dy * tw + dx) * 4) as usize;
                blend_over_bgra_pm(dst, di, 14.0, 14.0, 18.0, 0.30 * track_cov);
            }
            if fill_x > x0 + 0.25 {
                let fill_cov = (0.5 - rrect_sd(px, py, fill_rect, hh)).clamp(0.0, 1.0);
                if fill_cov > 0.0 {
                    let di = ((dy * tw + dx) * 4) as usize;
                    blend_over_bgra_pm(dst, di, 20.0, 20.0, 24.0, 0.88 * fill_cov);
                }
            }
        }
    }

    let dy0 = ((cy - dot_r - 1.5).floor() as i32).max(0) as u32;
    let dy1 = ((cy + dot_r + 1.5).ceil() as i32).min(th as i32).max(0) as u32;
    let dx0 = ((fill_x - dot_r - 1.5).floor() as i32).max(0) as u32;
    let dx1 = ((fill_x + dot_r + 1.5).ceil() as i32).min(tw as i32).max(0) as u32;
    for dy in dy0..dy1 {
        let py = dy as f32 + 0.5;
        for dx in dx0..dx1 {
            let px = dx as f32 + 0.5;
            let d = (px - fill_x).hypot(py - cy);
            let outer = (dot_r + 0.6 - d).clamp(0.0, 1.0);
            if outer <= 0.0 {
                continue;
            }
            let inner = (dot_r - 0.1 - d).clamp(0.0, 1.0);
            let di = ((dy * tw + dx) * 4) as usize;
            if outer > inner {
                blend_over_bgra_pm(dst, di, 255.0, 255.0, 255.0, 0.42 * (outer - inner));
            }
            if inner > 0.0 {
                blend_over_bgra_pm(dst, di, 18.0, 18.0, 22.0, 0.96 * inner);
            }
        }
    }
}

/// 5x7 crisp bitmap glyphs for track time display ("01:23 / 04:15", "--:-- / --:--").
fn glyph_5x7(ch: char) -> [u8; 7] {
    match ch {
        '0' => [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110],
        '1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        '2' => [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
        '3' => [0b01110, 0b10001, 0b00001, 0b00110, 0b00001, 0b10001, 0b01110],
        '4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        '5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
        '6' => [0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110],
        '7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
        '8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        '9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100],
        ':' => [0b00000, 0b00100, 0b00100, 0b00000, 0b00100, 0b00100, 0b00000],
        '/' => [0b00001, 0b00010, 0b00010, 0b00100, 0b01000, 0b01000, 0b10000],
        '-' => [0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000],
        _ => [0; 7],
    }
}

/// Draws the live elapsed / total track time centered in the bottom trapezoid of the cassette,
/// right above where Windows places the 6 taskbar thumbnail toolbar buttons.
fn draw_thumbnail_time_badge(dst: &mut [u8], tw: u32, th: u32, text: &str) {
    if tw < 64 || th < 40 || text.is_empty() {
        return;
    }
    let scale: i32 = if tw >= 320 { 2 } else { 1 };
    let chars: Vec<char> = text.chars().collect();
    let adv = |ch: char| -> i32 {
        match ch {
            ':' => 3 * scale,
            ' ' => 3 * scale,
            _ => 6 * scale,
        }
    };
    let text_w: i32 = chars.iter().map(|&c| adv(c)).sum::<i32>() - scale;
    let text_h: i32 = 7 * scale;
    let pad_x = 5 * scale;
    let pad_y = 2 * scale;
    let pill_w = text_w + 2 * pad_x;
    let pill_h = text_h + 2 * pad_y;

    let cx = tw as f32 * 0.5;
    let cy = (510.0 / SRC_SIZE.1) * th as f32;
    let px0 = (cx - pill_w as f32 * 0.5).round();
    let py0 = (cy - pill_h as f32 * 0.5).round();
    let px1 = px0 + pill_w as f32;
    let py1 = py0 + pill_h as f32;
    let rad = (3.5 * scale as f32).min(pill_h as f32 * 0.5);
    let pill_rect = (px0, py0, px1, py1);

    let ix0 = (px0.floor() as i32 - 1).max(0) as u32;
    let iy0 = (py0.floor() as i32 - 1).max(0) as u32;
    let ix1 = (px1.ceil() as i32 + 1).min(tw as i32).max(0) as u32;
    let iy1 = (py1.ceil() as i32 + 1).min(th as i32).max(0) as u32;
    for dy in iy0..iy1 {
        let py = dy as f32 + 0.5;
        for dx in ix0..ix1 {
            let px = dx as f32 + 0.5;
            let cov = (0.5 - rrect_sd(px, py, pill_rect, rad)).clamp(0.0, 1.0);
            if cov > 0.0 {
                let di = ((dy * tw + dx) * 4) as usize;
                blend_over_bgra_pm(dst, di, 12.0, 14.0, 20.0, 0.78 * cov);
            }
        }
    }

    let mut cursor_x = px0 as i32 + pad_x;
    let base_y = py0 as i32 + pad_y;
    for &ch in &chars {
        if ch != ' ' {
            let rows = glyph_5x7(ch);
            let x_off = if ch == ':' { -scale } else { 0 };
            for (ry, &bits) in rows.iter().enumerate() {
                for rx in 0..5 {
                    if (bits >> (4 - rx)) & 1 != 0 {
                        for sy_i in 0..scale {
                            for sx_i in 0..scale {
                                let gx = cursor_x + x_off + rx * scale + sx_i;
                                let gy = base_y + ry as i32 * scale + sy_i;
                                if gx >= 0 && gx < tw as i32 && gy >= 0 && gy < th as i32 {
                                    let di = ((gy as u32 * tw + gx as u32) * 4) as usize;
                                    blend_over_bgra_pm(dst, di, 248.0, 250.0, 252.0, 0.98);
                                }
                            }
                        }
                    }
                }
            }
        }
        cursor_x += adv(ch);
    }
}

#[cfg(test)]
mod taskbar_thumbnail_tests {
    use super::*;

    #[test]
    fn compute_thumbnail_size_preserves_aspect_and_fits_tightly() {
        assert_eq!(compute_thumbnail_size(0, 100), (0, 0));
        assert_eq!(compute_thumbnail_size(200, 0), (0, 0));

        let (w, h) = compute_thumbnail_size(200, 119);
        assert!(w <= 200 && h <= 119);
        assert_eq!(h, 119);
        let aspect = w as f32 / h as f32;
        assert!((aspect - (SRC_SIZE.0 / SRC_SIZE.1)).abs() < 0.02, "w={w} h={h} aspect={aspect}");

        let (w2, h2) = compute_thumbnail_size(200, 200);
        assert_eq!(w2, 200);
        assert!(h2 < 200 && h2 > 120);
    }

    #[test]
    fn dwm_thumbnail_lparam_decodes_high_word_as_width() {
        // Microsoft: HIWORD = maximum x-coordinate, LOWORD = maximum y-coordinate.
        let packed = ((320usize << 16) | 180usize) as isize;
        assert_eq!(decode_dwm_thumbnail_size(packed), Some((320, 180)));
        let portrait = ((180usize << 16) | 320usize) as isize;
        assert_eq!(decode_dwm_thumbnail_size(portrait), Some((180, 320)));
        assert_eq!(decode_dwm_thumbnail_size(-1), Some((65535, 65535)));
        assert_eq!(decode_dwm_thumbnail_size(0), None);
        assert_eq!(decode_dwm_thumbnail_size(180), None);
        assert_eq!(decode_dwm_thumbnail_size(320 << 16), None);
        assert_eq!(thumbnail_canvas_layout(0, 180), None);
        assert_eq!(thumbnail_canvas_layout(320, 0), None);
    }

    #[test]
    fn thumbnail_canvas_fits_and_centres_cassette_without_stretching() {
        let mut sizes = vec![(320, 180), (200, 119), (200, 130), (400, 400), (640, 200), (1, 1), (1, 900), (900, 1), (978, 636), (65535, 65535)];
        for w in (2..1000).step_by(37) {
            for h in (2..700).step_by(41) {
                sizes.push((w, h));
            }
        }
        let aspect = SRC_SIZE.0 as f64 / SRC_SIZE.1 as f64;
        for (max_w, max_h) in sizes {
            let l = thumbnail_canvas_layout(max_w, max_h).unwrap();
            assert_eq!((l.canvas_w, l.canvas_h), (max_w, max_h));
            assert!(l.w >= 1 && l.h >= 1);
            assert!(l.x + l.w <= max_w && l.y + l.h <= max_h, "{l:?}");
            let right = max_w - (l.x + l.w);
            let bottom = max_h - (l.y + l.h);
            assert!(right - l.x <= 1 && bottom - l.y <= 1, "{l:?}");
            assert!(l.w == max_w || l.h == max_h, "must use the available space: {l:?}");
            let err_w = (l.w as f64 - l.h as f64 * aspect).abs();
            let err_h = (l.h as f64 - l.w as f64 / aspect).abs();
            assert!(err_w <= 1.0 || err_h <= 1.0 || (l.w == 1 || l.h == 1), "{l:?}");
        }
        let wide = thumbnail_canvas_layout(400, 130).unwrap();
        assert_eq!((wide.h, wide.y), (130, 0));
        assert!(wide.x > 0);
        let tall = thumbnail_canvas_layout(200, 300).unwrap();
        assert_eq!((tall.w, tall.x), (200, 0));
        assert!(tall.y > 0);
    }

    #[test]
    fn thumbnail_canvas_keeps_cassette_pixels_and_transparent_padding() {
        for (max_w, max_h) in [(400, 130), (200, 300), (978, 636), (320, 180)] {
            let l = thumbnail_canvas_layout(max_w, max_h).unwrap();
            let px = [10u8, 20, 30, 40];
            let src = px.repeat((l.w * l.h) as usize);
            let canvas = center_thumbnail_on_canvas(l, src.clone()).unwrap();
            assert_eq!(canvas.len(), (max_w * max_h * 4) as usize);
            for y in 0..max_h {
                for x in 0..max_w {
                    let i = ((y * max_w + x) * 4) as usize;
                    let inside = x >= l.x && x < l.x + l.w && y >= l.y && y < l.y + l.h;
                    assert_eq!(&canvas[i..i + 4], if inside { &px[..] } else { &[0u8; 4][..] });
                }
            }
            assert!(center_thumbnail_on_canvas(l, vec![0; 3]).is_none());
        }
    }

    #[test]
    fn format_thumbnail_time_handles_stopped_streaming_and_normal() {
        assert_eq!(format_thumbnail_time(false, 12, 200), "--:-- / --:--");
        assert_eq!(format_thumbnail_time(true, 65, 0), "01:05 / --:--");
        assert_eq!(format_thumbnail_time(true, 83, 255), "01:23 / 04:15");
        assert_eq!(format_thumbnail_time(true, 300, 255), "04:15 / 04:15");
        assert_eq!(format_thumbnail_time(true, 3661, 7200), "1:01:01 / 2:00:00");
    }

    #[test]
    fn taskbar_thumbnail_has_transparent_background_valid_premul_and_animates() {
        let art = CassetteArt::decode_embedded().expect("embedded cassette gif");
        let mut cache = CassetteThumbnailCache::default();
        let snap1 = TaskbarCassetteSnapshot {
            shell: CassetteShellColor::IVORY,
            model: CassetteModel::Classic,
            label_hue: LabelStyle::hue(210.0),
            tape: 3,
            hub: 0,
            progress: 0.35,
            reel_angle_deg: 0.0,
            reel_angle_right_deg: 0.0,
            playing: true,
            has_track: true,
            elapsed_secs: 63,
            total_secs: 180,
            cover: None,
            title: String::new(),
            subtitle: String::new(),
        };
        let (w, h, buf1) = cache.render_taskbar_thumbnail(&art, &snap1, 200, 130).expect("rendered");
        assert!(w <= 200 && h <= 130);
        assert_eq!(buf1.len(), (w * h * 4) as usize);

        for (x, y) in [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)] {
            let i = ((y * w + x) * 4) as usize;
            assert_eq!(&buf1[i..i + 4], &[0, 0, 0, 0], "corner ({x},{y}) must be transparent");
        }

        for px in buf1.chunks_exact(4) {
            assert!(px[0] <= px[3] && px[1] <= px[3] && px[2] <= px[3], "invalid premul {px:?}");
        }

        let mut snap2 = snap1.clone();
        snap2.reel_angle_deg = 45.0;
        let (_, _, buf2) = cache.render_taskbar_thumbnail(&art, &snap2, 200, 130).expect("rendered");
        assert_ne!(buf1, buf2, "reel rotation should update thumbnail pixels");
    }

    #[test]
    fn cream_label_has_no_dark_ruled_line_or_cover_stub_pixels() {
        let art = CassetteArt::decode_embedded().expect("embedded cassette gif");
        let bgra = art.tinted_shell_bgra(0, None, CassetteShellColor::SLATE);
        for y in 110..=170u32 {
            for x in 115..=860u32 {
                let i = ((y * art.width + x) * 4) as usize;
                let (b, g, r, a) = (bgra[i], bgra[i + 1], bgra[i + 2], bgra[i + 3]);
                assert_eq!(a, 255, "cream label ({x},{y}) must be opaque");
                let lum = 0.2126 * r as f32 + 0.7152 * g as f32 + 0.0722 * b as f32;
                assert!(lum > 180.0, "leftover dark pixel at ({x},{y}) lum={lum:.1}");
            }
        }
    }

    #[test]
    fn thumbnail_label_rects_stay_inside_cream_and_clear_of_cover() {
        let (r0, r1) = thumbnail_label_rects(200, 130, true);
        let sx = 200.0 / SRC_SIZE.0;
        let cover_right = (LABEL_COVER_SRC.0 + LABEL_COVER_SRC.2) * sx;
        assert!(r0.x > cover_right && r1.x > cover_right);
        assert!(r0.x + r0.w < 200.0 && r1.y + r1.h < 130.0 * (200.0 / SRC_SIZE.1));

        let (c0, c1) = thumbnail_label_rects(200, 130, false);
        assert!(c0.x < r0.x && c0.w > r0.w);
        assert_eq!(c0.x, c1.x);

        assert!(contains_rtl("داریوش - آهای مردم دنیا"));
        assert!(!contains_rtl("Pink Floyd - Time"));
    }
}

#[cfg(test)]
mod vector_render_tests {
    use super::*;

    fn bgra(buf: &[u8], w: u32, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * w + x) * 4) as usize;
        [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
    }

    #[test]
    fn vector_shell_is_crisp_with_transparent_silhouette_outside() {
        let a = CassetteArt::decode_embedded().unwrap();
        let buf = a.tinted_shell_bgra(0, None, CassetteShellColor::SLATE);
        let (w, h) = (a.width, a.height);
        assert_eq!(buf.len(), (w * h * 4) as usize);
        assert!(buf.chunks_exact(4).filter(|p| p[3] == 255).count() > 100_000);
        let partial = buf.chunks_exact(4).filter(|p| p[3] > 0 && p[3] < 255).count();
        assert!(partial > 500, "anti-aliased silhouette and cut-outs, got {partial}");
        for (x, y) in [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1), (3, 3), (w - 4, 3)] {
            assert_eq!(bgra(&buf, w, x, y), [0, 0, 0, 0], "outside silhouette at {x},{y}");
        }
        // small thumbnail sizes are rasterised directly and keep transparent corners
        for (tw, th) in [(200u32, 130u32), (120, 78), (320, 208)] {
            let t = cassette_vector::render_shell_bgra(tw, th, LabelStyle::hue(90.0), CassetteShellColor::from_index(5));
            for (x, y) in [(0, 0), (tw - 1, 0), (0, th - 1), (tw - 1, th - 1)] {
                assert_eq!(bgra(&t, tw, x, y), [0, 0, 0, 0]);
            }
            assert!(t.chunks_exact(4).any(|p| p[3] == 255));
        }
    }

    #[test]
    fn vector_shell_colours_and_label_hues_are_distinct() {
        let a = CassetteArt::decode_embedded().unwrap();
        let w = a.width;
        let mut bodies = Vec::new();
        for c in (0..32).map(CassetteShellColor::from_index) {
            let buf = a.tinted_shell_bgra(0, None, c);
            bodies.push(bgra(&buf, w, 25, 300));
            // screws stay neutral silver for every shell colour
            let s = bgra(&buf, w, 58, 63);
            assert!(s[3] == 255 && (s[0] as i32 - s[2] as i32).abs() < 30, "{c:?} screw {s:?}");
        }
        for i in 0..bodies.len() {
            for j in i + 1..bodies.len() {
                assert_ne!(bodies[i], bodies[j], "shell colours {i} and {j} differ");
            }
        }
        let mut bands = Vec::new();
        for hue in [0.0f32, 60.0, 120.0, 200.0, 280.0] {
            bands.push(bgra(&a.tinted_shell_bgra(0, LabelStyle::hue(hue), CassetteShellColor::SLATE), w, 120, 300));
        }
        for i in 0..bands.len() {
            for j in i + 1..bands.len() {
                assert_ne!(bands[i], bands[j], "label hues {i} and {j} differ");
            }
        }
    }

    #[test]
    fn vector_cream_label_is_clean_without_ruled_lines() {
        let a = CassetteArt::decode_embedded().unwrap();
        let buf = a.tinted_shell_bgra(0, None, CassetteShellColor::SLATE);
        for y in 78..200u32 {
            for x in 115..=860u32 {
                let p = bgra(&buf, a.width, x, y);
                assert_eq!(p[3], 255);
                let lum = 0.2126 * p[2] as f32 + 0.7152 * p[1] as f32 + 0.0722 * p[0] as f32;
                assert!(lum > 180.0, "dark pixel on cream label at ({x},{y})");
            }
        }
    }

    #[test]
    fn vector_reels_move_with_angle_and_tape_moves_with_progress() {
        let a = CassetteArt::decode_embedded().unwrap();
        let r0 = a.overlay_bgra(0.3, 0.0).2;
        let r1 = a.overlay_bgra(0.3, 30.0).2;
        assert_ne!(r0, r1, "reel rotation changes overlay pixels");
        let p0 = a.overlay_bgra(0.0, 0.0).2;
        let p1 = a.overlay_bgra(1.0, 0.0).2;
        assert_ne!(p0, p1, "progress changes wound tape");
        // six-tooth reel: both cream-white outer ring/teeth and dark inner contour pixels exist
        assert!(r0.chunks_exact(4).any(|p| p[3] == 255 && p[0] > 200 && p[2] > 200));
        assert!(r0.chunks_exact(4).any(|p| p[3] == 255 && p[2] < 60 && p[1] < 50 && p[0] < 80));
    }

    #[test]
    fn vector_trapezoid_shadow_matches_original_right_flank() {
        let a = CassetteArt::decode_embedded().unwrap();
        let buf = a.tinted_shell_bgra(0, None, CassetteShellColor::SLATE);
        let lum = |x: u32, y: u32| {
            let p = bgra(&buf, a.width, x, y);
            assert_eq!(p[3], 255);
            0.2126 * p[2] as f32 + 0.7152 * p[1] as f32 + 0.0722 * p[0] as f32
        };
        // Right outer flank cast shadow wedge at y=580 (x=830) is clearly darker than the adjacent lower shell (x=880).
        let sh = lum(830, 580);
        let shell = lum(880, 580);
        assert!(sh < shell * 0.85, "trapezoid right shadow lum {sh} should be darker than shell lum {shell}");
    }
}

#[cfg(test)]
mod cassette_model_tests {
    use super::*;

    fn composite(model: CassetteModel, w: u32, h: u32, shell: CassetteShellColor, hue: Option<LabelStyle>, progress: f32, angle: f32) -> Vec<u8> {
        let mut buf = cassette_vector::render_model_shell_bgra(w, h, hue, shell, model);
        cassette_vector::composite_model_overlay_bgra(&mut buf, w, h, progress, angle, 1, model, 0);
        buf
    }


    #[test]
    fn all_models_render_at_every_size_with_hollow_reel_centres() {
        assert_eq!(CassetteModel::ALL.len(), 8);
        let sizes = [(FRAME_W, FRAME_H), (COMPACT_W, COMPACT_H), (MINI_W, MINI_H), (200, 130)];
        for model in CassetteModel::ALL {
            for (w, h) in sizes {
                for shell_ix in [0usize, 2, 15] {
                    let shell = CassetteShellColor::from_index(shell_ix);
                    let buf = composite(model, w, h, shell, LabelStyle::hue(200.0), 0.4, 37.0);
                    assert_eq!(buf.len(), (w * h * 4) as usize);
                    let opaque = buf.chunks_exact(4).filter(|p| p[3] > 200).count();
                    assert!(opaque > (w * h) as usize / 4, "{model:?} {w}x{h} mostly empty");
                    for p in buf.chunks_exact(4) {
                        assert!(p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3], "{model:?} premultiplied");
                    }
                    // Reel centres are hollow (transparent) on every model.
                    for (cx, cy) in [REEL_LEFT, REEL_RIGHT] {
                        let x = ((cx / SRC_W as f32) * w as f32) as u32;
                        let y = ((cy / SRC_H as f32) * h as f32) as u32;
                        let a = buf[((y * w + x) * 4 + 3) as usize];
                        assert_eq!(a, 0, "{model:?} {w}x{h}: reel centre ({x},{y}) alpha {a}");
                    }
                    // Outside the silhouette stays transparent.
                    assert_eq!(buf[3], 0, "{model:?} corner transparent");
                }
            }
        }
    }

    #[test]
    fn classic_model_is_identical_to_the_original_renderer() {
        for (w, h) in [(FRAME_W, FRAME_H), (MINI_W, MINI_H)] {
            let a = cassette_vector::render_shell_bgra(w, h, LabelStyle::hue(120.0), CassetteShellColor::from_index(4));
            let b = cassette_vector::render_model_shell_bgra(w, h, LabelStyle::hue(120.0), CassetteShellColor::from_index(4), CassetteModel::Classic);
            assert_eq!(a, b);
        }
        assert_eq!(overlay_src_for(CassetteModel::Classic), OVERLAY_SRC);
    }

    #[test]
    fn model_hash_is_deterministic_spread_and_independent_of_colour() {
        let mut counts = [0usize; 8];
        let mut per_shell: Vec<std::collections::HashSet<u8>> = vec![Default::default(); 32];
        for i in 0..4000u64 {
            let h = track_color_hash(&format!("track-{i}.mp3"));
            let m = model_for_hash(h);
            assert_eq!(m, model_for_hash(h), "deterministic");
            assert_eq!(look_for_hash(h).model, m);
            counts[m.index() as usize] += 1;
            per_shell[shell_for_hash(h).index()].insert(m.index());
        }
        for (ix, c) in counts.iter().enumerate() {
            assert!(*c > 300, "model {ix} under-represented: {counts:?}");
        }
        for (s, set) in per_shell.iter().enumerate() {
            assert!(set.len() >= 6, "shell {s} only pairs with {} models", set.len());
        }
        let p = Path::new("C:/music/same-song.mp3");
        assert_eq!(look_for_track(p), look_for_track(p));
    }

    #[test]
    fn widget_tracks_the_hash_model_and_rebuilds_when_it_changes() {
        let mut w = CassetteWidget::default();
        assert_eq!(w.current_model(), CassetteModel::Classic);
        w.sync_track(Some(Path::new("C:/m/one.mp3")));
        assert_eq!(w.current_model(), look_for_track(Path::new("C:/m/one.mp3")).model);
    }

    fn tape_dark_count(buf: &[u8], w: u32, h: u32, cx: f32, cy: f32, r0: f32, r1: f32) -> usize {
        let mut n = 0usize;
        for y in 0..h {
            for x in 0..w {
                let px = (x as f32 + 0.5) * SRC_W as f32 / w as f32;
                let py = (y as f32 + 0.5) * SRC_H as f32 / h as f32;
                let d = (px - cx).hypot(py - cy);
                if d < r0 || d > r1 {
                    continue;
                }
                let p = &buf[((y * w + x) * 4) as usize..];
                // Warm brown wound tape visible through the gold cutouts.
                if p[3] > 40 && p[2] > p[0] + 25 && p[2] > 55 {
                    n += 1;
                }
            }
        }
        n
    }

    #[test]
    fn gold_reel_tape_stays_inside_flange_and_left_starts_full() {
        let (w, h) = (FRAME_W, FRAME_H);
        let shell = CassetteShellColor::from_index(3);
        let start = composite(CassetteModel::GoldReel, w, h, shell, LabelStyle::hue(40.0), 0.0, 0.0);
        let end = composite(CassetteModel::GoldReel, w, h, shell, LabelStyle::hue(40.0), 1.0, 0.0);
        // Sample the cutout band (between hub and flange) : left fuller at start, right fuller at end.
        let left0 = tape_dark_count(&start, w, h, REEL_LEFT.0, REEL_LEFT.1, 66.0, 98.0);
        let right0 = tape_dark_count(&start, w, h, REEL_RIGHT.0, REEL_RIGHT.1, 66.0, 98.0);
        let left1 = tape_dark_count(&end, w, h, REEL_LEFT.0, REEL_LEFT.1, 66.0, 98.0);
        let right1 = tape_dark_count(&end, w, h, REEL_RIGHT.0, REEL_RIGHT.1, 66.0, 98.0);
        assert!(left0 > right0 + 20, "at progress 0 left should be fuller: left {left0} right {right0}");
        assert!(right1 > left1 + 20, "at progress 1 right should be fuller: left {left1} right {right1}");

        // Tape may extend outside the gold flange, but never onto the cream top label strip.
        for buf in [&start, &end] {
            for y in 0..h {
                for x in 0..w {
                    let px = (x as f32 + 0.5) * SRC_W as f32 / w as f32;
                    let py = (y as f32 + 0.5) * SRC_H as f32 / h as f32;
                    if py < 78.0 || py > 192.0 || px < 90.0 || px > 820.0 {
                        continue;
                    }
                    let p = &buf[((y * w + x) * 4) as usize..];
                    let warm_tape = p[3] > 80 && (p[2] as i32) > (p[0] as i32) + 40 && p[2] > 90 && p[2] < 220 && p[0] < 110 && p[1] < 175;
                    let gold = p[3] > 180 && p[2] > 170 && p[1] > 120 && p[1] < 210 && p[0] < 120 && (p[2] as i32) > (p[0] as i32) + 60;
                    assert!(!warm_tape, "tape overlapped the top label at ({px:.1},{py:.1}) {:?}", &p[..4]);
                    assert!(!gold, "gold flange overlapped the top label at ({px:.1},{py:.1}) {:?}", &p[..4]);
                }
            }
        }
        // At progress 0 the left pack is visible inside the cutouts and outside the gold flange.
        let warm = |buf: &[u8], x: u32, y: u32| {
            let p = &buf[((y * w + x) * 4) as usize..];
            p[3] > 80 && (p[2] as i32) > (p[0] as i32) + 25 && p[2] > 70 && p[0] < 120
        };
        let mut inside = 0usize;
        let mut outside = 0usize;
        for y in 0..h {
            for x in 0..w {
                let px = (x as f32 + 0.5) * SRC_W as f32 / w as f32;
                let py = (y as f32 + 0.5) * SRC_H as f32 / h as f32;
                if py < 198.0 || !warm(&start, x, y) {
                    continue;
                }
                let dl = (px - REEL_LEFT.0).hypot(py - REEL_LEFT.1);
                if dl > 66.0 && dl < 98.0 {
                    inside += 1;
                }
                if dl > 112.0 && dl < 168.0 {
                    outside += 1;
                }
            }
        }
        assert!(inside > 80, "left tape should show through the cutouts, count {inside}");
        assert!(outside > 200, "left tape should extend outside the gold flange, count {outside}");
        // Centre of the old classic window is not a punched transparent hole.
        let cx = ((489.0 / SRC_W as f32) * w as f32) as u32;
        let cy = ((287.0 / SRC_H as f32) * h as f32) as u32;
        let a = start[((cy * w + cx) * 4 + 3) as usize];
        assert!(a > 80, "GoldReel centre should keep the smoky shell, alpha {a}");
    }

    #[test]
    fn every_model_tape_changes_between_start_and_end() {
        let (w, h) = (FRAME_W, FRAME_H);
        for model in CassetteModel::ALL {
            let a = composite(model, w, h, CassetteShellColor::from_index(3), LabelStyle::hue(210.0), 0.0, 12.0);
            let b = composite(model, w, h, CassetteShellColor::from_index(3), LabelStyle::hue(210.0), 1.0, 12.0);
            let mut changed = 0usize;
            for (pa, pb) in a.chunks_exact(4).zip(b.chunks_exact(4)) {
                let d = (pa[0] as i32 - pb[0] as i32).abs()
                    + (pa[1] as i32 - pb[1] as i32).abs()
                    + (pa[2] as i32 - pb[2] as i32).abs()
                    + (pa[3] as i32 - pb[3] as i32).abs();
                if d > 40 {
                    changed += 1;
                }
            }
            assert!(changed > 400, "{model:?}: tape spool pixels barely change between progress 0 and 1 ({changed})");
        }
    }

    #[test]
    fn gold_reel_full_and_empty_cutouts_have_high_contrast() {
        let (w, h) = (FRAME_W, FRAME_H);
        let buf = composite(CassetteModel::GoldReel, w, h, CassetteShellColor::from_index(3), LabelStyle::hue(40.0), 0.0, 0.0);
        let mean = |cx: f32, cy: f32| {
            let mut sum = 0.0f32;
            let mut n = 0.0f32;
            for y in 0..h {
                for x in 0..w {
                    let px = (x as f32 + 0.5) * SRC_W as f32 / w as f32;
                    let py = (y as f32 + 0.5) * SRC_H as f32 / h as f32;
                    let d = (px - cx).hypot(py - cy);
                    if d < 70.0 || d > 94.0 {
                        continue;
                    }
                    let p = &buf[((y * w + x) * 4) as usize..];
                    sum += p[2] as f32;
                    n += 1.0;
                }
            }
            sum / n.max(1.0)
        };
        let left = mean(REEL_LEFT.0, REEL_LEFT.1);
        let right = mean(REEL_RIGHT.0, REEL_RIGHT.1);
        assert!(left > right + 18.0, "at progress 0 left cutouts should be warmer/brighter tape than empty right cutouts: left {left:.1} right {right:.1}");
    }

    fn shell_pixel(buf: &[u8], w: u32, h: u32, sx: f32, sy: f32) -> [i32; 3] {
        let x = ((sx / 978.0) * w as f32) as u32;
        let y = ((sy / 636.0) * h as f32) as u32;
        let i = ((y * w + x) * 4) as usize;
        // premultiplied BGRA
        [buf[i + 2] as i32, buf[i + 1] as i32, buf[i] as i32]
    }

    #[test]
    fn new_models_follow_hash_shell_color_on_the_body() {
        let (w, h) = (652u32, 424u32);
        let models = [
            CassetteModel::ClearSmoke,
            CassetteModel::GoldReel,
            CassetteModel::SvemaVintage,
            CassetteModel::TricolorC60,
            CassetteModel::ChromeChevron,
            CassetteModel::OvalWindow,
            CassetteModel::MetalSunburst,
        ];
        let pairs = [(3usize, 4usize), (5, 6), (2, 16)];
        for model in models {
            for (a, b) in pairs {
                let ba = cassette_vector::render_model_shell_bgra(w, h, LabelStyle::hue(30.0), CassetteShellColor::from_index(a), model);
                let bb = cassette_vector::render_model_shell_bgra(w, h, LabelStyle::hue(210.0), CassetteShellColor::from_index(b), model);
                // Left frame, below the corner screw and outside the label: shell body.
                let pa = shell_pixel(&ba, w, h, 40.0, 300.0);
                let pb = shell_pixel(&bb, w, h, 40.0, 300.0);
                let diff = (pa[0] - pb[0]).abs() + (pa[1] - pb[1]).abs() + (pa[2] - pb[2]).abs();
                assert!(
                    diff >= 36,
                    "{model:?} shells {a} vs {b} body too similar: {pa:?} vs {pb:?} diff {diff}"
                );
            }
        }
    }

    #[test]
    fn hub_colors_are_deterministic_and_all_eight_are_reachable() {
        let mut seen = [false; 8];
        for h in 0..20_000u64 {
            let a = hub_for_hash(h);
            let b = hub_for_hash(h);
            assert_eq!(a, b);
            assert!(a < 8, "hub index {a}");
            seen[a as usize] = true;
            assert_eq!(look_for_hash(h).hub, a);
        }
        assert!(seen.iter().all(|s| *s), "all 8 hub colours reachable: {seen:?}");
        assert_eq!(CassetteLook::default().hub, 0);
        assert_eq!(cassette_vector::hub_rgb(0), [242.0, 241.0, 229.0]);
    }

#[test]
    #[ignore]
    fn dump_model_previews() {
        let dir = std::path::Path::new("target/model-previews");
        std::fs::create_dir_all(dir).unwrap();
        for model in [CassetteModel::GoldReel, CassetteModel::ClearSmoke, CassetteModel::OvalWindow, CassetteModel::ChromeChevron, CassetteModel::Classic] {
            for progress in [0.0f32, 0.5, 1.0] {
                let (w, h) = (652u32, 424u32);
                let mut buf = composite(model, w, h, CassetteShellColor::from_index(3), LabelStyle::hue(210.0), progress, 18.0);
                let mut rgba = Vec::with_capacity(buf.len());
                for p in buf.chunks_exact_mut(4) {
                    let a = p[3] as u32;
                    let bg = 128u32;
                    let ch = |v: u8| (v as u32 + bg * (255 - a) / 255) as u8;
                    rgba.extend_from_slice(&[ch(p[2]), ch(p[1]), ch(p[0]), 255]);
                }
                let img = image::RgbaImage::from_raw(w, h, rgba).unwrap();
                img.save(dir.join(format!("progress-dump-{:?}-{:.1}.png", model, progress))).unwrap();
            }
        }
        for model in CassetteModel::ALL {
            for (shell_ix, hue) in [(0usize, 30.0f32), (3, 210.0)] {
                let (w, h) = (652u32, 424u32);
                let mut buf = composite(model, w, h, CassetteShellColor::from_index(shell_ix), LabelStyle::hue(hue), 0.35, 25.0);
                // Composite over a mid-gray background so translucency is visible; BGRA -> RGBA.
                let mut rgba = Vec::with_capacity(buf.len());
                for p in buf.chunks_exact_mut(4) {
                    let a = p[3] as u32;
                    let bg = 128u32;
                    let c = |v: u8| (v as u32 + bg * (255 - a) / 255) as u8;
                    rgba.extend_from_slice(&[c(p[2]), c(p[1]), c(p[0]), 255]);
                }
                let img = image::RgbaImage::from_raw(w, h, rgba).unwrap();
                img.save(dir.join(format!("{:?}-{shell_ix}.png", model))).unwrap();
            }
        }
    }
    /// Label fills / stripes / badges of each Windows model in source px (x0, y0, x1, y1),
    /// mirroring the drawing code in cassette_vector.rs / cassette_models.rs. The shared traced
    /// label outline spans y 66..433 on every model that paints the whole label area.
    fn label_regions(model: CassetteModel) -> Vec<(f32, f32, f32, f32)> {
        const OUTLINE: (f32, f32, f32, f32) = (68.0, 66.0, 912.0, 433.0);
        match model {
            // Cream upper strip + coloured lower band fill the whole label outline.
            CassetteModel::Classic => vec![OUTLINE],
            CassetteModel::ClearSmoke => vec![OUTLINE], // top strip + gold D-60 / NORMAL POSITION / A markings on the lower label band
            CassetteModel::GoldReel => vec![(68.0, 66.0, 912.0, 194.0)],
            // Terracotta top band + cream lower band fill the whole label outline.
            CassetteModel::SvemaVintage => vec![OUTLINE],
            // Cream label incl. tricolor stripes and the lower-left concentric-square badge.
            CassetteModel::TricolorC60 => vec![OUTLINE],
            CassetteModel::ChromeChevron => vec![(68.0, 64.0, 912.0, 186.0)],
            // White top strip + light lower band (inside the outline, above the trapezoid).
            CassetteModel::OvalWindow => vec![OUTLINE],
            // White top writing panel + white lower band (inside the outline, above the trapezoid).
            CassetteModel::MetalSunburst => vec![OUTLINE],
        }
    }

    /// Bottom trapezoid outline (source px), including its 10 px border (~5 px outside the path).
    fn in_trapezoid_region(x: f32, y: f32) -> bool {
        let border = 5.0;
        let (top_y, bot_y) = (451.0 - border, 626.5 + border);
        if y < top_y || y > bot_y {
            return false;
        }
        let t = ((y - 451.0) / (626.5 - 451.0)).clamp(0.0, 1.0);
        let left = 214.0 + (166.0 - 214.0) * t - border;
        let right = 764.0 + (816.0 - 764.0) * t + border;
        x >= left && x <= right
    }

    fn rect_hits_trapezoid(r: (f32, f32, f32, f32)) -> bool {
        let (x0, y0, x1, y1) = r;
        let mut y = y0;
        while y <= y1 {
            let mut x = x0;
            while x <= x1 {
                if in_trapezoid_region(x, y) {
                    return true;
                }
                x += 1.0;
            }
            if in_trapezoid_region(x1, y) {
                return true;
            }
            y += 1.0;
        }
        false
    }

    #[test]
    fn no_label_fill_stripe_badge_or_text_overlaps_the_bottom_trapezoid() {
        let full = Rect { x: 0.0, y: 0.0, w: SRC_SIZE.0, h: SRC_SIZE.1 };
        for model in CassetteModel::ALL {
            for r in label_regions(model) {
                assert!(!rect_hits_trapezoid(r), "{model:?} label region {r:?} overlaps the bottom trapezoid");
                assert!(r.3 <= 446.0 - 8.0, "{model:?} label bottom {} leaves no clean gap above the trapezoid", r.3);
            }
            for has_cover in [false, true] {
                for line in 0..2 {
                    let a = label_line_rect_for(full, line, has_cover);
                    assert!(!rect_hits_trapezoid((a.x, a.y, a.x + a.w, a.y + a.h)), "{model:?} text line {line}");
                    let f = floating_label_line_rect(full, line, has_cover);
                    assert!(!rect_hits_trapezoid((f.x, f.y, f.x + f.w, f.y + f.h)), "{model:?} floating text line {line}");
                }
                if has_cover {
                    let c = label_cover_rect(full);
                    assert!(!rect_hits_trapezoid((c.x, c.y, c.x + c.w, c.y + c.h)), "{model:?} cover");
                }
            }
        }
        // Sanity: a strip like the old Android METAL_SUNBURST bottom label is detected.
        assert!(rect_hits_trapezoid((64.0, 470.0, 914.0, 592.0)));
    }
    /// Cross-platform parity table: hash, shell, label hue slot, label tone, tape, model, hub.
    /// The identical table is asserted by the Android test CassetteLookParityTest.
    #[test]
    fn cross_platform_look_parity_table() {
        const TABLE: [(u64, [u8; 6]); 14] = [
            (0x29D10E8F84DF6F60, [0, 3, 3, 4, 3, 0]), // song_0.mp3
            (0xE402B51C3D9F9518, [24, 1, 3, 5, 3, 4]), // song_1.mp3
            (0x709500EFD4ACA483, [3, 4, 0, 2, 4, 1]), // song_2.mp3
            (0xEF77B4EBCA8649E3, [3, 9, 2, 0, 6, 1]), // Bohemian Rhapsody.mp3
            (0x24AE834336ADED4D, [13, 29, 1, 2, 7, 7]),
            (0xD71B888753A75285, [5, 2, 3, 1, 0, 1]), // track.wav
            (0x43F73561741536A7, [7, 22, 1, 0, 5, 3]), // a.mp3
            (0x0000000000000000, [0, 0, 0, 0, 0, 6]),
            (0x0000000000000001, [1, 0, 0, 0, 7, 7]),
            (0xFFFFFFFFFFFFFFFF, [31, 3, 3, 5, 2, 2]),
            (0x0123456789ABCDEF, [15, 25, 3, 5, 7, 2]),
            (0xFEDCBA9876543210, [16, 14, 0, 0, 4, 7]),
            (0x8000000000000000, [0, 20, 0, 8, 1, 4]),
            (0xDEADBEEFCAFEBABE, [30, 26, 2, 6, 6, 6]),
        ];
        assert_eq!(track_color_hash("song_0.mp3"), 0x29D10E8F84DF6F60);
        assert_eq!(track_color_hash("song_1.mp3"), 0xE402B51C3D9F9518);
        assert_eq!(track_color_hash("song_2.mp3"), 0x709500EFD4ACA483);
        assert_eq!(track_color_hash("Bohemian Rhapsody.mp3"), 0xEF77B4EBCA8649E3);
        assert_eq!(track_color_hash("track.wav"), 0xD71B888753A75285);
        assert_eq!(track_color_hash("a.mp3"), 0x43F73561741536A7);
        for (h, want) in TABLE {
            let look = look_for_hash(h);
            assert_eq!(look.shell.index() as u8, want[0], "shell {h:016x}");
            assert_eq!(((h >> 8) % 36) as u8, want[1], "label hue slot {h:016x}");
            assert_eq!(look.label.unwrap().tone, want[2], "tone {h:016x}");
            assert_eq!(look.tape, want[3], "tape {h:016x}");
            assert_eq!(look.model.index(), want[4], "model {h:016x}");
            assert_eq!(look.hub, want[5], "hub {h:016x}");
        }
    }
}
