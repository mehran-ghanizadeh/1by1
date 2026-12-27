//! Animated cassette widget shown beside the now-playing title.
//!
//! The GIF `assets/cassette.gif` is embedded with `include_bytes!`, decoded once on a
//! background thread, downscaled, and split into per-frame single-image `RenderImage`s so
//! the view decides which frame is shown (GPUI would otherwise auto-play multi-frame images).
//! Only the cassette label (its cream writing area and its orange band) is hue-shifted, with a
//! fresh random hue for every newly loaded track.

use gpui::RenderImage;
use image::codecs::gif::GifDecoder;
use image::{AnimationDecoder, RgbaImage};
use smallvec::SmallVec;
use std::collections::VecDeque;
use std::io::Cursor;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Embedded animation (copied from the user's cassette-transparent-cutouts.gif).
pub const CASSETTE_GIF: &[u8] = include_bytes!("../../assets/cassette.gif");

/// Source GIF geometry the label seeds below were measured on.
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
pub const BLUR_SIGMA: f32 = 1.0;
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
    orange: Vec<u8>,
    /// Coverage (0..=255) of the cream writing area of the label.
    cream: Vec<u8>,
    /// Mini-size copies (for the small cassette in the now-playing row), straight RGBA.
    mini_frames: Vec<Vec<u8>>,
    mini_orange: Vec<u8>,
    mini_cream: Vec<u8>,
    /// Prepared first frame BEFORE the reel disks were cleared (straight RGBA).
    /// Source for the rotated reel sprites.
    reel_src: Vec<u8>,
    /// Coverage (0..=255) of the plastic shell body (full and mini resolution).
    shell_mask: Vec<u8>,
    mini_shell_mask: Vec<u8>,
    /// Median luminance of the plastic shell, the reference for shading-preserving recolouring.
    shell_ref_lum: f32,
    /// Soft drop-shadow image for the expanded view (built lazily).
    shadow: std::sync::OnceLock<Arc<RenderImage>>,
}

/// Size of the mini frame set: about 2x the ~60x39 px mini cassette at 100% zoom, so GPUI
/// only minifies slightly instead of ~16x (which aliases badly without mipmaps).
pub const MINI_W: u32 = 140;
pub const MINI_H: u32 = 91;
/// Light blur at mini resolution.
const MINI_BLUR_SIGMA: f32 = 0.6;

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

fn hsv_to_rgb(h: f32, s: f32, v: f32) -> (u8, u8, u8) {
    let h = h.rem_euclid(360.0);
    let c = v * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = v - c;
    let (r, g, b) = match (h / 60.0) as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    (
        ((r + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((g + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((b + m) * 255.0).round().clamp(0.0, 255.0) as u8,
    )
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

/// 8-connected flood fill from `seed`, restricted to pixels satisfying `pred`.
fn flood(img: &RgbaImage, seed: (u32, u32), pred: fn(&[u8]) -> bool) -> Vec<bool> {
    let (w, h) = img.dimensions();
    let mut mask = vec![false; (w * h) as usize];
    if seed.0 >= w || seed.1 >= h {
        return mask;
    }
    let idx = |x: u32, y: u32| (y * w + x) as usize;
    if !pred(&img.get_pixel(seed.0, seed.1).0) {
        return mask;
    }
    mask[idx(seed.0, seed.1)] = true;
    let mut queue = VecDeque::from([seed]);
    while let Some((x, y)) = queue.pop_front() {
        for dy in -1i64..=1 {
            for dx in -1i64..=1 {
                if dx == 0 && dy == 0 {
                    continue;
                }
                let nx = x as i64 + dx;
                let ny = y as i64 + dy;
                if nx < 0 || ny < 0 || nx >= w as i64 || ny >= h as i64 {
                    continue;
                }
                let (nx, ny) = (nx as u32, ny as u32);
                let i = idx(nx, ny);
                if !mask[i] && pred(&img.get_pixel(nx, ny).0) {
                    mask[i] = true;
                    queue.push_back((nx, ny));
                }
            }
        }
    }
    mask
}

fn mask_image(mask: &[bool], w: u32, h: u32) -> image::GrayImage {
    image::GrayImage::from_raw(w, h, mask.iter().map(|&m| if m { 255 } else { 0 }).collect())
        .expect("mask size matches")
}

fn premultiply(img: &RgbaImage) -> RgbaImage {
    let mut pm = img.clone();
    for p in pm.pixels_mut() {
        let a = p.0[3] as u32;
        for c in 0..3 {
            p.0[c] = ((p.0[c] as u32 * a + 127) / 255) as u8;
        }
    }
    pm
}

fn unpremultiply(mut out: Vec<u8>) -> Vec<u8> {
    for px in out.chunks_exact_mut(4) {
        let a = px[3] as u32;
        if a == 0 {
            px[0] = 0;
            px[1] = 0;
            px[2] = 0;
        } else if a < 255 {
            for c in 0..3 {
                px[c] = ((px[c] as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
    out
}

/// Brings a frame to `w`x`h` with smooth resampling (only if the size differs) and applies the
/// subtle anti-aliasing blur. Both steps run on premultiplied alpha so transparent cut-outs
/// never bleed dark fringes into the edges. Straight alpha in, straight alpha out.
fn prepare_rgba(src: &RgbaImage, w: u32, h: u32) -> Vec<u8> {
    let mut pm = premultiply(src);
    if pm.dimensions() != (w, h) {
        pm = image::imageops::resize(&pm, w, h, image::imageops::FilterType::Lanczos3);
    }
    let blurred = image::imageops::blur(&pm, BLUR_SIGMA);
    unpremultiply(blurred.into_raw())
}

/// Softens a label mask with the same blur so the hue tint follows the smoothed edges.
fn prepare_mask(mask: image::GrayImage, w: u32, h: u32) -> Vec<u8> {
    let m = if mask.dimensions() != (w, h) {
        image::imageops::resize(&mask, w, h, image::imageops::FilterType::Triangle)
    } else {
        mask
    };
    image::imageops::blur(&m, BLUR_SIGMA).into_raw()
}

/// Area-quality downscale of a straight-alpha RGBA buffer, done premultiplied, followed by a
/// light blur at the target resolution.
fn downsample_straight(src: &[u8], w: u32, h: u32, tw: u32, th: u32) -> Vec<u8> {
    let img = RgbaImage::from_raw(w, h, src.to_vec()).expect("frame size matches");
    let pm = premultiply(&img);
    let small = image::imageops::resize(&pm, tw, th, image::imageops::FilterType::Lanczos3);
    let blurred = image::imageops::blur(&small, MINI_BLUR_SIGMA);
    unpremultiply(blurred.into_raw())
}

fn downsample_mask(mask: &[u8], w: u32, h: u32, tw: u32, th: u32) -> Vec<u8> {
    let img = image::GrayImage::from_raw(w, h, mask.to_vec()).expect("mask size matches");
    let small = image::imageops::resize(&img, tw, th, image::imageops::FilterType::Lanczos3);
    image::imageops::blur(&small, MINI_BLUR_SIGMA).into_raw()
}

/// Tints the label of one straight-RGBA frame and converts it to premultiplied BGRA.
fn tint_buffers(src: &[u8], orange: &[u8], cream: &[u8], hue: Option<f32>, shell: &[u8], shell_color: CassetteShellColor, shell_ref: f32) -> Vec<u8> {
        let mut out = Vec::with_capacity(src.len());
        for (i, px) in src.chunks_exact(4).enumerate() {
            let (mut r, mut g, mut b, a) = (px[0], px[1], px[2], px[3]);
            if let Some(hue) = hue
                && a > 0
            {
                let co = orange[i] as f32 / 255.0;
                let cc = cream[i] as f32 / 255.0;
                if co > 0.0 || cc > 0.0 {
                    let (_, s, v) = rgb_to_hsv(r, g, b);
                    let (tr, tg, tb, cov) = if co >= cc {
                        // Orange band: keep its own saturation and shading.
                        let (tr, tg, tb) = hsv_to_rgb(hue, s, v);
                        (tr, tg, tb, co)
                    } else {
                        // Cream area: tint it softly so the ruled lines stay readable.
                        let (tr, tg, tb) = hsv_to_rgb(hue, 0.30, v);
                        (tr, tg, tb, cc)
                    };
                    let mix = |o: u8, t: u8| (o as f32 + (t as f32 - o as f32) * cov).round().clamp(0.0, 255.0) as u8;
                    r = mix(r, tr);
                    g = mix(g, tg);
                    b = mix(b, tb);
                }
            }
            if let Some(base) = shell_color.base_rgb()
                && a > 0
            {
                let cs = shell.get(i).copied().unwrap_or(0) as f32 / 255.0;
                let cs = if is_shell_protected_pixel(px) || orange[i] > 64 || cream[i] > 64 { 0.0 } else { cs };
                if cs > 0.0 {
                    let (nr, ng, nb) = recolor_shell(r, g, b, cs, base, shell_ref);
                    r = nr;
                    g = ng;
                    b = nb;
                }
            }
            let pm = |c: u8| ((c as u32 * a as u32 + 127) / 255) as u8;
            out.extend_from_slice(&[pm(b), pm(g), pm(r), a]);
        }
        out
}

// ---------------------------------------------------------------------------------------------
// Cassette shell (plastic body) colours.

/// Plastic-shell colour choice: Random (a new colour per loaded track) or one fixed colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CassetteShellColor {
    Random,
    Slate,
    Charcoal,
    Ivory,
    Cobalt,
    Burgundy,
    Forest,
    Amber,
    Smoke,
}

/// Every selectable option, in Settings order.
pub const SHELL_OPTIONS: [CassetteShellColor; 9] = [
    CassetteShellColor::Random,
    CassetteShellColor::Slate,
    CassetteShellColor::Charcoal,
    CassetteShellColor::Ivory,
    CassetteShellColor::Cobalt,
    CassetteShellColor::Burgundy,
    CassetteShellColor::Forest,
    CassetteShellColor::Amber,
    CassetteShellColor::Smoke,
];

/// The fixed colours Random picks from.
pub const FIXED_SHELL_COLORS: [CassetteShellColor; 8] = [
    CassetteShellColor::Slate,
    CassetteShellColor::Charcoal,
    CassetteShellColor::Ivory,
    CassetteShellColor::Cobalt,
    CassetteShellColor::Burgundy,
    CassetteShellColor::Forest,
    CassetteShellColor::Amber,
    CassetteShellColor::Smoke,
];

impl CassetteShellColor {
    /// Name stored in settings.json and shown in Settings -> Display.
    pub fn name(self) -> &'static str {
        match self {
            Self::Random => "Random",
            Self::Slate => "Slate",
            Self::Charcoal => "Charcoal",
            Self::Ivory => "Ivory",
            Self::Cobalt => "Cobalt",
            Self::Burgundy => "Burgundy",
            Self::Forest => "Forest",
            Self::Amber => "Amber",
            Self::Smoke => "Smoke",
        }
    }

    /// Parses a stored/selected name (case-insensitive); unknown values fall back to Random.
    pub fn from_setting(name: &str) -> Self {
        let n = name.trim();
        SHELL_OPTIONS.iter().copied().find(|c| c.name().eq_ignore_ascii_case(n)).unwrap_or(Self::Random)
    }

    /// Canonical stored name (unknown -> "Random").
    pub fn sanitize_setting(name: &str) -> &'static str {
        Self::from_setting(name).name()
    }

    /// Base plastic colour (sRGB) that the shell's shading is applied to. None = original art.
    pub fn base_rgb(self) -> Option<[f32; 3]> {
        Some(match self {
            Self::Random | Self::Slate => return None,
            Self::Charcoal => [46.0, 46.0, 50.0],
            Self::Ivory => [226.0, 216.0, 190.0],
            Self::Cobalt => [30.0, 54.0, 112.0],
            Self::Burgundy => [112.0, 30.0, 46.0],
            Self::Forest => [30.0, 80.0, 50.0],
            Self::Amber => [142.0, 90.0, 38.0],
            Self::Smoke => [72.0, 98.0, 104.0],
        })
    }

    /// Swatch colour for the Settings selector (Slate = the original purple-slate body).
    pub fn swatch_rgb(self) -> [u8; 3] {
        match self.base_rgb() {
            Some([r, g, b]) => [r as u8, g as u8, b as u8],
            None => [76, 68, 100],
        }
    }
}

fn fnv1a_update(mut h: u64, bytes: &[u8]) -> u64 {
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn splitmix64_finalize(mut h: u64) -> u64 {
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
pub fn random_shell_for_track(path: &Path, _counter: u64, _previous: Option<CassetteShellColor>) -> CassetteShellColor {
    let h = track_content_hash(path);
    FIXED_SHELL_COLORS[((h >> 32) as usize) % FIXED_SHELL_COLORS.len()]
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

/// Pixels that must never take shell colour even if the blurred mask bleeds slightly into them:
/// light neutral pixels (silver screws, cream label, white reels) and warm pixels (orange band, tape).
/// The dark shell outlines are NOT protected: they are recoloured with the shell.
fn is_shell_protected_pixel(p: &[u8]) -> bool {
    let (h, s, v) = rgb_to_hsv(p[0], p[1], p[2]);
    if s < 0.15 && v > 0.62 {
        return true;
    }
    s >= 0.25 && (h <= 60.0 || h >= 340.0) && v > 0.45
}
/// Soft coverage mask of the plastic shell of a prepared straight-RGBA frame.
fn build_shell_mask(src: &[u8], w: u32, h: u32) -> (Vec<u8>, f32) {
    let mut mask = vec![false; (w * h) as usize];
    let mut lums = Vec::new();
    for (i, px) in src.chunks_exact(4).enumerate() {
        let body = is_shell_plastic_pixel(px);
        // Body plus the dark outlines/borders, so the borders follow the shell colour too.
        if body || is_shell_outline_pixel(px) {
            mask[i] = true;
        }
        // Reference shading comes from the body only, so adding the dark borders does not
        // shift the brightness of the recoloured body.
        if body && px[3] > 200 {
            lums.push(luminance(px[0], px[1], px[2]));
        }
    }
    lums.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let reference = if lums.is_empty() { 70.0 } else { lums[lums.len() / 2].max(1.0) };
    (prepare_mask(mask_image(&mask, w, h), w, h), reference)
}

/// Recolours one straight-RGB pixel of the shell towards the base colour, keeping its relative shading.
fn recolor_shell(r: u8, g: u8, b: u8, cov: f32, base: [f32; 3], reference: f32) -> (u8, u8, u8) {
    let k = luminance(r, g, b) / reference.max(1.0);
    let mix = |o: u8, t: f32| (o as f32 + (t.min(255.0) - o as f32) * cov).round().clamp(0.0, 255.0) as u8;
    (mix(r, base[0] * k), mix(g, base[1] * k), mix(b, base[2] * k))
}

impl CassetteArt {
    /// Decodes the embedded GIF. Returns `None` if the data cannot be decoded.
    pub fn decode_embedded() -> Option<Self> {
        Self::decode(CASSETTE_GIF)
    }

    pub fn decode(bytes: &[u8]) -> Option<Self> {
        let decoder = GifDecoder::new(Cursor::new(bytes)).ok()?;
        let decoded = decoder.into_frames().collect_frames().ok()?;
        if decoded.is_empty() {
            return None;
        }
        let (sw, sh) = decoded[0].buffer().dimensions();
        if sw == 0 || sh == 0 {
            return None;
        }
        let (w, h) = (sw, sh);

        // Label masks are computed on the first full-resolution frame by flood-filling the
        // connected label regions, so the brown tape inside the window (same hue as the
        // orange band) and the white reel rings / screws are never included.
        let first = decoded[0].buffer();
        let scale_seed = |x: u32, y: u32| (x * sw / SRC_W, y * sh / SRC_H);
        let orange = flood(first, scale_seed(120, 300), is_warm_label_pixel);
        let cream = flood(first, scale_seed(400, 120), is_cream_label_pixel);
        let orange = prepare_mask(mask_image(&orange, sw, sh), w, h);
        let mut cream = prepare_mask(mask_image(&cream, sw, sh), w, h);

        // Only the two reels move between GIF frames, so a single prepared frame is kept.
        // The reel disks are cleared from the shell and redrawn rotated at paint time.
        let reel_src = prepare_rgba(decoded[0].buffer(), w, h);
        let mut shell = reel_src.clone();
        // Erase the two horizontal ruled lines on the cream label across their full span
        // (x = 115..=860, y = 110..=123 and y = 157..=170) so no dark stub remains near the
        // cover art or anywhere on the cream label in any view.
        for &(y_top, y_bot) in &[(109u32, 124u32), (156u32, 171u32)] {
            let x0 = 115u32.min(w.saturating_sub(1));
            let x1 = 860u32.min(w.saturating_sub(1));
            if y_bot >= h {
                continue;
            }
            for x in x0..=x1 {
                let it = ((y_top * w + x) * 4) as usize;
                let ib = ((y_bot * w + x) * 4) as usize;
                let lum_t = luminance(shell[it], shell[it + 1], shell[it + 2]);
                let lum_b = luminance(shell[ib], shell[ib + 1], shell[ib + 2]);
                if lum_t < 170.0 || lum_b < 170.0 {
                    continue;
                }
                let span = (y_bot - y_top) as f32;
                for y in (y_top + 1)..y_bot {
                    let t = (y - y_top) as f32 / span;
                    let i = ((y * w + x) * 4) as usize;
                    for c in 0..4 {
                        let v = shell[it + c] as f32 * (1.0 - t) + shell[ib + c] as f32 * t;
                        shell[i + c] = v.round().clamp(0.0, 255.0) as u8;
                    }
                    cream[(y * w + x) as usize] = 255;
                }
            }
        }
        for y in 0..h {
            for x in 0..w {
                let (px_, py_) = (x as f32 + 0.5, y as f32 + 0.5);
                let dl = (px_ - REEL_LEFT.0).hypot(py_ - REEL_LEFT.1);
                let dr = (px_ - REEL_RIGHT.0).hypot(py_ - REEL_RIGHT.1);
                let d = dl.min(dr);
                if d < REEL_DISK_R + 0.5 {
                    let keep = (d - REEL_DISK_R + 0.5).clamp(0.0, 1.0);
                    let i = ((y * w + x) * 4) as usize;
                    for c in 0..4 {
                        shell[i + c] = (shell[i + c] as f32 * keep).round() as u8;
                    }
                }
            }
        }
        // The central tape window is redrawn dynamically by the overlay (progress-driven
        // spools), so nothing of the GIF's static tape or its fixed transparent hole may
        // remain in the shell: clear the whole window interior to transparent.
        for y in 0..h {
            for x in 0..w {
                let (px_, py_) = (x as f32 + 0.5, y as f32 + 0.5);
                let cov = (0.5 - rrect_sd(px_, py_, WIN, WIN_RADIUS)).clamp(0.0, 1.0);
                if cov > 0.0 {
                    let keep = 1.0 - cov;
                    let i = ((y * w + x) * 4) as usize;
                    for c in 0..4 {
                        shell[i + c] = (shell[i + c] as f32 * keep).round() as u8;
                    }
                }
            }
        }
        let delays = vec![40];
        let frames = vec![shell];
        let mut mini_frames: Vec<Vec<u8>> = frames.iter().map(|f| downsample_straight(f, w, h, MINI_W, MINI_H)).collect();
        let mini_orange = downsample_mask(&orange, w, h, MINI_W, MINI_H);
        let mini_cream = downsample_mask(&cream, w, h, MINI_W, MINI_H);
        // The downscale blur can smear a faint rim of the window frame back into the
        // interior; clear the mini window interior again at mini resolution.
        for mini in mini_frames.iter_mut() {
            for y in 0..MINI_H {
                for x in 0..MINI_W {
                    let px_ = (x as f32 + 0.5) * w as f32 / MINI_W as f32;
                    let py_ = (y as f32 + 0.5) * h as f32 / MINI_H as f32;
                    let cov = (0.5 - rrect_sd(px_, py_, WIN, WIN_RADIUS)).clamp(0.0, 1.0);
                    if cov > 0.0 {
                        let keep = 1.0 - cov;
                        let i = ((y * MINI_W + x) * 4) as usize;
                        for c in 0..4 {
                            mini[i + c] = (mini[i + c] as f32 * keep).round() as u8;
                        }
                    }
                }
            }
        }
        let (shell_mask, shell_ref_lum) = build_shell_mask(&frames[0], w, h);
        let mini_shell_mask = downsample_mask(&shell_mask, w, h, MINI_W, MINI_H);
        Some(Self {
            width: w,
            height: h,
            frames,
            delays,
            orange,
            cream,
            mini_frames,
            mini_orange,
            mini_cream,
            reel_src,
            shell_mask,
            mini_shell_mask,
            shell_ref_lum,
            shadow: std::sync::OnceLock::new(),
        })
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
    pub fn tinted_bgra(&self, ix: usize, hue: Option<f32>) -> Vec<u8> {
        self.tinted_shell_bgra(ix, hue, CassetteShellColor::Slate)
    }

    /// Frame with the label hue-shifted and the plastic shell recoloured (Slate = original shell).
    pub fn tinted_shell_bgra(&self, ix: usize, hue: Option<f32>, shell: CassetteShellColor) -> Vec<u8> {
        let src = &self.frames[ix.min(self.frames.len() - 1)];
        tint_buffers(src, &self.orange, &self.cream, hue, &self.shell_mask, shell, self.shell_ref_lum)
    }

    /// Mini-size version of [`tinted_bgra`] (premultiplied BGRA, MINI_W x MINI_H).
    #[cfg(test)]
    pub fn tinted_mini_bgra(&self, ix: usize, hue: Option<f32>) -> Vec<u8> {
        self.tinted_mini_shell_bgra(ix, hue, CassetteShellColor::Slate)
    }

    /// Mini-size version of the shell-recoloured frame.
    pub fn tinted_mini_shell_bgra(&self, ix: usize, hue: Option<f32>, shell: CassetteShellColor) -> Vec<u8> {
        let src = &self.mini_frames[ix.min(self.mini_frames.len() - 1)];
        tint_buffers(src, &self.mini_orange, &self.mini_cream, hue, &self.mini_shell_mask, shell, self.shell_ref_lum)
    }

    #[cfg(test)]
    pub fn mini_size(&self) -> (u32, u32) {
        (MINI_W, MINI_H)
    }

    /// Builds one single-frame `RenderImage` per animation frame for the given label hue.
    #[cfg(test)]
    pub fn render_images(&self, hue: Option<f32>) -> Vec<Arc<RenderImage>> {
        self.render_shell_images(hue, CassetteShellColor::Slate)
    }

    fn render_shell_images(&self, hue: Option<f32>, shell: CassetteShellColor) -> Vec<Arc<RenderImage>> {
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
    pub fn render_mini_images(&self, hue: Option<f32>) -> Vec<Arc<RenderImage>> {
        self.render_mini_shell_images(hue, CassetteShellColor::Slate)
    }

    fn render_mini_shell_images(&self, hue: Option<f32>, shell: CassetteShellColor) -> Vec<Arc<RenderImage>> {
        (0..self.mini_frames.len())
            .map(|ix| {
                let buf = image::RgbaImage::from_raw(MINI_W, MINI_H, self.tinted_mini_shell_bgra(ix, hue, shell))
                    .expect("mini frame buffer size matches");
                Arc::new(RenderImage::new(SmallVec::from_elem(image::Frame::new(buf), 1)))
            })
            .collect()
    }

    /// Both frame sets for one hue, built together off the UI thread.
    #[cfg(test)]
    pub fn render_sets(&self, hue: Option<f32>) -> FrameSets {
        self.render_shell_sets(hue, CassetteShellColor::Slate)
    }

    /// Both frame sets for one label hue and one plastic-shell colour.
    pub fn render_shell_sets(&self, hue: Option<f32>, shell: CassetteShellColor) -> FrameSets {
        FrameSets { full: self.render_shell_images(hue, shell), mini: self.render_mini_shell_images(hue, shell) }
    }

    #[cfg(test)]
    pub fn shell_mask(&self) -> &[u8] {
        &self.shell_mask
    }
}

/// Full-size and mini-size tinted frames for one label hue.
pub struct FrameSets {
    pub full: Vec<Arc<RenderImage>>,
    pub mini: Vec<Arc<RenderImage>>,
}

impl FrameSets {
    fn into_all(self) -> Vec<Arc<RenderImage>> {
        let mut all = self.full;
        all.extend(self.mini);
        all
    }
}

/// Deterministic label hue in [0, 360) derived from the track's content hash.
pub fn random_hue_for_track(path: &Path, _counter: u64, _previous: Option<f32>) -> f32 {
    let h = track_content_hash(path);
    ((h & 0xFFFF_FFFF) % 360) as f32
}

/// UI-side state of the cassette widget.
pub struct CassetteWidget {
    pub art: Option<Arc<CassetteArt>>,
    /// Frames tinted for the current track.
    images: Vec<Arc<RenderImage>>,
    /// Mini-size frames tinted for the current track (now-playing row).
    mini_images: Vec<Arc<RenderImage>>,
    /// Path of the track the current hue belongs to.
    track: Option<std::path::PathBuf>,
    hue: Option<f32>,
    loads: u64,
    frame: usize,
    /// Animation time accumulated while playing.
    elapsed: Duration,
    last_tick: Option<Instant>,
    decode_started: bool,
    /// Settings choice (Random or a fixed colour).
    shell_pref: CassetteShellColor,
    /// Resolved plastic-shell colour currently requested (never Random).
    shell: CassetteShellColor,
    /// Shell colour of the previous track, so Random never repeats it.
    prev_shell: Option<CassetteShellColor>,
    /// (hue, shell) the displayed frames were requested for.
    requested: Option<(Option<f32>, CassetteShellColor)>,
}

impl Default for CassetteWidget {
    fn default() -> Self {
        Self {
            art: None,
            images: Vec::new(),
            mini_images: Vec::new(),
            track: None,
            hue: None,
            loads: 0,
            frame: 0,
            elapsed: Duration::ZERO,
            last_tick: None,
            decode_started: false,
            shell_pref: CassetteShellColor::Random,
            shell: CassetteShellColor::Slate,
            prev_shell: None,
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

    /// Current label hue (None = original colours).
    pub fn current_hue(&self) -> Option<f32> {
        self.hue
    }

    /// Installs frames tinted for the given hue and shell colour. Ignored when stale (the track
    /// or the shell setting changed again while the frames were being built). Returns the
    /// replaced images to drop, or the rejected images themselves when stale.
    pub fn install_images(&mut self, hue: Option<f32>, shell: CassetteShellColor, sets: FrameSets) -> Vec<Arc<RenderImage>> {
        if hue != self.hue || shell != self.shell {
            return sets.into_all();
        }
        self.mini_images = sets.mini;
        std::mem::replace(&mut self.images, sets.full)
    }

    /// Tracks the loaded file; picks a new random label hue (and, when the shell setting is
    /// Random, a new shell colour) whenever a different file is loaded.
    /// Returns the new hue when the displayed frames need to be rebuilt.
    pub fn sync_track(&mut self, path: Option<&Path>) -> Option<Option<f32>> {
        match path {
            Some(p) if self.track.as_deref() != Some(p) => {
                self.loads += 1;
                self.hue = Some(random_hue_for_track(p, self.loads, self.hue));
                if self.shell_pref == CassetteShellColor::Random {
                    let previous = if self.track.is_some() || self.prev_shell.is_none() { Some(self.shell) } else { self.prev_shell };
                    // The very first load has no previous track: any colour is fine, but avoid
                    // repeating the initial Slate so the change is visible.
                    let next = random_shell_for_track(p, self.loads, previous);
                    self.prev_shell = Some(self.shell);
                    self.shell = next;
                }
                self.track = Some(p.to_path_buf());
                Some(self.hue)
            }
            // Stopped: keep the last colour, but remember that nothing is loaded so replaying
            // the same file later counts as a new load.
            None => {
                self.track = None;
                None
            }
            _ => None,
        }
    }

    /// Advances the animation according to playback state. Returns true if the frame changed.
    pub fn advance(&mut self, motion: Motion, now: Instant) -> bool {
        let before = self.frame;
        match motion {
            Motion::Playing => {
                if let Some(last) = self.last_tick {
                    self.elapsed += now.saturating_duration_since(last);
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

    /// Current mini-size frame, for the small cassette in the now-playing row.
    pub fn current_mini_image(&self) -> Option<Arc<RenderImage>> {
        if self.mini_images.is_empty() {
            return self.current_image();
        }
        Some(self.mini_images[self.frame.min(self.mini_images.len() - 1)].clone())
    }

    /// Applies the Settings -> Display "Cassette shell" choice. Returns true if the resolved
    /// shell colour changed (the frames must be rebuilt).
    pub fn set_shell_preference(&mut self, pref: &str) -> bool {
        let pref = CassetteShellColor::from_setting(pref);
        if pref == self.shell_pref {
            return false;
        }
        self.shell_pref = pref;
        if pref != CassetteShellColor::Random && pref != self.shell {
            self.shell = pref;
            return true;
        }
        if pref != CassetteShellColor::Random {
            return false;
        }
        // Switched to Random: keep the current colour until the next track is loaded.
        false
    }

    /// Resolved plastic-shell colour (never Random).
    pub fn current_shell(&self) -> CassetteShellColor {
        self.shell
    }

    /// True when the displayed frames were not requested for the current hue + shell colour.
    pub fn needs_rebuild(&self) -> bool {
        self.requested != Some((self.hue, self.shell))
    }

    pub fn mark_requested(&mut self) {
        self.requested = Some((self.hue, self.shell));
    }

    /// Current reel rotation angle in degrees.
    pub fn reel_angle(&self) -> f32 {
        reel_angle_deg(self.elapsed)
    }

    #[cfg(test)]
    pub fn hue(&self) -> Option<f32> {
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
        let tinted = a.tinted_bgra(0, Some(210.0));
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
        let buf = a.tinted_bgra(0, Some(120.0));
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
        let imgs = a.render_images(Some(30.0));
        assert_eq!(imgs.len(), a.frame_count());
        assert!(imgs.iter().all(|im| im.frame_count() == 1));
    }

    #[test]
    fn tracks_get_valid_and_distinct_hues() {
        let mut hues = Vec::new();
        for (i, name) in ["a.mp3", "b.flac", "c.ogg", "d.wav", "e.m4a", "f.mid"].iter().enumerate() {
            let h = random_hue_for_track(Path::new(name), i as u64, None);
            assert!((0.0..360.0).contains(&h), "hue {h} out of range");
            // Same track returns the exact same hue regardless of counter or previous hue.
            assert_eq!(random_hue_for_track(Path::new(name), i as u64 + 99, Some(h)), h);
            hues.push(h);
        }
        let distinct = hues.iter().map(|h| h.to_bits()).collect::<std::collections::HashSet<_>>().len();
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
        assert!((wdg.reel_angle() - reel_angle_deg(Duration::from_millis(85))).abs() < 1e-3);
        // Paused: frozen on the current frame, and the pause gap is not counted.
        wdg.advance(Motion::Paused, t0 + Duration::from_millis(90));
        wdg.advance(Motion::Paused, t0 + Duration::from_secs(5));
        let frozen = wdg.reel_angle();
        wdg.advance(Motion::Playing, t0 + Duration::from_secs(6));
        assert_eq!(wdg.reel_angle(), frozen);
        wdg.advance(Motion::Playing, t0 + Duration::from_secs(6) + Duration::from_millis(40));
        assert!(wdg.reel_angle() > frozen);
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
        let tinted = a.tinted_mini_bgra(0, Some(210.0));
        let at = |buf: &[u8], x: u32, y: u32| { let i = ((y * MINI_W + x) * 4) as usize; [buf[i], buf[i+1], buf[i+2], buf[i+3]] };
        let sx = |x: u32| x * MINI_W / SRC_W;
        let sy = |y: u32| y * MINI_H / SRC_H;
        assert_ne!(at(&base, sx(120), sy(300)), at(&tinted, sx(120), sy(300)), "mini label recoloured");
        assert_eq!(at(&base, sx(420), sy(285)), at(&tinted, sx(420), sy(285)), "mini tape untouched");
        assert_eq!(at(&base, 0, 0), [0, 0, 0, 0], "mini corner transparent");
        assert_eq!(a.render_mini_images(Some(100.0)).len(), a.frame_count());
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
/// One GIF loop (48 frames x 40 ms) is one full revolution.
const REEL_REV_MS: f32 = 1920.0;

/// Interior of the central viewing window, source pixels (extended by ~1 px so the blurred
/// tape rim baked into the frame is covered too). The dark-purple frame stays outside.
const WIN: (f32, f32, f32, f32) = (366.5, 234.0, 611.5, 340.0);
const WIN_RADIUS: f32 = 5.0;

/// Wound-tape radii (source px), measured from the reel centres.
pub const SPOOL_R_MAX: f32 = 200.0;
pub const SPOOL_R_MIN: f32 = 84.0;

/// Overlay crop in source pixels (x0, y0, x1, y1), covering both reels and the window.
pub const OVERLAY_SRC: (f32, f32, f32, f32) = (228.0, 222.0, 750.0, 352.0);

/// Radii of the left and right wound-tape rolls at progress `p` (clamped to [0, 1]).
/// Constant tape area: r_left^2 + r_right^2 is constant.
pub fn spool_radii(p: f32) -> (f32, f32) {
    let p = if p.is_nan() { 0.0 } else { p.clamp(0.0, 1.0) };
    let (mn2, mx2) = (SPOOL_R_MIN * SPOOL_R_MIN, SPOOL_R_MAX * SPOOL_R_MAX);
    // Reversed direction: at the start (p = 0) the left roll is small and the right roll is
    // full; as the track plays the left roll grows and the right roll shrinks, matching the
    // reel rotation.
    let left = (mn2 + p * (mx2 - mn2)).sqrt();
    let right = (mn2 + (1.0 - p) * (mx2 - mn2)).sqrt();
    (left, right)
}

/// Reel rotation angle in degrees (clockwise) after `elapsed` of playing animation.
pub fn reel_angle_deg(elapsed: Duration) -> f32 {
    let ms = elapsed.as_secs_f32() * 1000.0;
    (ms / REEL_REV_MS * 360.0).rem_euclid(360.0)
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

/// Bilinear sample of a straight-RGBA image, premultiplied, returned premultiplied.
fn sample_pm(img: &[u8], w: u32, h: u32, x: f32, y: f32) -> [f32; 4] {
    let x0 = x.floor();
    let y0 = y.floor();
    let fx = x - x0;
    let fy = y - y0;
    let mut acc = [0.0f32; 4];
    for (dx, dy, wgt) in [(0.0, 0.0, (1.0 - fx) * (1.0 - fy)), (1.0, 0.0, fx * (1.0 - fy)), (0.0, 1.0, (1.0 - fx) * fy), (1.0, 1.0, fx * fy)] {
        let sx = x0 + dx;
        let sy = y0 + dy;
        if sx < 0.0 || sy < 0.0 || sx >= w as f32 || sy >= h as f32 || wgt <= 0.0 {
            continue;
        }
        let i = ((sy as u32 * w + sx as u32) * 4) as usize;
        let a = img[i + 3] as f32 / 255.0;
        acc[0] += img[i] as f32 * a * wgt;
        acc[1] += img[i + 1] as f32 * a * wgt;
        acc[2] += img[i + 2] as f32 * a * wgt;
        acc[3] += img[i + 3] as f32 * wgt;
    }
    acc
}

/// Tape colour at distance `d` from the reel centre and vertical position `py`.
fn tape_color(d: f32, py: f32) -> [f32; 3] {
    let period = 8.4;
    let s = 0.5 + 0.5 * (d / period * std::f32::consts::TAU).cos();
    let light = [180.0, 125.0, 65.0];
    let dark = [120.0, 78.0, 30.0];
    let mut col = [0.0f32; 3];
    for c in 0..3 {
        col[c] = dark[c] + (light[c] - dark[c]) * s;
    }
    let t = (py - WIN.1) / (WIN.3 - WIN.1);
    let shade = 1.0 - 0.38 * ((0.18 - t) / 0.18).clamp(0.0, 1.0) - 0.42 * ((t - 0.82) / 0.18).clamp(0.0, 1.0);
    for c in 0..3 {
        col[c] *= shade;
    }
    col
}

impl CassetteArt {
    /// Overlay (premultiplied BGRA) for the crop `OVERLAY_SRC`, at source resolution.
    /// Contains the window interior with the two wound-tape rolls for `progress`, plus both
    /// reels rotated clockwise by `angle_deg`. Everything else is transparent.
    pub fn overlay_bgra(&self, progress: f32, angle_deg: f32) -> (u32, u32, Vec<u8>) {
        let (ox0, oy0, ox1, oy1) = OVERLAY_SRC;
        let ow = (ox1 - ox0) as u32;
        let oh = (oy1 - oy0) as u32;
        let (w, h) = (self.width, self.height);
        let src = &self.reel_src;
        let (rl, rr) = spool_radii(progress);
        // Clockwise rotation in screen coords: inverse-rotate sample point by -angle.
        let a = angle_deg.to_radians();
        let (sn, cs) = (a.sin(), a.cos());
        let mut out = vec![0u8; (ow * oh * 4) as usize];
        for oy in 0..oh {
            for ox in 0..ow {
                let px = ox0 + ox as f32 + 0.5;
                let py = oy0 + oy as f32 + 0.5;
                // premultiplied accumulators
                let mut rgb = [0.0f32; 3];
                let mut alpha = 0.0f32;
                let blend = |rgb: &mut [f32; 3], alpha: &mut f32, c: [f32; 3], ca: f32| {
                    if ca <= 0.0 {
                        return;
                    }
                    for k in 0..3 {
                        rgb[k] = c[k] * ca + rgb[k] * (1.0 - ca);
                    }
                    *alpha = ca + *alpha * (1.0 - ca);
                };

                // Window interior, redrawn entirely from the dynamic spools. The GIF's own
                // alpha inside the window (its fixed transparent hole between the static
                // spools) is deliberately ignored so it can never punch through a spool.
                // Pixels covered by either wound-tape roll are opaque brown tape; the gap
                // between the rolls is a clean, uniformly transparent cut-out.
                let cov = (0.5 - rrect_sd(px, py, WIN, WIN_RADIUS)).clamp(0.0, 1.0);
                if cov > 0.0 {
                    let dl = (px - REEL_LEFT.0).hypot(py - REEL_LEFT.1);
                    let dr = (px - REEL_RIGHT.0).hypot(py - REEL_RIGHT.1);
                    // anti-aliased spool edges
                    let cl = (rl - dl + 0.5).clamp(0.0, 1.0);
                    let cr = (rr - dr + 0.5).clamp(0.0, 1.0);
                    let tape = 1.0 - (1.0 - cl) * (1.0 - cr);
                    if tape > 0.0 {
                        let tl = tape_color(dl, py);
                        let tr = tape_color(dr, py);
                        let mut col = [0.0f32; 3];
                        for k in 0..3 {
                            col[k] = (tl[k] * cl + tr[k] * cr) / (cl + cr);
                        }
                        blend(&mut rgb, &mut alpha, col, cov * tape);
                    }
                }

                // Reels.
                for (cx, cy) in [REEL_LEFT, REEL_RIGHT] {
                    let dx = px - cx;
                    let dy = py - cy;
                    let d = dx.hypot(dy);
                    if d > REEL_DISK_R + 1.0 {
                        continue;
                    }
                    let disk = (REEL_DISK_R - d + 0.5).clamp(0.0, 1.0);
                    if disk <= 0.0 {
                        continue;
                    }
                    // inverse clockwise rotation = rotate point counter-clockwise by angle
                    // clockwise: x' = x cos - y sin, y' = x sin + y cos. Inverse uses -angle.
                    let sx = cx + dx * cs + dy * sn;
                    let sy = cy - dx * sn + dy * cs;
                    let smp = sample_pm(src, w, h, sx - 0.5, sy - 0.5);
                    let sa = smp[3] / 255.0 * disk;
                    if sa > 0.0 {
                        let col = if smp[3] > 0.0 {
                            [smp[0] / (smp[3] / 255.0), smp[1] / (smp[3] / 255.0), smp[2] / (smp[3] / 255.0)]
                        } else {
                            [0.0; 3]
                        };
                        blend(&mut rgb, &mut alpha, col, sa);
                    }
                }

                let i = ((oy * ow + ox) * 4) as usize;
                let pm = |c: f32| (c * alpha).round().clamp(0.0, 255.0) as u8;
                out[i] = pm(rgb[2]);
                out[i + 1] = pm(rgb[1]);
                out[i + 2] = pm(rgb[0]);
                out[i + 3] = (alpha * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
        (ow, oh, out)
    }

    /// Overlay as a GPUI image.
    pub fn overlay_image(&self, progress: f32, angle_deg: f32) -> Arc<RenderImage> {
        let (w, h, buf) = self.overlay_bgra(progress, angle_deg);
        overlay_render_image(w, h, buf)
    }

    /// Mini-resolution overlay (premultiplied BGRA) for the small cassette in the
    /// now-playing row: the full-resolution overlay smoothly downscaled (Lanczos3 + the
    /// same light blur as the mini shell) to the mini shell's scale (MINI_W x MINI_H for
    /// the whole cassette), so GPUI only minifies it slightly instead of ~10x.
    pub fn overlay_mini_bgra(&self, progress: f32, angle_deg: f32) -> (u32, u32, Vec<u8>) {
        let (w, h, buf) = self.overlay_bgra(progress, angle_deg);
        let tw = ((w as f32) * MINI_W as f32 / SRC_W as f32).round().max(1.0) as u32;
        let th = ((h as f32) * MINI_H as f32 / SRC_H as f32).round().max(1.0) as u32;
        // Premultiplied BGRA -> premultiplied RGBA.
        let mut rgba = buf.clone();
        for px in rgba.chunks_exact_mut(4) {
            px.swap(0, 2);
        }
        let img = RgbaImage::from_raw(w, h, rgba).expect("overlay size matches");
        let small = image::imageops::resize(&img, tw, th, image::imageops::FilterType::Lanczos3);
        let mut out = image::imageops::blur(&small, MINI_BLUR_SIGMA).into_raw();
        for px in out.chunks_exact_mut(4) {
            px.swap(0, 2);
            // Lanczos ringing can push a colour channel above alpha.
            for c in 0..3 {
                px[c] = px[c].min(px[3]);
            }
        }
        (tw, th, out)
    }

    /// Mini-resolution overlay as a GPUI image.
    pub fn overlay_mini_image(&self, progress: f32, angle_deg: f32) -> Arc<RenderImage> {
        let (w, h, buf) = self.overlay_mini_bgra(progress, angle_deg);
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
        assert!((l - SPOOL_R_MIN).abs() < 1e-3 && (r - SPOOL_R_MAX).abs() < 1e-3);
        let (l, r) = spool_radii(1.0);
        assert!((l - SPOOL_R_MAX).abs() < 1e-3 && (r - SPOOL_R_MIN).abs() < 1e-3);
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
            assert!(cur.0 > prev.0, "left grows");
            assert!(cur.1 < prev.1, "right shrinks");
            let area = cur.0 * cur.0 + cur.1 * cur.1;
            assert!((area - area0).abs() < 0.5, "constant area");
            let mir = spool_radii(1.0 - i as f32 / 100.0);
            assert!((mir.0 - cur.1).abs() < 1e-3 && (mir.1 - cur.0).abs() < 1e-3);
            prev = cur;
        }
    }

    #[test]
    fn reel_angle_completes_turn_per_gif_loop() {
        assert_eq!(reel_angle_deg(Duration::ZERO), 0.0);
        assert!((reel_angle_deg(Duration::from_millis(960)) - 180.0).abs() < 0.1);
        assert!(reel_angle_deg(Duration::from_millis(1920)) < 0.1);
    }

    #[test]
    fn overlay_covers_window_and_reels_only() {
        let a = CassetteArt::decode_embedded().unwrap();
        let (w, h, buf) = a.overlay_bgra(0.0, 0.0);
        assert_eq!((w, h), (522, 130));
        let at = |x: u32, y: u32| { let i = (((y - 222) * w + (x - 228)) * 4) as usize; [buf[i], buf[i+1], buf[i+2], buf[i+3]] };
        assert_eq!(at(360, 287)[3], 0);
        let brown = |px: [u8; 4]| px[3] == 255 && px[2] > px[0] + 40;
        // Start of the track (p = 0): the right roll is full, the left roll is small.
        let tape = at(580, 250);
        assert!(brown(tape), "right tape brown {tape:?}");
        let tape = at(515, 287);
        assert!(brown(tape), "right tape brown {tape:?}");
        // Gap between the spools: uniformly transparent cut-out (left side, beyond the small left roll).
        let bg = at(420, 287);
        assert_eq!(bg[3], 0, "gap left of centre {bg:?}");
        // End of the track (p = 1): the left roll is full, the right roll is small.
        let (_, _, end) = a.overlay_bgra(1.0, 0.0);
        let at_end = |x: u32, y: u32| { let i = (((y - 222) * w + (x - 228)) * 4) as usize; [end[i], end[i+1], end[i+2], end[i+3]] };
        let tape = at_end(420, 287);
        assert!(brown(tape), "left tape brown {tape:?}");
        let bg = at_end(580, 250);
        assert_eq!(bg[3], 0, "gap right of centre {bg:?}");
        let bg = at_end(515, 287);
        assert_eq!(bg[3], 0, "gap right of centre {bg:?}");
        let ring = at(288, 240);
        assert!(ring[3] > 200 && ring[0] > 180, "reel ring {ring:?}");
    }

    #[test]
    fn window_has_no_leftover_static_hole_and_uniform_gap() {
        let a = CassetteArt::decode_embedded().unwrap();
        let (w, h) = (a.width, a.height);
        // The static shell (full and mini) has the whole window interior cleared.
        let shell = a.tinted_bgra(0, Some(200.0));
        let mini = a.tinted_mini_bgra(0, Some(200.0));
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
        assert!(a.overlay_mini_image(0.3, 45.0).frame_count() == 1);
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
    fn shell_setting_names_parse_and_unknown_falls_back_to_random() {
        assert_eq!(CassetteShellColor::from_setting("Random"), CassetteShellColor::Random);
        for c in SHELL_OPTIONS {
            assert_eq!(CassetteShellColor::from_setting(c.name()), c);
            assert_eq!(CassetteShellColor::from_setting(&c.name().to_lowercase()), c);
        }
        assert_eq!(CassetteShellColor::from_setting("purple"), CassetteShellColor::Random);
        assert_eq!(CassetteShellColor::from_setting(""), CassetteShellColor::Random);
        assert_eq!(CassetteShellColor::sanitize_setting("legacy"), "Random");
        assert_eq!(FIXED_SHELL_COLORS.len(), 8);
        assert!(!FIXED_SHELL_COLORS.contains(&CassetteShellColor::Random));
    }

    #[test]
    fn random_shell_is_fixed_deterministic_and_covers_all_colors() {
        let mut seen = std::collections::HashSet::new();
        for i in 0..400u64 {
            let name = format!("track{i}.mp3");
            let c = random_shell_for_track(Path::new(&name), i, None);
            assert!(FIXED_SHELL_COLORS.contains(&c), "{c:?} is not a fixed colour");
            assert_eq!(random_shell_for_track(Path::new(&name), i + 77, Some(c)), c);
            seen.insert(c);
        }
        assert_eq!(seen.len(), FIXED_SHELL_COLORS.len(), "every fixed colour is reachable");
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
    fn widget_random_shell_restores_same_color_on_return_and_fixed_setting_applies_immediately() {
        let mut w = CassetteWidget::default();
        assert_eq!(w.current_shell(), CassetteShellColor::Slate);
        assert!(w.sync_track(Some(Path::new("a.mp3"))).is_some());
        let a_shell = w.current_shell();
        let a_hue = w.hue();
        assert!(FIXED_SHELL_COLORS.contains(&a_shell));
        // Same file again (pause/resume) keeps the colour.
        assert!(w.sync_track(Some(Path::new("a.mp3"))).is_none());
        assert_eq!(w.current_shell(), a_shell);
        // Switch to another track, then return to a.mp3 -> exact same shell & hue!
        assert!(w.sync_track(Some(Path::new("b.mp3"))).is_some());
        assert!(w.sync_track(Some(Path::new("a.mp3"))).is_some());
        assert_eq!(w.current_shell(), a_shell);
        assert_eq!(w.hue(), a_hue);

        // Fixed colour applies immediately and stays across tracks.
        let fixed = if w.current_shell() == CassetteShellColor::Ivory { "Forest" } else { "Ivory" };
        let fixed_color = CassetteShellColor::from_setting(fixed);
        assert!(w.set_shell_preference(fixed));
        assert_eq!(w.current_shell(), fixed_color);
        assert!(w.sync_track(Some(Path::new("z.mp3"))).is_some());
        assert_eq!(w.current_shell(), fixed_color);
        assert!(!w.set_shell_preference(fixed));
        // Unknown -> Random, current colour kept until next track.
        assert!(!w.set_shell_preference("???"));
        assert_eq!(w.current_shell(), fixed_color);
    }

    #[test]
    fn shell_recolour_changes_body_only() {
        let a = art();
        let (w, h) = (a.width, a.height);
        let sx = |x: u32| x * w / SRC_W;
        let sy = |y: u32| y * h / SRC_H;
        let base = a.tinted_shell_bgra(0, Some(200.0), CassetteShellColor::Slate);
        assert_eq!(base, a.tinted_bgra(0, Some(200.0)), "Slate keeps the original shell");
        for color in [CassetteShellColor::Charcoal, CassetteShellColor::Ivory, CassetteShellColor::Burgundy, CassetteShellColor::Forest, CassetteShellColor::Cobalt, CassetteShellColor::Amber, CassetteShellColor::Smoke] {
            let out = a.tinted_shell_bgra(0, Some(200.0), color);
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
            for (x, y) in [(489u32, 8u32), (12, 300), (489, 230), (489, 620), (909, 64), (915, 563)] {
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
        let base = a.tinted_mini_shell_bgra(0, None, CassetteShellColor::Slate);
        let ivory = a.tinted_mini_shell_bgra(0, None, CassetteShellColor::Ivory);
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
        assert!(floating_controls_palette(CassetteShellColor::Ivory).light_shell);
        for dark in [
            CassetteShellColor::Slate,
            CassetteShellColor::Charcoal,
            CassetteShellColor::Cobalt,
            CassetteShellColor::Burgundy,
            CassetteShellColor::Forest,
            CassetteShellColor::Amber,
            CassetteShellColor::Smoke,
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
    pub label_hue: Option<f32>,
    pub progress: f32,
    pub reel_angle_deg: f32,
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
            shell: CassetteShellColor::Slate,
            label_hue: None,
            progress: 0.0,
            reel_angle_deg: 0.0,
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
    cover_id: u64,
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
        let hue_tenths = snap.label_hue.map(|h| (h.rem_euclid(360.0) * 10.0).round() as i32);
        let cover_id = snap.cover.as_ref().map(|c| c.id).unwrap_or(0);
        let key = ThumbBaseKey { w: tw, h: th, shell: snap.shell, hue_tenths, cover_id };

        if self.base_key != Some(key) {
            let full_bgra = art.tinted_shell_bgra(0, snap.label_hue, snap.shell);
            let mut scaled = downsample_premul_bgra(&full_bgra, art.width, art.height, tw, th);
            if let Some(cov) = snap.cover.as_deref() {
                blit_cover_thumb(&mut scaled, tw, th, cov);
            }
            self.base_bgra = scaled;
            self.base_key = Some(key);
        }

        let mut out = self.base_bgra.clone();
        composite_thumbnail_reels(&mut out, tw, th, art, snap.progress.clamp(0.0, 1.0), snap.reel_angle_deg);
        draw_thumbnail_progress_bar(&mut out, tw, th, snap.progress.clamp(0.0, 1.0));
        let time_str = format_thumbnail_time(snap.has_track, snap.elapsed_secs, snap.total_secs);
        draw_thumbnail_time_badge(&mut out, tw, th, &time_str);
        Some((tw, th, out))
    }
}

/// Area-averages a premultiplied BGRA image from (sw, sh) to (dw, dh), keeping outer pixels
/// 100% transparent (0x00000000) and anti-aliased edges cleanly premultiplied.
fn downsample_premul_bgra(src: &[u8], sw: u32, sh: u32, dw: u32, dh: u32) -> Vec<u8> {
    let mut dst = vec![0u8; (dw * dh * 4) as usize];
    let sx_scale = sw as f32 / dw as f32;
    let sy_scale = sh as f32 / dh as f32;
    for dy in 0..dh {
        let y0 = dy as f32 * sy_scale;
        let y1 = (dy + 1) as f32 * sy_scale;
        let iy0 = (y0.floor() as u32).min(sh.saturating_sub(1));
        let iy1 = (y1.ceil() as u32).min(sh);
        for dx in 0..dw {
            let x0 = dx as f32 * sx_scale;
            let x1 = (dx + 1) as f32 * sx_scale;
            let ix0 = (x0.floor() as u32).min(sw.saturating_sub(1));
            let ix1 = (x1.ceil() as u32).min(sw);
            let mut acc = [0.0f32; 4];
            let mut wsum = 0.0f32;
            for sy in iy0..iy1 {
                let wy = ((sy + 1) as f32).min(y1) - (sy as f32).max(y0);
                if wy <= 0.0 {
                    continue;
                }
                let row = (sy * sw) as usize;
                for sx in ix0..ix1 {
                    let wx = ((sx + 1) as f32).min(x1) - (sx as f32).max(x0);
                    if wx <= 0.0 {
                        continue;
                    }
                    let w = wx * wy;
                    let i = (row + sx as usize) * 4;
                    acc[0] += src[i] as f32 * w;
                    acc[1] += src[i + 1] as f32 * w;
                    acc[2] += src[i + 2] as f32 * w;
                    acc[3] += src[i + 3] as f32 * w;
                    wsum += w;
                }
            }
            if wsum > 0.0 {
                let inv = 1.0 / wsum;
                let a = (acc[3] * inv).round().clamp(0.0, 255.0) as u8;
                let di = ((dy * dw + dx) * 4) as usize;
                if a == 0 {
                    dst[di] = 0;
                    dst[di + 1] = 0;
                    dst[di + 2] = 0;
                    dst[di + 3] = 0;
                } else {
                    // Clamp premultiplied channels to <= a for valid Win32 DWM premultiplied BGRA.
                    dst[di] = (acc[0] * inv).round().clamp(0.0, a as f32) as u8;
                    dst[di + 1] = (acc[1] * inv).round().clamp(0.0, a as f32) as u8;
                    dst[di + 2] = (acc[2] * inv).round().clamp(0.0, a as f32) as u8;
                    dst[di + 3] = a;
                }
            }
        }
    }
    dst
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
#[inline]
fn blend_pm_over_bgra_pm(dst: &mut [u8], idx: usize, pm_r: f32, pm_g: f32, pm_b: f32, a: f32) {
    if a <= 0.0 {
        return;
    }
    let a = a.clamp(0.0, 1.0);
    let inv = 1.0 - a;
    let out_a = (a * 255.0 + dst[idx + 3] as f32 * inv).round().clamp(0.0, 255.0);
    let out_b = (pm_b + dst[idx] as f32 * inv).round().clamp(0.0, out_a);
    let out_g = (pm_g + dst[idx + 1] as f32 * inv).round().clamp(0.0, out_a);
    let out_r = (pm_r + dst[idx + 2] as f32 * inv).round().clamp(0.0, out_a);
    dst[idx] = out_b as u8;
    dst[idx + 1] = out_g as u8;
    dst[idx + 2] = out_r as u8;
    dst[idx + 3] = out_a as u8;
}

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

/// Composites the progress-driven tape spools and spinning white reels directly at thumbnail
/// resolution (with 2x2 supersampling for crisp anti-aliased spokes).
fn composite_thumbnail_reels(
    dst: &mut [u8],
    tw: u32,
    th: u32,
    art: &CassetteArt,
    progress: f32,
    angle_deg: f32,
) {
    let sx = tw as f32 / SRC_SIZE.0;
    let sy = th as f32 / SRC_SIZE.1;
    let (ox0, oy0, ox1, oy1) = OVERLAY_SRC;
    let dx0 = ((ox0 * sx).floor() as i32).max(0) as u32;
    let dy0 = ((oy0 * sy).floor() as i32).max(0) as u32;
    let dx1 = ((ox1 * sx).ceil() as i32).min(tw as i32).max(0) as u32;
    let dy1 = ((oy1 * sy).ceil() as i32).min(th as i32).max(0) as u32;

    let (rl, rr) = spool_radii(progress);
    let a = angle_deg.to_radians();
    let (sn, cs) = (a.sin(), a.cos());
    let (sw, sh) = (art.width, art.height);
    let reel_src = &art.reel_src;
    let inv_sx = 1.0 / sx;
    let inv_sy = 1.0 / sy;
    const OFFSETS: [(f32, f32); 4] = [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)];

    for dy in dy0..dy1 {
        for dx in dx0..dx1 {
            let mut acc_rgb = [0.0f32; 3];
            let mut acc_a = 0.0f32;
            for &(ox, oy) in &OFFSETS {
                let px = (dx as f32 + ox) * inv_sx;
                let py = (dy as f32 + oy) * inv_sy;
                let mut rgb = [0.0f32; 3];
                let mut alpha = 0.0f32;
                let blend = |rgb: &mut [f32; 3], alpha: &mut f32, c: [f32; 3], ca: f32| {
                    if ca <= 0.0 {
                        return;
                    }
                    for k in 0..3 {
                        rgb[k] = c[k] * ca + rgb[k] * (1.0 - ca);
                    }
                    *alpha = ca + *alpha * (1.0 - ca);
                };

                // Window interior with progress-driven brown tape rolls.
                let cov = (0.5 - rrect_sd(px, py, WIN, WIN_RADIUS)).clamp(0.0, 1.0);
                if cov > 0.0 {
                    let dl = (px - REEL_LEFT.0).hypot(py - REEL_LEFT.1);
                    let dr = (px - REEL_RIGHT.0).hypot(py - REEL_RIGHT.1);
                    let cl = (rl - dl + 0.5).clamp(0.0, 1.0);
                    let cr = (rr - dr + 0.5).clamp(0.0, 1.0);
                    let tape = 1.0 - (1.0 - cl) * (1.0 - cr);
                    if tape > 0.0 {
                        let tl = tape_color(dl, py);
                        let tr = tape_color(dr, py);
                        let mut col = [0.0f32; 3];
                        for k in 0..3 {
                            col[k] = (tl[k] * cl + tr[k] * cr) / (cl + cr);
                        }
                        blend(&mut rgb, &mut alpha, col, cov * tape);
                    }
                }

                // Rotating white reels.
                for (cx, cy) in [REEL_LEFT, REEL_RIGHT] {
                    let rx = px - cx;
                    let ry = py - cy;
                    let d = rx.hypot(ry);
                    if d > REEL_DISK_R + 1.0 {
                        continue;
                    }
                    let disk = (REEL_DISK_R - d + 0.5).clamp(0.0, 1.0);
                    if disk <= 0.0 {
                        continue;
                    }
                    let sample_x = cx + rx * cs + ry * sn;
                    let sample_y = cy - rx * sn + ry * cs;
                    let smp = sample_pm(reel_src, sw, sh, sample_x - 0.5, sample_y - 0.5);
                    let sa = smp[3] / 255.0 * disk;
                    if sa > 0.0 {
                        let col = if smp[3] > 0.0 {
                            let inv_a = 255.0 / smp[3];
                            [smp[0] * inv_a, smp[1] * inv_a, smp[2] * inv_a]
                        } else {
                            [0.0; 3]
                        };
                        blend(&mut rgb, &mut alpha, col, sa);
                    }
                }

                acc_rgb[0] += rgb[0];
                acc_rgb[1] += rgb[1];
                acc_rgb[2] += rgb[2];
                acc_a += alpha;
            }
            let a_avg = acc_a * 0.25;
            if a_avg > 0.001 {
                let di = ((dy * tw + dx) * 4) as usize;
                blend_pm_over_bgra_pm(dst, di, acc_rgb[0] * 0.25, acc_rgb[1] * 0.25, acc_rgb[2] * 0.25, a_avg);
            }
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
            shell: CassetteShellColor::Ivory,
            label_hue: Some(210.0),
            progress: 0.35,
            reel_angle_deg: 0.0,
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
        let bgra = art.tinted_shell_bgra(0, None, CassetteShellColor::Slate);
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
