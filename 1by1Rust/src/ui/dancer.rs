//! Embedded 30-frame animated dancers (lazy-decoded, single-active-dancer cache).

use crate::ui::cassette::{Motion, Rect};
use gpui::RenderImage;
use smallvec::SmallVec;
use std::sync::Arc;
use std::time::Instant;

/// Default animation ID: the classic vector cassette.
pub const CASSETTE_ID: &str = "cassette";
/// Animation ID for the dancer picked from each track's content hash.
pub const DANCER_ID: &str = "dancer";
/// Normalized dancer frame dimensions (all 9 dancers share these exact dimensions & baseline).
pub const FRAME_W: u32 = 576;
pub const FRAME_H: u32 = 532;
pub const FRAME_COUNT: usize = 30;

/// Base animation rate at playback speed 1.0 (30 frames = 2.0 s loop).
pub const BASE_FPS: f32 = 15.0;

/// Small preview dimensions for Settings -> Display.
#[cfg(test)]
pub const PREVIEW_W: u32 = 96;
#[cfg(test)]
pub const PREVIEW_H: u32 = 89;

/// An option shown in the Settings -> Display Animation popup dropdown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnimationOption {
    pub id: &'static str,
    pub name: &'static str,
}

/// All selectable player animations in dropdown display order.
pub const ANIMATION_OPTIONS: &[AnimationOption] = &[
    AnimationOption { id: CASSETTE_ID, name: "Cassette" },
    AnimationOption { id: DANCER_ID, name: "Dancer" },
];

/// The nine embedded dancers. Their old individual IDs migrate to `dancer`.
pub const DANCERS: &[AnimationOption] = &[
    AnimationOption { id: "tyris_flare", name: "Tyris Flare" },
    AnimationOption { id: "anna_williams", name: "Anna Williams" },
    AnimationOption { id: "nina_williams", name: "Nina Williams" },
    AnimationOption { id: "julia_chang", name: "Julia Chang" },
    AnimationOption { id: "lara_croft", name: "Lara Croft" },
    AnimationOption { id: "christie_monteiro", name: "Christie Monteiro" },
    AnimationOption { id: "catalina", name: "Catalina" },
    AnimationOption { id: "katarina_alves", name: "Katarina Alves" },
    AnimationOption { id: "nina_bikini", name: "Nina Bikini" },
];

/// Rendering surfaces that show either the cassette or the selected dancer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenderSurface {
    /// Small cassette next to the now-playing row in the track list.
    MiniList,
    /// Windows taskbar hover thumbnail.
    TaskbarThumbnail,
    /// Full-width expanded player stage.
    Expanded,
    /// Frameless transparent floating window.
    Floating,
}

fn character_id(id: &str) -> Option<&'static str> {
    let trimmed = id.trim();
    DANCERS.iter().find(|d| d.id.eq_ignore_ascii_case(trimmed)).map(|d| d.id)
}

/// Returns the canonical animation ID, migrating old individual dancer IDs to `"dancer"`
/// and falling back to `"cassette"` for unknown values.
pub fn sanitize_animation(id: &str) -> &'static str {
    let trimmed = id.trim();
    if trimmed.eq_ignore_ascii_case(DANCER_ID) || character_id(trimmed).is_some() {
        DANCER_ID
    } else {
        CASSETTE_ID
    }
}

/// Human-readable display name for an animation ID.
pub fn display_name(id: &str) -> &'static str {
    let canon = sanitize_animation(id);
    for opt in ANIMATION_OPTIONS {
        if opt.id == canon {
            return opt.name;
        }
    }
    "Cassette"
}

/// Dancer for a track content hash. Uses its own salt, independent of the cassette model and colours.
pub fn dancer_for_hash(h: u64) -> &'static str {
    let mixed = crate::ui::cassette::splitmix64_finalize(h ^ 0x4C8F_27B1_E963_0A5D);
    DANCERS[((mixed >> 36) % DANCERS.len() as u64) as usize].id
}

/// Dancer for the current track, or the first dancer when no track is loaded.
pub fn dancer_for_track(hash: Option<u64>) -> &'static str {
    hash.map(dancer_for_hash).unwrap_or(DANCERS[0].id)
}

/// Character name shown in the Settings preview.
pub fn character_name(id: &str) -> &'static str {
    DANCERS.iter().find(|d| d.id == id).map(|d| d.name).unwrap_or("Dancer")
}

/// True when the selected animation is the dancers option (not "cassette").
pub fn is_dancer(id: &str) -> bool {
    sanitize_animation(id) != CASSETTE_ID
}

/// True when the given surface should render the selected dancer instead of the cassette.
/// Mini list view and Windows taskbar thumbnail ALWAYS show the cassette.
pub fn stage_uses_dancer(animation: &str, surface: RenderSurface) -> bool {
    match surface {
        RenderSurface::MiniList | RenderSurface::TaskbarThumbnail => false,
        RenderSurface::Expanded | RenderSurface::Floating => is_dancer(animation),
    }
}

macro_rules! dancer_frames {
    ($dir:literal) => {
        &[
            include_bytes!(concat!("../../assets/dancers/", $dir, "/frame_00.png")),
            include_bytes!(concat!("../../assets/dancers/", $dir, "/frame_01.png")),
            include_bytes!(concat!("../../assets/dancers/", $dir, "/frame_02.png")),
            include_bytes!(concat!("../../assets/dancers/", $dir, "/frame_03.png")),
            include_bytes!(concat!("../../assets/dancers/", $dir, "/frame_04.png")),
            include_bytes!(concat!("../../assets/dancers/", $dir, "/frame_05.png")),
            include_bytes!(concat!("../../assets/dancers/", $dir, "/frame_06.png")),
            include_bytes!(concat!("../../assets/dancers/", $dir, "/frame_07.png")),
            include_bytes!(concat!("../../assets/dancers/", $dir, "/frame_08.png")),
            include_bytes!(concat!("../../assets/dancers/", $dir, "/frame_09.png")),
            include_bytes!(concat!("../../assets/dancers/", $dir, "/frame_10.png")),
            include_bytes!(concat!("../../assets/dancers/", $dir, "/frame_11.png")),
            include_bytes!(concat!("../../assets/dancers/", $dir, "/frame_12.png")),
            include_bytes!(concat!("../../assets/dancers/", $dir, "/frame_13.png")),
            include_bytes!(concat!("../../assets/dancers/", $dir, "/frame_14.png")),
            include_bytes!(concat!("../../assets/dancers/", $dir, "/frame_15.png")),
            include_bytes!(concat!("../../assets/dancers/", $dir, "/frame_16.png")),
            include_bytes!(concat!("../../assets/dancers/", $dir, "/frame_17.png")),
            include_bytes!(concat!("../../assets/dancers/", $dir, "/frame_18.png")),
            include_bytes!(concat!("../../assets/dancers/", $dir, "/frame_19.png")),
            include_bytes!(concat!("../../assets/dancers/", $dir, "/frame_20.png")),
            include_bytes!(concat!("../../assets/dancers/", $dir, "/frame_21.png")),
            include_bytes!(concat!("../../assets/dancers/", $dir, "/frame_22.png")),
            include_bytes!(concat!("../../assets/dancers/", $dir, "/frame_23.png")),
            include_bytes!(concat!("../../assets/dancers/", $dir, "/frame_24.png")),
            include_bytes!(concat!("../../assets/dancers/", $dir, "/frame_25.png")),
            include_bytes!(concat!("../../assets/dancers/", $dir, "/frame_26.png")),
            include_bytes!(concat!("../../assets/dancers/", $dir, "/frame_27.png")),
            include_bytes!(concat!("../../assets/dancers/", $dir, "/frame_28.png")),
            include_bytes!(concat!("../../assets/dancers/", $dir, "/frame_29.png")),
        ]
    };
}

/// Returns the embedded PNG bytes for the small preview image of a dancer.
pub fn embedded_preview_bytes(id: &str) -> Option<&'static [u8]> {
    match character_id(id).unwrap_or(CASSETTE_ID) {
        "tyris_flare" => Some(include_bytes!("../../assets/dancers/tyris_flare/preview.png")),
        "anna_williams" => Some(include_bytes!("../../assets/dancers/anna_williams/preview.png")),
        "nina_williams" => Some(include_bytes!("../../assets/dancers/nina_williams/preview.png")),
        "julia_chang" => Some(include_bytes!("../../assets/dancers/julia_chang/preview.png")),
        "lara_croft" => Some(include_bytes!("../../assets/dancers/lara_croft/preview.png")),
        "christie_monteiro" => Some(include_bytes!("../../assets/dancers/christie_monteiro/preview.png")),
        "catalina" => Some(include_bytes!("../../assets/dancers/catalina/preview.png")),
        "katarina_alves" => Some(include_bytes!("../../assets/dancers/katarina_alves/preview.png")),
        "nina_bikini" => Some(include_bytes!("../../assets/dancers/nina_bikini/preview.png")),
        _ => None,
    }
}

/// Returns the 30 embedded PNG frame byte slices for a dancer.
pub fn embedded_frame_bytes(id: &str) -> Option<&'static [&'static [u8]; FRAME_COUNT]> {
    match character_id(id).unwrap_or(CASSETTE_ID) {
        "tyris_flare" => Some(dancer_frames!("tyris_flare")),
        "anna_williams" => Some(dancer_frames!("anna_williams")),
        "nina_williams" => Some(dancer_frames!("nina_williams")),
        "julia_chang" => Some(dancer_frames!("julia_chang")),
        "lara_croft" => Some(dancer_frames!("lara_croft")),
        "christie_monteiro" => Some(dancer_frames!("christie_monteiro")),
        "catalina" => Some(dancer_frames!("catalina")),
        "katarina_alves" => Some(dancer_frames!("katarina_alves")),
        "nina_bikini" => Some(dancer_frames!("nina_bikini")),
        _ => None,
    }
}

/// Decodes a PNG byte slice into premultiplied BGRA pixels matching GPUI `RenderImage`.
pub fn decode_png_premultiplied_bgra(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), String> {
    let img = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
        .map_err(|e| format!("png decode failed: {e}"))?
        .into_rgba8();
    let (w, h) = img.dimensions();
    let raw = img.into_raw();
    let mut bgra = Vec::with_capacity(raw.len());
    for px in raw.chunks_exact(4) {
        let a = px[3] as u16;
        let b = ((px[2] as u16 * a + 127) / 255) as u8;
        let g = ((px[1] as u16 * a + 127) / 255) as u8;
        let r = ((px[0] as u16 * a + 127) / 255) as u8;
        bgra.push(b);
        bgra.push(g);
        bgra.push(r);
        bgra.push(px[3]);
    }
    Ok((w, h, bgra))
}

fn bgra_to_render_image(w: u32, h: u32, bgra: Vec<u8>) -> Arc<RenderImage> {
    let img = image::RgbaImage::from_raw(w, h, bgra).expect("dancer buffer size matches");
    Arc::new(RenderImage::new(SmallVec::from_elem(image::Frame::new(img), 1)))
}


/// Baseline the dancers' feet rest on, in normalized frame pixels.
pub const FEET_Y: f32 = 512.0;
/// Feet baseline as a fraction of the frame height.
pub const FEET_FRAC: f32 = FEET_Y / FRAME_H as f32;

/// Ground shadow ellipse size relative to the fitted dancer rect.
pub const SHADOW_W_FRAC: f32 = 0.60;
pub const SHADOW_H_FRAC: f32 = 0.085;
/// How far the shadow's centre sits below the feet baseline, as a fraction of its own height.
const SHADOW_CENTRE_BELOW_FEET: f32 = 0.10;

/// Where a dancer and its ground shadow are drawn inside a stage area.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DancerStageLayout {
    pub dancer: Rect,
    pub shadow: Rect,
}

impl DancerStageLayout {
    /// Y of the feet baseline.
    #[cfg(test)]
    pub fn feet_y(&self) -> f32 {
        self.dancer.y + self.dancer.h * FEET_FRAC
    }
}

/// Top of the visible figure area in frame pixels (the empty transparent margin above is
/// allowed to extend past the stage top, where the stage clips it).
pub const VISIBLE_TOP_Y: f32 = 110.0;
/// Bottom of the visible figure area (just below the feet baseline).
#[cfg(test)]
    #[allow(dead_code)]
    pub const VISIBLE_BOTTOM_Y: f32 = 516.0;

/// Portrait aspect ratio (width / height = 1 : 2) of the floating window when a dancer is shown.
pub const FLOATING_DANCER_ASPECT: f32 = 0.5;

/// Fits the dancer into the stage area (area coordinates), centred horizontally, sizing by the
/// visible figure (VISIBLE_TOP_Y..VISIBLE_BOTTOM_Y) instead of the whole frame, so the empty
/// transparent margin at the top of the 576x532 frames does not waste stage height. The frame
/// width never exceeds the area width, so arms stay unclipped during the spin. The feet sit right
/// above the ground shadow, and the shadow stays inside the bottom of the area.
pub fn dancer_stage_layout(area_w: f32, area_h: f32) -> DancerStageLayout {
    let zero = Rect { x: 0.0, y: 0.0, w: 0.0, h: 0.0 };
    if area_w <= 0.0 || area_h <= 0.0 {
        return DancerStageLayout { dancer: zero, shadow: zero };
    }
    let aspect = FRAME_W as f32 / FRAME_H as f32;
    let visible_top = VISIBLE_TOP_Y / FRAME_H as f32;
    let below_feet = SHADOW_H_FRAC * (0.5 + SHADOW_CENTRE_BELOW_FEET);
    // Vertical extent from the visible top down to the bottom of the shadow, in frame heights.
    let extent = FEET_FRAC - visible_top + below_feet;
    let bottom_pad = area_h * 0.01;
    let h_by_h = ((area_h - bottom_pad) / extent).max(1.0);
    let h_by_w = area_w / aspect;
    let h = h_by_h.min(h_by_w);
    let w = h * aspect;
    let shadow_h = h * SHADOW_H_FRAC;
    let shadow_w = (w * SHADOW_W_FRAC).min(area_w);
    let group_h = h * extent;
    // Bottom-align the visible figure + shadow group (any slack stays above the figure).
    let group_top = (area_h - bottom_pad - group_h).max(0.0);
    let top = group_top - h * visible_top;
    let dancer = Rect { x: (area_w - w) * 0.5, y: top, w, h };
    let feet = top + h * FEET_FRAC;
    let shadow = Rect {
        x: dancer.x + (w - shadow_w) * 0.5,
        y: feet + shadow_h * SHADOW_CENTRE_BELOW_FEET - shadow_h * 0.5,
        w: shadow_w,
        h: shadow_h,
    };
    DancerStageLayout { dancer, shadow }
}

/// Layout of the frameless floating window when a dancer is shown: the dancer stands above the
/// seek slider, and the transport pill sits underneath the seek slider. Window coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FloatingDancerLayout {
    pub dancer: Rect,
    pub shadow: Rect,
    pub seek: Rect,
    pub transport: Rect,
}

pub fn floating_dancer_layout(win_w: f32, win_h: f32) -> FloatingDancerLayout {
    let zero = Rect { x: 0.0, y: 0.0, w: 0.0, h: 0.0 };
    if win_w <= 0.0 || win_h <= 0.0 {
        return FloatingDancerLayout { dancer: zero, shadow: zero, seek: zero, transport: zero };
    }
    // Controls are sized from the window width so they stay usable in the narrow portrait window.
    // Clear of the thin portrait resize rim (8 px) with generous headroom, at every width.
    let bottom_margin = (win_w * 0.06).max(18.0);
    let transport_h = (win_w * 0.17).clamp(12.0, 48.0);
    let seek_h = (win_w * 0.10).clamp(8.0, 26.0);
    let gap = (win_w * 0.03).clamp(2.0, 8.0);
    // Side margins stay well clear of the left/right resize rims (8 px) even at 160 px wide.
    let transport_w = win_w * 0.80;
    let seek_w = win_w * 0.82;
    let transport = Rect {
        x: (win_w - transport_w) * 0.5,
        y: win_h - bottom_margin - transport_h,
        w: transport_w,
        h: transport_h,
    };
    let seek = Rect {
        x: (win_w - seek_w) * 0.5,
        y: transport.y - gap - seek_h,
        w: seek_w,
        h: seek_h,
    };
    let stage_h = (seek.y - gap).max(1.0);
    let stage = dancer_stage_layout(win_w, stage_h);
    FloatingDancerLayout { dancer: stage.dancer, shadow: stage.shadow, seek, transport }
}

/// Soft elliptical ground shadow (premultiplied BGRA black) for the dancers: darkest at the
/// centre under the feet and fading smoothly to fully transparent at the ellipse edge, so it has
/// no hard or boxy edges on light/dark themes or the transparent floating window.
pub fn ground_shadow_bgra(w: u32, h: u32) -> Vec<u8> {
    let mut out = vec![0u8; (w * h * 4) as usize];
    const PEAK: f32 = 0.46;
    for y in 0..h {
        for x in 0..w {
            let nx = ((x as f32 + 0.5) / w as f32) * 2.0 - 1.0;
            let ny = ((y as f32 + 0.5) / h as f32) * 2.0 - 1.0;
            let d = (nx * nx + ny * ny).sqrt();
            if d >= 1.0 {
                continue;
            }
            // Smooth falloff: (1 - d^2)^2 gives a soft centre and a zero-slope transparent edge.
            let f = 1.0 - d * d;
            let a = PEAK * f * f;
            let i = ((y * w + x) * 4) as usize;
            out[i + 3] = (a * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }
    out
}

pub const GROUND_SHADOW_W: u32 = 256;
pub const GROUND_SHADOW_H: u32 = 64;

/// Decodes the 30 frames of one dancer. Intended for a background executor.
pub fn decode_dancer(id: &str) -> Vec<Arc<RenderImage>> {
    let Some(raw_frames) = embedded_frame_bytes(id) else {
        return Vec::new();
    };
    let mut decoded = Vec::with_capacity(FRAME_COUNT);
    for bytes in raw_frames {
        match decode_png_premultiplied_bgra(bytes) {
            Ok((w, h, bgra)) => decoded.push(bgra_to_render_image(w, h, bgra)),
            Err(_) => return Vec::new(),
        }
    }
    decoded
}

/// Lazy single-dancer frame cache + speed-scaled continuous phase animator.
#[derive(Default)]
pub struct DancerWidget {
    loaded_id: Option<&'static str>,
    frames: Vec<Arc<RenderImage>>,
    desired: Option<&'static str>,
    decoding: Option<&'static str>,
    failed: Option<&'static str>,
    preview_id: Option<&'static str>,
    preview: Option<Arc<RenderImage>>,
    ground_shadow: Option<Arc<RenderImage>>,
    phase: f32,
    last_tick: Option<Instant>,
}

impl DancerWidget {
    /// Lazily decodes ONLY the requested dancer's 30 frames, evicting the previous dancer's frames.
    #[cfg(test)]
    pub fn ensure_loaded(&mut self, id: &str) -> Vec<Arc<RenderImage>> {
        let Some(canon) = character_id(id) else {
            return self.unload_frames();
        };
        if self.loaded_id == Some(canon) && self.frames.len() == FRAME_COUNT {
            return Vec::new();
        }
        let evicted = std::mem::take(&mut self.frames);
        let decoded = decode_dancer(canon);
        if decoded.len() == FRAME_COUNT {
            self.frames = decoded;
            self.loaded_id = Some(canon);
        } else {
            self.loaded_id = None;
        }
        evicted
    }

    /// Requests background decoding of the requested dancer.
    /// Keeps only the previously visible frame while waiting and runs at most one decode at a time.
    pub fn request_load(&mut self, id: &'static str) -> (Vec<Arc<RenderImage>>, Option<&'static str>) {
        let Some(canon) = character_id(id) else {
            return (self.unload_frames(), None);
        };
        if self.desired != Some(canon) {
            self.failed = None;
        }
        self.desired = Some(canon);
        if self.loaded_id == Some(canon) && self.frames.len() == FRAME_COUNT {
            return (Vec::new(), None);
        }
        let mut evicted = Vec::new();
        if self.frames.len() > 1 {
            let index = self.frame_index().min(self.frames.len() - 1);
            let kept = self.frames.swap_remove(index);
            evicted = std::mem::replace(&mut self.frames, vec![kept]);
        }
        self.loaded_id = None;
        if self.decoding.is_none() && self.failed != Some(canon) {
            self.decoding = Some(canon);
            return (evicted, Some(canon));
        }
        (evicted, None)
    }

    /// Installs a completed background decode if it is still wanted; returns images to release.
    pub fn finish_load(&mut self, id: &'static str, decoded: Vec<Arc<RenderImage>>) -> Vec<Arc<RenderImage>> {
        self.decoding = None;
        if self.desired != Some(id) {
            return decoded;
        }
        if decoded.len() == FRAME_COUNT {
            self.loaded_id = Some(id);
            self.failed = None;
            std::mem::replace(&mut self.frames, decoded)
        } else {
            self.failed = Some(id);
            let mut evicted = std::mem::take(&mut self.frames);
            self.loaded_id = None;
            evicted.extend(decoded);
            evicted
        }
    }

    /// Evicts all decoded full-size frames (e.g. when returning to track list or cassette).
    pub fn unload_frames(&mut self) -> Vec<Arc<RenderImage>> {
        self.loaded_id = None;
        self.desired = None;
        self.failed = None;
        std::mem::take(&mut self.frames)
    }

    /// Lazily decodes the small `96x89` Settings preview for `id`.
    /// Returns any evicted previous preview image so the caller can release it via `cx.drop_image`.
    pub fn ensure_preview(&mut self, id: &str) -> Option<Arc<RenderImage>> {
        let Some(canon) = character_id(id) else {
            self.preview_id = None;
            return self.preview.take();
        };
        if self.preview_id == Some(canon) && self.preview.is_some() {
            return None;
        }
        let evicted = self.preview.take();
        if let Some(bytes) = embedded_preview_bytes(canon) {
            if let Ok((w, h, bgra)) = decode_png_premultiplied_bgra(bytes) {
                self.preview = Some(bgra_to_render_image(w, h, bgra));
                self.preview_id = Some(canon);
                return evicted;
            }
        }
        self.preview_id = None;
        evicted
    }

    /// Builds the soft ground-shadow image once (kept for the lifetime of the view).
    pub fn ensure_ground_shadow(&mut self) {
        if self.ground_shadow.is_none() {
            let buf = ground_shadow_bgra(GROUND_SHADOW_W, GROUND_SHADOW_H);
            self.ground_shadow = Some(bgra_to_render_image(GROUND_SHADOW_W, GROUND_SHADOW_H, buf));
        }
    }

    /// The cached ground-shadow image, if built.
    pub fn ground_shadow_image(&self) -> Option<Arc<RenderImage>> {
        self.ground_shadow.clone()
    }

    /// Current Settings preview image, if loaded for a dancer.
    pub fn preview_image(&self) -> Option<Arc<RenderImage>> {
        self.preview.clone()
    }

    /// Advances the continuous frame phase by `dt * BASE_FPS * speed`.
    /// Holds the current frame when paused and resets to frame 0 when stopped.
    /// Returns true if the integer frame index changed.
    pub fn advance(&mut self, motion: Motion, now: Instant, speed: f32) -> bool {
        let before = self.frame_index();
        match motion {
            Motion::Playing => {
                if let Some(last) = self.last_tick {
                    let dt = now.saturating_duration_since(last).as_secs_f32();
                    let s = if speed.is_finite() { speed.clamp(0.2, 5.0) } else { 1.0 };
                    self.phase = (self.phase + dt * BASE_FPS * s).rem_euclid(FRAME_COUNT as f32);
                }
                self.last_tick = Some(now);
            }
            Motion::Paused => {
                self.last_tick = None;
            }
            Motion::Stopped => {
                self.last_tick = None;
                self.phase = 0.0;
            }
        }
        before != self.frame_index()
    }

    /// Current integer frame index in `0..30`.
    pub fn frame_index(&self) -> usize {
        (self.phase.floor() as usize) % FRAME_COUNT
    }

    /// Continuous phase in `0.0..30.0` (for tests/inspection).
    #[cfg(test)]
    pub fn phase(&self) -> f32 {
        self.phase
    }

    /// Currently loaded dancer ID, if any.
    #[cfg(test)]
    pub fn loaded_id(&self) -> Option<&'static str> {
        self.loaded_id
    }

    /// Current decoded frame `RenderImage`, if a dancer is loaded.
    pub fn current_image(&self) -> Option<Arc<RenderImage>> {
        if self.frames.is_empty() {
            return None;
        }
        Some(self.frames[self.frame_index().min(self.frames.len() - 1)].clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn registry_contains_cassette_and_all_nine_dancers_with_embedded_assets() {
        assert_eq!(
            ANIMATION_OPTIONS,
            &[
                AnimationOption { id: "cassette", name: "Cassette" },
                AnimationOption { id: "dancer", name: "Dancer" },
            ]
        );
        assert_eq!(DANCERS.len(), 9);
        assert!(!is_dancer("cassette"));
        assert!(embedded_preview_bytes("cassette").is_none());
        assert!(embedded_frame_bytes("cassette").is_none());

        let expected = [
            ("tyris_flare", "Tyris Flare"),
            ("anna_williams", "Anna Williams"),
            ("nina_williams", "Nina Williams"),
            ("julia_chang", "Julia Chang"),
            ("lara_croft", "Lara Croft"),
            ("christie_monteiro", "Christie Monteiro"),
            ("catalina", "Catalina"),
            ("katarina_alves", "Katarina Alves"),
            ("nina_bikini", "Nina Bikini"),
        ];
        for (id, name) in expected {
            assert_eq!(sanitize_animation(id), "dancer");
            assert_eq!(display_name(id), "Dancer");
            assert_eq!(character_name(id), name);
            assert!(is_dancer(id));
            let preview = embedded_preview_bytes(id).expect("preview embedded");
            assert!(preview.starts_with(b"\x89PNG"), "{id} preview must be PNG");
            let frames = embedded_frame_bytes(id).expect("frames embedded");
            assert_eq!(frames.len(), FRAME_COUNT);
            assert!(frames[0].starts_with(b"\x89PNG"), "{id} frame 0 must be PNG");
            assert!(frames[29].starts_with(b"\x89PNG"), "{id} frame 29 must be PNG");
        }
        assert_eq!(sanitize_animation("unknown_xyz"), "cassette");
    }

    #[test]
    fn sample_frames_and_previews_decode_to_expected_premultiplied_bgra() {
        for id in ["tyris_flare", "julia_chang", "nina_bikini"] {
            let preview_bytes = embedded_preview_bytes(id).unwrap();
            let (pw, ph, pbgra) = decode_png_premultiplied_bgra(preview_bytes).unwrap();
            assert_eq!((pw, ph), (PREVIEW_W, PREVIEW_H));
            assert_eq!(pbgra.len(), (pw * ph * 4) as usize);
            // Transparent corners stay zeroed in premultiplied BGRA.
            assert_eq!(&pbgra[0..4], &[0, 0, 0, 0]);

            let frames = embedded_frame_bytes(id).unwrap();
            let (fw, fh, fbgra) = decode_png_premultiplied_bgra(frames[0]).unwrap();
            assert_eq!((fw, fh), (FRAME_W, FRAME_H));
            assert_eq!(fbgra.len(), (fw * fh * 4) as usize);
            assert_eq!(&fbgra[0..4], &[0, 0, 0, 0]);
            // Premultiplied invariant: b, g, r <= a for every pixel.
            assert!(fbgra.chunks_exact(4).all(|p| p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3]));
            // Has opaque foreground pixels.
            assert!(fbgra.chunks_exact(4).any(|p| p[3] == 255));
        }
    }

    #[test]
    fn speed_scales_phase_and_pause_stop_behave_correctly() {
        let t0 = Instant::now();
        let mut w = DancerWidget::default();

        // First tick anchors last_tick without jumping.
        w.advance(Motion::Playing, t0, 1.0);
        assert_eq!(w.frame_index(), 0);

        // 1.0x speed for 400 ms -> 0.4 * 15 = 6.0 frames.
        w.advance(Motion::Playing, t0 + Duration::from_millis(400), 1.0);
        assert!((w.phase() - 6.0).abs() < 0.05, "phase={}", w.phase());
        assert_eq!(w.frame_index(), 6);

        // 0.5x speed for 400 ms -> +3.0 frames -> 9.0.
        w.advance(Motion::Playing, t0 + Duration::from_millis(800), 0.5);
        assert!((w.phase() - 9.0).abs() < 0.05, "phase={}", w.phase());
        assert_eq!(w.frame_index(), 9);

        // 1.5x speed for 400 ms -> +9.0 frames -> 18.0.
        w.advance(Motion::Playing, t0 + Duration::from_millis(1200), 1.5);
        assert!((w.phase() - 18.0).abs() < 0.05, "phase={}", w.phase());
        assert_eq!(w.frame_index(), 18);

        // Paused holds current frame even as time passes.
        w.advance(Motion::Paused, t0 + Duration::from_millis(2000), 1.5);
        assert_eq!(w.frame_index(), 18);
        w.advance(Motion::Paused, t0 + Duration::from_millis(3000), 1.5);
        assert_eq!(w.frame_index(), 18);

        // Stopped resets to frame 0.
        w.advance(Motion::Stopped, t0 + Duration::from_millis(3500), 1.0);
        assert_eq!(w.frame_index(), 0);
        assert_eq!(w.phase(), 0.0);
    }

    #[test]
    fn switching_dancers_evicts_previous_frames() {
        let mut w = DancerWidget::default();
        assert!(w.ensure_loaded("catalina").is_empty());
        assert_eq!(w.loaded_id(), Some("catalina"));
        assert!(w.current_image().is_some());

        // Switching to another dancer evicts all 30 previous frames.
        let evicted = w.ensure_loaded("lara_croft");
        assert_eq!(evicted.len(), FRAME_COUNT);
        assert_eq!(w.loaded_id(), Some("lara_croft"));

        // Switching back to cassette evicts all 30 frames and keeps RAM empty.
        let evicted2 = w.ensure_loaded("cassette");
        assert_eq!(evicted2.len(), FRAME_COUNT);
        assert_eq!(w.loaded_id(), None);
        assert!(w.current_image().is_none());
    }

    #[test]
    fn content_hash_picks_a_deterministic_dancer_and_reaches_all_nine() {
        let dir = std::env::temp_dir().join(format!("1by1-dancer-hash-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut seen = std::collections::HashSet::new();
        for i in 0..200 {
            let path = dir.join(format!("{i}.mp3"));
            let copy = dir.join(format!("copy-{i}.mp3"));
            let bytes = format!("dancer track content {i}");
            std::fs::write(&path, bytes.as_bytes()).unwrap();
            std::fs::write(&copy, bytes.as_bytes()).unwrap();
            let mut cassette = crate::ui::cassette::CassetteWidget::default();
            cassette.sync_track(Some(&path));
            let h = crate::ui::cassette::track_content_hash(&path);
            assert_eq!(cassette.current_content_hash(), Some(h));
            let picked = dancer_for_track(cassette.current_content_hash());
            assert_eq!(picked, dancer_for_hash(h));
            assert_eq!(picked, dancer_for_hash(crate::ui::cassette::track_content_hash(&copy)));
            seen.insert(picked);
            std::fs::remove_file(&path).unwrap();
            std::fs::remove_file(&copy).unwrap();
        }
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(seen.len(), 9);
        assert_eq!(dancer_for_track(None), "tyris_flare");

        // The dancer choice is independent of the cassette shell model.
        let mut pairs = std::collections::HashSet::new();
        for i in 0..1000 {
            let h = crate::ui::cassette::track_color_hash(&format!("track-{i}.mp3"));
            pairs.insert((crate::ui::cassette::model_for_hash(h).index(), dancer_for_hash(h)));
        }
        assert_eq!(pairs.len(), 8 * 9);
    }

    #[test]
    fn background_switching_keeps_one_previous_frame_and_discards_stale_results() {
        let mut w = DancerWidget::default();
        let fake = || {
            (0..FRAME_COUNT)
                .map(|_| bgra_to_render_image(1, 1, vec![0, 0, 0, 0]))
                .collect::<Vec<_>>()
        };
        let (evicted, req) = w.request_load("catalina");
        assert!(evicted.is_empty());
        assert_eq!(req, Some("catalina"));
        assert!(w.current_image().is_none());
        assert_eq!(w.request_load("catalina").1, None);
        assert!(w.finish_load("catalina", fake()).is_empty());
        assert_eq!(w.loaded_id(), Some("catalina"));
        let previous = w.current_image().unwrap();

        let (evicted, req) = w.request_load("lara_croft");
        assert_eq!(evicted.len(), FRAME_COUNT - 1);
        assert_eq!(req, Some("lara_croft"));
        assert_eq!(w.frames.len(), 1);
        assert!(Arc::ptr_eq(&previous, &w.current_image().unwrap()));

        // Rapid track changes do not start parallel decodes.
        assert_eq!(w.request_load("nina_bikini").1, None);
        assert_eq!(w.finish_load("lara_croft", fake()).len(), FRAME_COUNT);
        assert!(Arc::ptr_eq(&previous, &w.current_image().unwrap()));
        assert_eq!(w.request_load("nina_bikini").1, Some("nina_bikini"));
        assert_eq!(w.finish_load("nina_bikini", fake()).len(), 1);
        assert_eq!(w.loaded_id(), Some("nina_bikini"));
        assert_eq!(w.frames.len(), FRAME_COUNT);

        assert_eq!(w.request_load("catalina").1, Some("catalina"));
        assert_eq!(w.unload_frames().len(), 1);
        assert_eq!(w.finish_load("catalina", fake()).len(), FRAME_COUNT);
        assert!(w.current_image().is_none());
    }

    #[test]
    fn mini_list_and_taskbar_thumbnail_always_use_cassette() {
        for opt in ANIMATION_OPTIONS {
            assert!(!stage_uses_dancer(opt.id, RenderSurface::MiniList));
            assert!(!stage_uses_dancer(opt.id, RenderSurface::TaskbarThumbnail));
            assert_eq!(stage_uses_dancer(opt.id, RenderSurface::Expanded), opt.id != "cassette");
            assert_eq!(stage_uses_dancer(opt.id, RenderSurface::Floating), opt.id != "cassette");
        }
    }
}

#[cfg(test)]
mod dancer_layout_tests {
    use super::*;

    #[test]
    fn expanded_dancer_feet_and_shadow_stay_above_the_stage_bottom() {
        for (w, h) in [(800.0, 420.0), (420.0, 600.0), (300.0, 200.0), (160.0, 120.0)] {
            let l = dancer_stage_layout(w, h);
            assert!(l.dancer.w > 0.0 && l.dancer.h > 0.0);
            let ratio = l.dancer.w / l.dancer.h;
            assert!((ratio - FRAME_W as f32 / FRAME_H as f32).abs() < 0.01, "aspect preserved");
            assert!((l.feet_y() - (l.dancer.y + l.dancer.h * 512.0 / 532.0)).abs() < 0.01);
            let sc = l.shadow.y + l.shadow.h * 0.5;
            assert!(sc >= l.feet_y() - 0.01, "shadow centre at or below feet");
            assert!(sc - l.feet_y() < l.shadow.h * 0.5);
            assert!(l.shadow.y + l.shadow.h <= h + 0.01, "shadow inside stage ({w}x{h}): {l:?}");
            assert!(l.dancer.x >= -0.01 && l.dancer.x + l.dancer.w <= w + 0.01);
            let shadow_cx = l.shadow.x + l.shadow.w * 0.5;
            assert!((shadow_cx - (l.dancer.x + l.dancer.w * 0.5)).abs() < 0.01);
        }
        let z = dancer_stage_layout(0.0, 100.0);
        assert_eq!(z.dancer.w, 0.0);
    }

    #[test]
    fn floating_dancer_stands_above_seek_and_transport_is_under_seek() {
        let aspect = 1090.0 / 748.0;
        for win_w in [160.0f32, 320.0, 512.0, 1200.0] {
            let win_h = win_w / aspect;
            let l = floating_dancer_layout(win_w, win_h);
            let feet = l.dancer.y + l.dancer.h * FEET_FRAC;
            assert!(feet <= l.seek.y + 0.01, "feet above seek at width {win_w}: {l:?}");
            assert!(l.shadow.y + l.shadow.h <= l.seek.y + 0.01, "shadow above seek at width {win_w}: {l:?}");
            assert!(l.seek.y + l.seek.h <= l.transport.y + 0.01, "transport under seek at width {win_w}");
            assert!(l.transport.y + l.transport.h <= win_h + 0.01);
            // The empty top margin of the frame may extend above the stage (clipped by it).
            assert!(l.seek.x >= 0.0 && l.seek.x + l.seek.w <= win_w + 0.01);
            assert!(l.transport.x >= 0.0 && l.transport.x + l.transport.w <= win_w + 0.01);
            assert!(l.transport.h >= 10.0, "transport usable at width {win_w}");
        }
    }

    #[test]
    fn ground_shadow_is_soft_centred_and_transparent_at_edges() {
        let (w, h) = (GROUND_SHADOW_W, GROUND_SHADOW_H);
        let buf = ground_shadow_bgra(w, h);
        assert_eq!(buf.len(), (w * h * 4) as usize);
        let alpha = |x: u32, y: u32| buf[((y * w + x) * 4 + 3) as usize];
        let centre = alpha(w / 2, h / 2);
        assert!(centre > 80, "centre alpha {centre}");
        for (x, y) in [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1), (0, h / 2), (w / 2, 0)] {
            assert_eq!(alpha(x, y), 0, "edge ({x},{y}) transparent");
        }
        let mut prev = centre;
        for x in (w / 2)..w {
            let a = alpha(x, h / 2);
            assert!(a <= prev, "alpha rises at {x}");
            prev = a;
            let i = (((h / 2) * w + x) * 4) as usize;
            assert_eq!(&buf[i..i + 3], &[0, 0, 0]);
        }
    }

    #[test]
    fn floating_window_is_portrait_1_to_2_for_dancers_and_landscape_for_cassette() {
        assert_eq!(FLOATING_DANCER_ASPECT, 0.5);
        assert!(crate::ui::cassette::FLOATING_ASPECT > 1.0, "cassette floating window stays landscape");
        for win_w in [160.0f32, 240.0, 320.0] {
            let win_h = win_w / FLOATING_DANCER_ASPECT;
            assert!((win_h - 2.0 * win_w).abs() < 0.01);
            let l = floating_dancer_layout(win_w, win_h);
            let feet = l.dancer.y + l.dancer.h * FEET_FRAC;
            assert!(feet <= l.seek.y + 0.01, "feet above seek {l:?}");
            assert!(l.shadow.y + l.shadow.h <= l.seek.y + 0.01, "shadow above seek {l:?}");
            assert!(l.seek.y + l.seek.h <= l.transport.y + 0.01);
            assert!(l.transport.y + l.transport.h <= win_h + 0.01);
            assert!(l.transport.x >= 0.0 && l.transport.x + l.transport.w <= win_w + 0.01);
            assert!(l.seek.x >= 0.0 && l.seek.x + l.seek.w <= win_w + 0.01);
            assert!(l.transport.h >= 12.0, "transport usable at {win_w}");
            assert!(l.dancer.x >= -0.01 && l.dancer.x + l.dancer.w <= win_w + 0.01, "arms unclipped");
        }
        assert_eq!(crate::ui::cassette::FLOATING_MIN_W, 160);
    }

    #[test]
    fn dancers_are_taller_by_fitting_the_visible_figure() {
        // Expanded stage: wide area, height-limited.
        for (w, h) in [(900.0f32, 420.0f32), (700.0, 380.0)] {
            let l = dancer_stage_layout(w, h);
            let visible_top = l.dancer.y + l.dancer.h * VISIBLE_TOP_Y / FRAME_H as f32;
            let figure_h = l.feet_y() - visible_top;
            assert!(figure_h > h * 0.80, "figure fills most of the stage height: {figure_h} of {h}");
            assert!(visible_top >= -0.01, "visible top inside stage");
            assert!(l.shadow.y + l.shadow.h <= h + 0.01);
        }
        // Floating portrait window: figure clearly taller than the old full-frame fit.
        let win_w = 240.0f32;
        let l = floating_dancer_layout(win_w, win_w / FLOATING_DANCER_ASPECT);
        let figure_h = l.dancer.h * (FEET_Y - VISIBLE_TOP_Y) / FRAME_H as f32;
        let frame_w_limited_h = win_w / (FRAME_W as f32 / FRAME_H as f32);
        assert!((l.dancer.h - frame_w_limited_h).abs() < 0.5, "portrait dancer uses the full window width");
        assert!(figure_h > 150.0, "portrait dancer figure height {figure_h}");
    }
}

#[cfg(test)]
mod floating_resize_clearance_tests {
    use super::*;

    fn clear_of_rims(r: Rect, win_w: f32, win_h: f32, mx: f32, my: f32) -> bool {
        r.x >= mx && r.x + r.w <= win_w - mx && r.y >= my && r.y + r.h <= win_h - my
    }

    #[test]
    fn floating_dancer_controls_stay_clear_of_resize_rims() {
        for win_w in [160.0f32, 240.0, 320.0, 512.0, 1200.0] {
            let win_h = win_w / FLOATING_DANCER_ASPECT;
            let (mx, my) = crate::platform::floating_resize_margins(win_w as i32, win_h as i32, 1.0);
            let l = floating_dancer_layout(win_w, win_h);
            assert!(clear_of_rims(l.seek, win_w, win_h, mx as f32, my as f32), "seek in resize rim at {win_w}: {l:?} rim {mx},{my}");
            assert!(clear_of_rims(l.transport, win_w, win_h, mx as f32, my as f32), "transport in resize rim at {win_w}: {l:?} rim {mx},{my}");
            for r in [l.seek, l.transport] {
                let cx = (r.x + r.w * 0.5) as i32;
                let cy = (r.y + r.h * 0.5) as i32;
                assert!(
                    crate::platform::floating_controls_receive_clicks(cx, cy, win_w as i32, win_h as i32),
                    "dancer control click would start a window drag at {win_w}: {r:?}"
                );
            }
            // Points inside both controls hit-test as client area, never as a resize edge.
            for r in [l.seek, l.transport] {
                for (px, py) in [(r.x + 1.0, r.y + 1.0), (r.x + r.w - 1.0, r.y + r.h - 1.0), (r.x + r.w * 0.5, r.y + r.h * 0.5)] {
                    let hit = crate::platform::floating_resize_margins(win_w as i32, win_h as i32, 1.0);
                    assert!(px >= hit.0 as f32 && px <= win_w - hit.0 as f32 && py <= win_h - hit.1 as f32);
                }
            }
        }
    }

    #[test]
    fn floating_cassette_controls_stay_clear_of_resize_rims() {
        use crate::ui::cassette as cas;
        for win_w in [160.0f32, 240.0, 320.0, 512.0, 1200.0] {
            let win_h = win_w / cas::FLOATING_ASPECT;
            let (mx, my) = crate::platform::floating_resize_margins(win_w as i32, win_h as i32, 1.0);
            let fitted = cas::floating_cassette_rect(win_w, win_h);
            for rel in [cas::floating_seek_rect(fitted), cas::floating_transport_rect(fitted)] {
                let r = Rect { x: fitted.x + rel.x, y: fitted.y + rel.y, w: rel.w, h: rel.h };
                assert!(clear_of_rims(r, win_w, win_h, mx as f32, my as f32), "cassette control in resize rim at {win_w}: {r:?} rim {mx},{my}");
            }
        }
    }
}