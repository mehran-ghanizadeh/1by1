//! Seven additional pure-vector cassette shell models (plus model-specific tape/reel overlays).
//!
//! Every model reuses the Classic cassette's traced outer silhouette, bottom trapezoid, corner
//! screws, capstan/guide holes and reel centres, so the outer bounding box, aspect ratio, hub
//! geometry and bottom trapezoid are identical across all 8 models. Everything is rasterised
//! analytically (signed distances, one-pixel anti-aliasing) with no raster assets.

use smallvec::SmallVec;

use super::super::{
    CassetteModel, CassetteShellColor, LabelStyle, REEL_LEFT, REEL_RIGHT, WIN, spool_radii,
};
use super::*;

/// Overlay crop (source px) used by the non-Classic models: wide enough for the large tape
/// spools visible through the translucent shells and the giant gold open reels.
pub const WIDE_OVERLAY_SRC: (f32, f32, f32, f32) = (60.0, 176.0, 918.0, 450.0);

const GOLD: [f32; 3] = [214.0, 172.0, 78.0];
const GOLD_LIGHT: [f32; 3] = [246.0, 220.0, 140.0];
const GOLD_DARK: [f32; 3] = [150.0, 112.0, 40.0];
const IVORY: [f32; 3] = [244.0, 240.0, 226.0];
const CREAM: [f32; 3] = [240.0, 232.0, 206.0];

#[inline]
fn paint(cv: &mut Canvas, i: usize, c: [f32; 3], a: f32) {
    if a > 0.0 {
        cv.over(i, c, a.min(1.0));
    }
}

// ---------------------------------------------------------------- tiny bitmap text

fn glyph(ch: char) -> [u8; 7] {
    match ch {
        '0' => [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110],
        '1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        '2' => [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
        '5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
        '6' => [0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110],
        '7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
        '8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        '9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100],
        'A' => [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'C' => [0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110],
        'D' => [0b11110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11110],
        'E' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111],
        'H' => [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'I' => [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        'L' => [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111],
        'M' => [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001],
        'N' => [0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001],
        'O' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'P' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000],
        'R' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001],
        'S' => [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110],
        'T' => [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        '-' => [0b00000, 0b00000, 0b00000, 0b01110, 0b00000, 0b00000, 0b00000],
        _ => [0; 7],
    }
}

fn text_width(text: &str, s: f32) -> f32 {
    (text.chars().count() as f32 * 6.0 - 1.0) * s
}

/// Coverage of bitmap text whose top-left corner is (x0, y0); "s" = logical size of one font
/// pixel. "tilt" rotates the text around its centre by that many radians.
#[allow(clippy::too_many_arguments)]
#[allow(unreachable_code)]
fn text_cov(px: f32, py: f32, text: &str, x0: f32, y0: f32, s: f32, tilt: f32, aa: f32) -> f32 {
    // Decorative bitmap lettering is omitted: the 5x7 pixel glyphs looked blocky.
    let _ = (px, py, text, x0, y0, s, tilt, aa);
    return 0.0;
    let tw = text_width(text, s);
    let th = 7.0 * s;
    let (mut qx, mut qy) = (px, py);
    if tilt != 0.0 {
        let (cx, cy) = (x0 + tw * 0.5, y0 + th * 0.5);
        let (sn, cs) = tilt.sin_cos();
        let dx = px - cx;
        let dy = py - cy;
        qx = cx + dx * cs + dy * sn;
        qy = cy - dx * sn + dy * cs;
    }
    if qx < x0 - aa || qx > x0 + tw + aa || qy < y0 - aa || qy > y0 + th + aa {
        return 0.0;
    }
    let fx = (qx - x0) / s;
    let fy = (qy - y0) / s;
    let col = fx.floor();
    let row = fy.floor();
    if !(0.0..=6.0).contains(&row) || col < 0.0 {
        return 0.0;
    }
    let gi = (col / 6.0).floor() as usize;
    let gc = col - gi as f32 * 6.0;
    if gc >= 5.0 {
        return 0.0;
    }
    let Some(ch) = text.chars().nth(gi) else { return 0.0 };
    let bits = glyph(ch)[row as usize];
    if (bits >> (4 - gc as u32)) & 1 == 0 {
        return 0.0;
    }
    let ex = gc.min(5.0 - gc) * s;
    let ry = fy - row;
    let ey = ry.min(1.0 - ry) * s;
    let e = ex.min(ey);
    clamp01(0.5 + e / aa.max(0.01))
}

// ---------------------------------------------------------------- geometry helpers

/// Capsule / stadium / sausage spanning both reels: straight horizontal top and bottom,
/// joined by full semicircular ends centred on the two reel hubs.
#[inline]
fn capsule_sd(px: f32, py: f32) -> f32 {
    let cy = (REEL_LEFT.1 + REEL_RIGHT.1) * 0.5;
    let r = CAPSULE_R;
    let x0 = REEL_LEFT.0 - r;
    let x1 = REEL_RIGHT.0 + r;
    rrect_sd(px, py, (x0, cy - r, x1, cy + r), r)
}

/// Half-height of the sausage window. Large enough to wrap the reel hubs, short enough
/// that the metallic bezel stays mostly below the top label text and above the lower band.
const CAPSULE_R: f32 = 76.0;

#[inline]
fn rrect_sd_rot(px: f32, py: f32, cx: f32, cy: f32, hw: f32, hh: f32, ang: f32) -> f32 {
    let (sn, cs) = ang.sin_cos();
    let dx = px - cx;
    let dy = py - cy;
    let rx = dx * cs + dy * sn;
    let ry = -dx * sn + dy * cs;
    rrect_sd(rx, ry, (-hw, -hh, hw, hh), 2.0)
}

struct Rows {
    xs: SmallVec<[f32; 8]>,
    near: SmallVec<[usize; 32]>,
}

impl Rows {
    fn new() -> Self {
        Self { xs: SmallVec::new(), near: SmallVec::new() }
    }
}

/// Signed distance of the model's central tape window opening.
fn window_sd(px: f32, py: f32, model: CassetteModel) -> f32 {
    match model {
        CassetteModel::SvemaVintage => rrect_sd(px, py, (392.0, 236.0, 586.0, 338.0), 6.0),
        CassetteModel::MetalSunburst => rrect_sd(px, py, (384.0, 240.0, 594.0, 334.0), 10.0),
        CassetteModel::OvalWindow => capsule_sd(px, py),
        _ => rrect_sd(px, py, WIN, super::super::WIN_RADIUS),
    }
}

// ---------------------------------------------------------------- static shell

pub fn render_model_shell(w: u32, h: u32, hue: Option<LabelStyle>, shell: CassetteShellColor, model: CassetteModel) -> Canvas {
    if w <= 360 {
        let sw = (w * 2).min(978);
        let sh = (h * 2).min(636);
        let raw = render_model_raw(sw, sh, hue, shell, model, 1.15);
        let mut cv = downsample_area(&raw, w, h);
        let sigma = if w <= 180 { 0.60 } else { 0.50 };
        gaussian_soften_premul(&mut cv, sigma);
        punch_model(&mut cv, &Map::new(w, h, 1.25), model);
        cv
    } else {
        let mut cv = render_model_raw(w, h, hue, shell, model, 1.35);
        punch_model(&mut cv, &Map::new(w, h, 1.0), model);
        cv
    }
}

/// Clears the tape window (model-shaped) and both reel disks so the interiors stay hollow.
fn punch_model(cv: &mut Canvas, m: &Map, model: CassetteModel) {
    let (w, h) = (cv.w, cv.h);
    for y in 0..h {
        let py = (y as f32 + 0.5) * m.sy;
        if py < 150.0 || py > 420.0 {
            continue;
        }
        for x in 0..w {
            let px = (x as f32 + 0.5) * m.sx;
            if px < 60.0 || px > 920.0 {
                continue;
            }
            let i = (y * w + x) as usize;
            let mut keep = 1.0f32;
            // GoldReel has no central window: the smoky interior behind both reels is continuous.
            if model != CassetteModel::GoldReel {
                keep *= 1.0 - m.cov(window_sd(px, py, model));
            }
            for (cx, cy) in [REEL_LEFT, REEL_RIGHT] {
                keep *= 1.0 - m.cov(circle_sd(px, py, cx, cy, super::super::REEL_DISK_R));
            }
            if keep < 1.0 {
                let p = &mut cv.px[i];
                p[3] *= keep;
                if p[3] <= 0.0005 {
                    *p = [0.0; 4];
                }
            }
        }
    }
}

struct Px {
    px: f32,
    py: f32,
    i: usize,
    cov_fill: f32,
    sd_outer: f32,
    sd_label: f32,
    sd_trap: f32,
    bevel_d: f32,
}

fn render_model_raw(
    w: u32,
    h: u32,
    hue: Option<LabelStyle>,
    shell: CassetteShellColor,
    model: CassetteModel,
    aa_scale: f32,
) -> Canvas {
    let mut cv = Canvas::new(w, h);
    let m = Map::new(w, h, aa_scale);
    let paths = traced_paths();
    let base = shell_base(shell);

    let outer_margin = SHELL_BORDER * 0.5 + m.aa + 1.0;
    let label_margin = LABEL_BORDER * 0.5 + m.aa + 1.0;
    let trap_margin = TRAP_BORDER * 0.5 + m.aa + 1.0;
    let bevel_margin = 3.0 + m.aa + 1.0;

    let mut ro = Rows::new();
    let mut rl = Rows::new();
    let mut rt = Rows::new();
    let mut rb = Rows::new();

    for y in 0..h {
        let py = (y as f32 + 0.5) * m.sy;
        paths.outer.row_prep(py, outer_margin, &mut ro.xs, &mut ro.near);
        if ro.xs.is_empty() && ro.near.is_empty() {
            continue;
        }
        let in_label = (56.0..=444.0).contains(&py);
        if in_label {
            paths.label.row_prep(py, label_margin, &mut rl.xs, &mut rl.near);
        }
        let in_trap = (440.0..=635.0).contains(&py);
        if in_trap {
            paths.trapezoid.row_prep(py, trap_margin, &mut rt.xs, &mut rt.near);
        }
        let mut rhi = Rows::new();
        let trap_hi_margin = 4.75 + m.aa + 1.0;
        if in_trap {
            paths.trap_highlight.row_prep(py, trap_hi_margin, &mut rhi.xs, &mut rhi.near);
        }
        let in_bevel = py <= 595.0;
        if in_bevel {
            paths.top_bevel.row_prep(py, bevel_margin, &mut rb.xs, &mut rb.near);
        }

        for x in 0..w {
            let px = (x as f32 + 0.5) * m.sx;
            let i = (y * w + x) as usize;
            let sd_outer = paths.outer.sd_at(px, py, outer_margin, &ro.xs, &ro.near);
            let cov_fill = m.cov(sd_outer);
            let cov_stroke = m.cov(sd_outer.abs() - SHELL_BORDER * 0.5);
            if cov_fill <= 0.0 && cov_stroke <= 0.0 {
                continue;
            }
            let sd_label = if in_label && (58.0..=922.0).contains(&px) {
                paths.label.sd_at(px, py, label_margin, &rl.xs, &rl.near)
            } else {
                1e6
            };
            let sd_trap = if in_trap && (150.0..=858.0).contains(&px) {
                paths.trapezoid.sd_at(px, py, trap_margin, &rt.xs, &rt.near)
            } else {
                1e6
            };
            let bevel_d = if in_bevel && !rb.near.is_empty() && (py <= 54.0 || px <= 46.0) {
                paths.top_bevel.unsigned_d_at(px, py, bevel_margin, &rb.near)
            } else {
                1e6
            };
            let p = Px { px, py, i, cov_fill, sd_outer, sd_label, sd_trap, bevel_d };
            if cov_fill > 0.0 {
                match model {
                    CassetteModel::ClearSmoke => clear_smoke(&mut cv, &m, &p, base, hue),
                    CassetteModel::GoldReel => gold_reel(&mut cv, &m, &p, base, hue),
                    CassetteModel::SvemaVintage => svema(&mut cv, &m, &p, base, hue),
                    CassetteModel::TricolorC60 => tricolor(&mut cv, &m, &p, base, hue),
                    CassetteModel::ChromeChevron => chrome(&mut cv, &m, &p, base, hue),
                    CassetteModel::OvalWindow => oval(&mut cv, &m, &p, base, hue),
                    CassetteModel::MetalSunburst => metal(&mut cv, &m, &p, base, hue),
                    CassetteModel::Classic => {}
                }
                shared_hardware(&mut cv, &m, &p, model, base);
                // Same inner top & left trapezoid catchlight as Classic, so the bottom trapezoid reads as raised.
                if p.sd_trap < 0.0 && !rhi.near.is_empty() {
                    let cov_tr = m.cov(p.sd_trap) * cov_fill;
                    let d_hi = paths.trap_highlight.unsigned_d_at(px, py, trap_hi_margin, &rhi.near);
                    let c_hi = m.cov(d_hi - 4.75) * cov_tr;
                    if c_hi > 0.0 {
                        let hi = match model {
                            CassetteModel::TricolorC60 => [236.0, 230.0, 214.0],
                            CassetteModel::ChromeChevron => tint(base, 0.36),
                            _ => tint(base, 0.36),
                        };
                        paint(&mut cv, i, hi, c_hi * (148.0 / 255.0));
                    }
                }

            }
            // Same 3D molded rim as Classic: palette-matched dark outer stroke,
            // inner top-left specular highlight, and a darker bottom-right bevel step.
            if cov_fill > 0.0 && p.bevel_d < 1e5 {
                let c = m.cov(p.bevel_d - 3.0) * cov_fill;
                if c > 0.0 {
                    let hi = if model == CassetteModel::TricolorC60 {
                        [236.0, 230.0, 214.0]
                    } else {
                        tint(base, 0.22)
                    };
                    paint(&mut cv, i, hi, c * (224.0 / 255.0));
                }
            }
            if cov_fill > 0.0 && (px >= LW - 46.0 || py >= LH - 42.0) {
                let inset = (sd_outer + 16.0).abs();
                let c = m.cov(inset - 2.2) * cov_fill;
                if c > 0.0 {
                    let sh = if model == CassetteModel::TricolorC60 {
                        [92.0, 82.0, 68.0]
                    } else {
                        shade(base, 0.28)
                    };
                    paint(&mut cv, i, sh, c * 0.55);
                }
            }
            if cov_stroke > 0.0 {
                let border = if model == CassetteModel::TricolorC60 {
                    [78.0, 70.0, 58.0]
                } else {
                    shade(base, 0.42)
                };
                paint(&mut cv, i, border, cov_stroke);
            }
        }
    }
    cv
}

fn shared_hardware(cv: &mut Canvas, m: &Map, p: &Px, model: CassetteModel, base: [f32; 3]) {
    let (px, py, i) = (p.px, p.py, p.i);
    let light_shell = matches!(model, CassetteModel::TricolorC60);
    let border = if light_shell {
        [110.0, 106.0, 96.0]
    } else {
        let b = shade(base, 0.30);
        [b[0].min(40.0), b[1].min(40.0), b[2].min(40.0)]
    };
    if p.sd_trap < 1e5 {
        let cov_tr = m.cov(p.sd_trap) * p.cov_fill;
        // Same 13 moulded trapezoid ribs as Classic, kept subtle.
        if cov_tr > 0.0 && (463.0..=626.0).contains(&py) {
            let k = ((py - 467.0) / 12.6).round();
            if (0.0..=12.0).contains(&k) {
                let ry = 467.0 + k * 12.6;
                let g = m.cov((ry - 2.6 - py).max(py - (ry + 2.8)));
                if g > 0.0 {
                    let rib = if light_shell { [0.0, 0.0, 0.0] } else { [255.0, 255.0, 255.0] };
                    paint(cv, i, rib, g * cov_tr * 0.10);
                }
            }
        }
        let st = m.cov(p.sd_trap.abs() - TRAP_BORDER * 0.5) * p.cov_fill;
        if st > 0.0 {
            let col = match model {
                CassetteModel::MetalSunburst => [70.0, 60.0, 34.0],
                _ => border,
            };
            paint(cv, i, col, st);
        }
        if (520.0..=608.0).contains(&py) {
            let fill = if light_shell { [150.0, 146.0, 136.0] } else { [18.0, 18.0, 22.0] };
            for (hx, hy) in CAPSTAN_HOLES {
                draw_hole(cv, i, m, px, py, hx, hy, CAPSTAN_R, CAPSTAN_BORDER, fill, border, p.cov_fill);
            }
            for (hx, hy) in GUIDE_HOLES {
                draw_hole(cv, i, m, px, py, hx, hy, GUIDE_R, GUIDE_BORDER, fill, border, p.cov_fill);
            }
        }
    }
    if py <= 82.0 || py >= 540.0 {
        for (sx, sy) in SCREWS {
            if matches!(model, CassetteModel::ClearSmoke | CassetteModel::GoldReel) {
                let d = (px - sx).hypot(py - sy);
                let boss = m.cov((d - 24.0).abs() - 1.6) * p.cov_fill;
                paint(cv, i, [170.0, 174.0, 182.0], boss * 0.55);
            }
            draw_screw(cv, i, m, px, py, sx, sy, border, p.cov_fill);
        }
    }
}

#[inline]
fn label_cov(m: &Map, p: &Px) -> f32 {
    if p.sd_label < 1e5 { m.cov(p.sd_label) * p.cov_fill } else { 0.0 }
}

/// Coverage of a horizontal band.
#[inline]
fn band(m: &Map, py: f32, y0: f32, y1: f32) -> f32 {
    m.cov((y0 - py).max(py - y1))
}

fn label_border(cv: &mut Canvas, m: &Map, p: &Px, col: [f32; 3], width: f32) {
    if p.sd_label < 1e5 {
        let c = m.cov(p.sd_label.abs() - width * 0.5) * p.cov_fill;
        paint(cv, p.i, col, c);
    }
}


/// Subtle label-hue wash that keeps a light writing strip light enough for dark ink.
fn label_wash(light: [f32; 3], hue: Option<LabelStyle>, amount: f32) -> [f32; 3] {
    match hue {
        None => light,
        Some(l) => mix3(light, hsv(l.hue, 0.40, 0.97), amount),
    }
}

// ---------------------------------------------------------------- 1. ClearSmoke (TDK D-60)

fn clear_smoke(cv: &mut Canvas, m: &Map, p: &Px, base: [f32; 3], hue: Option<LabelStyle>) {
    let (px, py, i) = (p.px, p.py, p.i);
    // Smoky translucent polycarbonate, strongly tinted by the track's shell colour.
    let smoke = mix3(shade(base, 0.78), tint(base, 0.10), 0.22);
    let grad = mix3(tint(smoke, 0.10), shade(smoke, 0.75), clamp01(py / LH));
    paint(cv, i, grad, p.cov_fill * 0.74);

    // Subtle inner structural ribs.
    let mut rib = 0.0f32;
    for rx in [118.0f32, 150.0, 828.0, 860.0] {
        rib = f32::max(rib, m.cov((px - rx).abs() - 1.4));
    }
    for ry in [446.0f32, 470.0, 494.0] {
        if !(170.0..=808.0).contains(&px) {
            rib = f32::max(rib, m.cov((py - ry).abs() - 1.2) * 0.8);
        }
    }
    paint(cv, i, [200.0, 202.0, 210.0], rib * p.cov_fill * 0.16);

    // Crisp specular bevels along the top/left and bottom inner edges.
    if p.bevel_d < 1e5 {
        let c = m.cov(p.bevel_d - 3.0) * p.cov_fill;
        paint(cv, i, [62.0, 66.0, 74.0], c * 0.28);
    }
    if py > 560.0 {
        let c = m.cov((p.sd_outer + 16.0).abs() - 1.8) * p.cov_fill;
        paint(cv, i, [220.0, 224.0, 232.0], c * 0.35);
    }

    let lc = label_cov(m, p);
    if lc > 0.0 {
        // Light top label strip for the track text (near-opaque so dark ink stays crisp).
        let strip = band(m, py, 0.0, 196.0);
        if strip > 0.0 {
            let col = label_wash(mix3([236.0, 234.0, 226.0], tint(base, 0.55), 0.10), hue, 0.16);
            paint(cv, i, col, lc * strip * 0.95);
        }
        // Gold accent markings on the lower label band: D-60, NORMAL POSITION, circled A.
        let gold_t = mix3(GOLD, GOLD_LIGHT, 0.25);
        let s = 4.2;
        let t = text_cov(px, py, "D-60", 104.0, 392.0 - 3.5 * s, s, 0.0, m.aa);
        paint(cv, i, gold_t, t * lc);
        let s2 = 2.3;
        let txt = "NORMAL POSITION";
        let t2 = text_cov(px, py, txt, 489.0 - text_width(txt, s2) * 0.5, 392.0 - 3.5 * s2, s2, 0.0, m.aa);
        paint(cv, i, gold_t, t2 * lc * 0.95);
        let d = (px - 872.0).hypot(py - 392.0);
        let ring = m.cov((d - 17.0).abs() - 1.8) * lc;
        paint(cv, i, gold_t, ring);
        let a = text_cov(px, py, "A", 872.0 - 2.5 * 3.4, 392.0 - 3.5 * 3.4, 3.4, 0.0, m.aa);
        paint(cv, i, gold_t, a * lc);
    }
    label_border(cv, m, p, [36.0, 38.0, 44.0], 3.0);
}

// ---------------------------------------------------------------- 2. GoldReel (Studio 52)

fn gold_reel(cv: &mut Canvas, m: &Map, p: &Px, base: [f32; 3], hue: Option<LabelStyle>) {
    let (py, i) = (p.py, p.i);
    let smoke = mix3(shade(base, 0.70), tint(base, 0.06), 0.28);
    let grad = mix3(tint(smoke, 0.08), shade(smoke, 0.72), clamp01(py / LH));
    paint(cv, i, grad, p.cov_fill * 0.76);
    if p.bevel_d < 1e5 {
        let c = m.cov(p.bevel_d - 3.0) * p.cov_fill;
        paint(cv, i, [62.0, 66.0, 74.0], c * 0.35);
    }
    let lc = label_cov(m, p);
    if lc > 0.0 {
        // Slim ivory top label strip.
        let strip = band(m, py, 0.0, 194.0);
        paint(cv, i, label_wash(IVORY, hue, 0.16), lc * strip);
    }
    label_border(cv, m, p, [36.0, 38.0, 44.0], 3.0);
    // Gold square "A" badge at the right end of the top strip (the left side may hold cover art).
    let sq = rrect_sd(p.px, py, (838.0, 94.0, 890.0, 146.0), 5.0);
    paint(cv, i, GOLD, m.cov(sq) * p.cov_fill);
    paint(cv, i, GOLD_DARK, m.cov(sq.abs() - 1.5) * p.cov_fill);
    // Crisp vector diamond, not a blank square and not a pixel glyph.
    let dx = (p.px - 864.0).abs();
    let dy = (py - 120.0).abs();
    let diamond = (dx + dy) - 13.0;
    paint(cv, i, [72.0, 48.0, 16.0], m.cov(diamond) * p.cov_fill);
    paint(cv, i, GOLD_LIGHT, m.cov(diamond.abs() - 1.4) * p.cov_fill);
}

// ---------------------------------------------------------------- 3. SvemaVintage

fn svema(cv: &mut Canvas, m: &Map, p: &Px, base: [f32; 3], hue: Option<LabelStyle>) {
    let (px, py, i) = (p.px, p.py, p.i);
    let body = mix3(shade(base, 0.72), base, 0.42);
    paint(cv, i, mix3(tint(body, 0.05), shade(body, 0.8), clamp01(py / LH)), p.cov_fill);
    // Moulded cross-grid texture along the outer frame border (outside the label).
    let lc_any = if p.sd_label < 1e5 { m.cov(p.sd_label - 4.0) } else { 0.0 };
    let frame = p.cov_fill * (1.0 - lc_any);
    if frame > 0.0 {
        let gx = ((px / 9.0).fract() - 0.5).abs() * 9.0;
        let gy = ((py / 9.0).fract() - 0.5).abs() * 9.0;
        let line = m.cov(gx - 1.0).max(m.cov(gy - 1.0));
        paint(cv, i, [0.0, 0.0, 0.0], line * frame * 0.28);
    }
    let lc = label_cov(m, p);
    if lc > 0.0 {
        // Terracotta upper band (hue-shifted toward the track label colour), cream lower band.
        let terra = match hue {
            None => [176.0, 78.0, 50.0],
            Some(l) => mix3([176.0, 78.0, 50.0], hsv(l.hue, 0.70, 0.76), 0.82),
        };
        paint(cv, i, CREAM, lc * band(m, py, 214.0, 640.0));
        paint(cv, i, terra, lc * band(m, py, 0.0, 214.0));
        // Cream writing panel behind the track title / artist lines (dark ink stays readable).
        let panel = m.cov(rrect_sd(px, py, (150.0, 80.0, 828.0, 186.0), 6.0)) * lc;
        paint(cv, i, CREAM, panel);
        for (y0, y1) in [(216.0f32, 221.0f32), (226.0, 229.0)] {
            paint(cv, i, [250.0, 248.0, 240.0], band(m, py, y0, y1) * lc);
        }
        // Scale ticks "100  50  0" under the narrow window.
        let s = 2.0;
        for (txt, cx) in [("100", 404.0f32), ("50", 489.0), ("0", 574.0)] {
            let t = text_cov(px, py, txt, cx - text_width(txt, s) * 0.5, 352.0, s, 0.0, m.aa);
            paint(cv, i, [60.0, 50.0, 44.0], t * lc);
        }
        for tx in [404.0f32, 446.0, 489.0, 532.0, 574.0] {
            let tick = m.cov(rrect_sd(px, py, (tx - 1.0, 342.0, tx + 1.0, 349.0), 0.5)) * lc;
            paint(cv, i, [60.0, 50.0, 44.0], tick);
        }
        // Circled side "1" badge on the right.
        let d = (px - 856.0).hypot(py - 330.0);
        paint(cv, i, [50.0, 70.0, 150.0], m.cov((d - 20.0).abs() - 2.0) * lc);
        let one = text_cov(px, py, "1", 856.0 - 2.5 * 4.0, 330.0 - 3.5 * 4.0, 4.0, 0.0, m.aa);
        paint(cv, i, [50.0, 70.0, 150.0], one * lc);
        // Tilted white corner date sticker.
        let st = rrect_sd_rot(px, py, 846.0, 404.0, 34.0, 13.0, -0.14);
        paint(cv, i, [252.0, 250.0, 244.0], m.cov(st) * lc);
        paint(cv, i, [170.0, 160.0, 140.0], m.cov(st.abs() - 1.0) * lc);
        let yr = text_cov(px, py, "1987", 846.0 - text_width("1987", 2.4) * 0.5, 404.0 - 3.5 * 2.4, 2.4, -0.14, m.aa);
        paint(cv, i, [60.0, 50.0, 44.0], yr * lc);
    }
    label_border(cv, m, p, [20.0, 20.0, 22.0], 4.0);
    // Dark rim around the narrow window.
    let wd = window_sd(px, py, CassetteModel::SvemaVintage);
    paint(cv, i, [16.0, 16.0, 18.0], m.cov((wd - 5.0).abs() - 4.0) * p.cov_fill);
}

// ---------------------------------------------------------------- 4. TricolorC60

fn tricolor(cv: &mut Canvas, m: &Map, p: &Px, base: [f32; 3], hue: Option<LabelStyle>) {
    let (px, py, i) = (p.px, p.py, p.i);
    let lum = 0.2126 * base[0] + 0.7152 * base[1] + 0.0722 * base[2];
    let body = if lum > 175.0 {
        mix3([214.0, 210.0, 198.0], base, 0.62)
    } else {
        mix3(tint(base, 0.34), base, 0.28)
    };
    paint(cv, i, mix3(tint(body, 0.06), shade(body, 0.9), clamp01(py / LH)), p.cov_fill);
    if p.bevel_d < 1e5 {
        let c = m.cov(p.bevel_d - 3.0) * p.cov_fill;
        paint(cv, i, [255.0, 255.0, 255.0], c * 0.6);
    }
    let lc = label_cov(m, p);
    if lc > 0.0 {
        paint(cv, i, [246.0, 243.0, 232.0], lc);
        // Tricolor accent band across the label just below the text lines.
        let (yellow, red) = match hue {
            None => ([240.0, 200.0, 40.0], [196.0, 36.0, 44.0]),
            Some(l) => (
                mix3([240.0, 200.0, 40.0], hsv(l.hue, 0.78, 0.94), 0.74),
                mix3([196.0, 36.0, 44.0], hsv(l.hue + 28.0, 0.80, 0.76), 0.74),
            ),
        };
        paint(cv, i, yellow, band(m, py, 190.0, 199.0) * lc);
        paint(cv, i, red, band(m, py, 199.0, 208.0) * lc);
        paint(cv, i, [252.0, 252.0, 250.0], band(m, py, 208.0, 215.0) * lc);
        paint(cv, i, [90.0, 86.0, 80.0], band(m, py, 215.0, 216.5) * lc * 0.6);
        // Thick rings around both reel openings, same accent as the upper stripe under the label.
        // Inner edge sits just outside the punched reel disk (r ~ 52), outer edge stays clear of the centre window.
        for (cx, cy) in [REEL_LEFT, REEL_RIGHT] {
            let d = (px - cx).hypot(py - cy);
            let ring = m.cov((d - 60.5).abs() - 6.0) * lc;
            if ring > 0.0 {
                paint(cv, i, yellow, ring);
            }
        }
        // Concentric red-ring target square badge, lower-left of the label.
        let sq = rrect_sd(px, py, (92.0, 372.0, 146.0, 424.0), 3.0);
        paint(cv, i, [250.0, 248.0, 240.0], m.cov(sq) * lc);
        paint(cv, i, red, m.cov(sq.abs() - 2.0) * lc);
        let d = (px - 119.0).hypot(py - 398.0);
        paint(cv, i, red, m.cov((d - 19.0).abs() - 2.6) * lc);
        paint(cv, i, red, m.cov((d - 11.0).abs() - 2.2) * lc);
        paint(cv, i, red, m.cov(d - 4.5) * lc);
        // Bold C60 at lower right.
        let s = 6.0;
        let t = text_cov(px, py, "C60", 880.0 - text_width("C60", s), 398.0 - 3.5 * s, s, 0.0, m.aa);
        paint(cv, i, [34.0, 32.0, 30.0], t * lc);
    }
    label_border(cv, m, p, [120.0, 116.0, 106.0], 3.5);
}

// ---------------------------------------------------------------- 5. ChromeChevron

fn chrome(cv: &mut Canvas, m: &Map, p: &Px, base: [f32; 3], hue: Option<LabelStyle>) {
    let (px, py, i) = (p.px, p.py, p.i);
    // Anodized metallic body in the track's shell colour, with a vertical metallic sheen.
    let body = mix3(shade(base, 0.58), tint(base, 0.10), 0.18);
    let t = clamp01(py / LH);
    let sheen = 0.92 + 0.28 * (1.0 - ((t - 0.22) / 0.28).abs()).max(0.0);
    paint(cv, i, shade(mix3(tint(body, 0.08), shade(body, 0.62), t), sheen), p.cov_fill);
    let grain = ((py * 1.15).sin() * 0.5 + 0.5) * 0.045;
    paint(cv, i, [220.0, 224.0, 232.0], grain * p.cov_fill);

    // Slim light top label strip only, above the reels. Middle stays dark gunmetal.
    let lc = label_cov(m, p);
    if lc > 0.0 {
        let strip = band(m, py, 64.0, 186.0);
        paint(cv, i, label_wash([236.0, 234.0, 226.0], hue, 0.16), lc * strip);
        let edge = m.cov((py - 186.0).abs() - 1.6) * lc;
        paint(cv, i, GOLD, edge * 0.85);
    }

    // Recessed dark central window between the reels.
    let wd = rrect_sd(px, py, (372.0, 238.0, 606.0, 336.0), 8.0);
    let win = m.cov(wd) * p.cov_fill;
    if win > 0.0 {
        paint(cv, i, [16.0, 17.0, 20.0], win * 0.92);
    }
    let rim = m.cov(wd.abs() - 2.4) * p.cov_fill;
    paint(cv, i, [78.0, 80.0, 88.0], rim * 0.9);

    // Thick brushed-gold rings around both reels, on the dark gunmetal.
    for (cx, cy) in [REEL_LEFT, REEL_RIGHT] {
        let d = (px - cx).hypot(py - cy);
        let ring = m.cov((d - 68.0).abs() - 6.5) * p.cov_fill;
        if ring > 0.0 {
            let ang = (py - cy).atan2(px - cx);
            let brush = 0.5 + 0.5 * ((ang * 2.0).sin() * 0.65 + (d * 0.4).sin() * 0.35);
            let g = mix3(GOLD_DARK, GOLD_LIGHT, 0.28 + 0.62 * brush);
            paint(cv, i, g, ring);
        }
        let inner = m.cov((d - 60.0).abs() - 1.1) * p.cov_fill;
        paint(cv, i, GOLD_DARK, inner * 0.7);
    }

    // Recessed molded groove under the reels: dark shadow lip, then a lighter catchlight,
    // both from the shell border / bevel palette so it reads as a concave channel.
    if px > 116.0 && px < 862.0 && py > 400.0 && py < 414.0 {
        let end = m.cov(1.2 - (px - 118.0).min(860.0 - px));
        if end > 0.0 {
            let dark = m.cov((py - 405.4).abs() - 1.15) * p.cov_fill * end;
            if dark > 0.0 {
                paint(cv, i, shade(base, 0.42), dark);
            }
            let light = m.cov((py - 407.8).abs() - 1.00) * p.cov_fill * end;
            if light > 0.0 {
                paint(cv, i, tint(base, 0.22), light);
            }
        }
    }
}
// ---------------------------------------------------------------- 6. OvalWindow

fn oval(cv: &mut Canvas, m: &Map, p: &Px, base: [f32; 3], hue: Option<LabelStyle>) {
    let (px, py, i) = (p.px, p.py, p.i);
    let body = mix3(shade(base, 0.66), tint(base, 0.14), 0.24);
    paint(cv, i, mix3(tint(body, 0.08), shade(body, 0.78), clamp01(py / LH)), p.cov_fill);
    if p.bevel_d < 1e5 {
        let c = m.cov(p.bevel_d - 3.0) * p.cov_fill;
        paint(cv, i, [220.0, 226.0, 234.0], c * 0.35);
    }
    let lc = label_cov(m, p);
    if lc > 0.0 {
        paint(cv, i, mix3([40.0, 46.0, 56.0], body, 0.5), lc);
        // Crisp white top label strip.
        paint(cv, i, label_wash([248.0, 248.0, 246.0], hue, 0.16), lc * band(m, py, 0.0, 196.0));
        // Light lower band so the dark taskbar progress bar (y ~ 402) stays readable.
        paint(cv, i, [222.0, 224.0, 226.0], lc * band(m, py, 376.0, 640.0));
    }
    label_border(cv, m, p, [16.0, 18.0, 22.0], 3.5);

    // Silver metallic almond window frame spanning both reels.
    let ld = capsule_sd(px, py);
    if ld > -2.0 && ld < 26.0 {
        let t = clamp01((ld + 2.0) / 26.0);
        let silver = grad_stops(
            t,
            &[
                (0.0, [120.0, 124.0, 130.0]),
                (0.25, [226.0, 230.0, 234.0]),
                (0.55, [176.0, 180.0, 186.0]),
                (0.8, [236.0, 238.0, 242.0]),
                (1.0, [140.0, 144.0, 150.0]),
            ],
        );
        let cov = m.cov(ld - 24.0) * m.cov(-ld - 1.0) * p.cov_fill;
        paint(cv, i, silver, cov);
    }
    // Dark inner recessed rim.
    paint(cv, i, [22.0, 24.0, 28.0], m.cov((ld - 1.0).abs() - 2.2) * p.cov_fill);
    // Central tape gauge ticks.
    if (470.0..=508.0).contains(&px) && (344.0..=362.0).contains(&py) {
        let k = ((px - 472.0) / 6.0).round();
        let tx = 472.0 + k * 6.0;
        let tall = (k as i32) % 3 == 0;
        let y0 = if tall { 346.0 } else { 350.0 };
        let tick = m.cov(rrect_sd(px, py, (tx - 0.9, y0, tx + 0.9, 358.0), 0.4));
        paint(cv, i, [230.0, 232.0, 236.0], tick * p.cov_fill * 0.9);
    }
}

// ---------------------------------------------------------------- 7. MetalSunburst

fn metal(cv: &mut Canvas, m: &Map, p: &Px, base: [f32; 3], hue: Option<LabelStyle>) {
    let (px, py, i) = (p.px, p.py, p.i);
    let body = mix3([12.0, 12.0, 14.0], shade(base, 0.58), 0.62);
    let ray = mix3(GOLD, tint(base, 0.28), 0.32);
    let ray = match hue {
        None => ray,
        Some(l) => mix3(ray, hsv(l.hue, 0.55, 0.78), 0.18),
    };
    paint(cv, i, body, p.cov_fill);
    // Fine gold radial sunburst lines around both reels.
    for (cx, cy) in [REEL_LEFT, REEL_RIGHT] {
        let dx = px - cx;
        let dy = py - cy;
        let d = dx.hypot(dy);
        if d > 64.0 && d < 150.0 {
            let ang = dy.atan2(dx);
            let n = 48.0;
            let f = ((ang * n / std::f32::consts::TAU).fract() - 0.5).abs();
            let arc = f * std::f32::consts::TAU / n * d;
            let line = m.cov(arc - 0.9);
            let fade = clamp01((150.0 - d) / 50.0) * clamp01((d - 64.0) / 8.0);
            paint(cv, i, ray, line * fade * p.cov_fill * 0.55);
        }
    }
    // Gold "90" corner mark.
    let t = text_cov(px, py, "90", 884.0, 34.0, 3.2, 0.0, m.aa);
    paint(cv, i, GOLD_LIGHT, t * p.cov_fill);

    let lc = label_cov(m, p);
    if lc > 0.0 {
        paint(cv, i, [26.0, 26.0, 28.0], lc);
        // Clean white writing panel where the track title / artist are drawn.
        paint(cv, i, label_wash([248.0, 248.0, 246.0], hue, 0.14), lc * band(m, py, 0.0, 196.0));
        // White bottom label strip.
        paint(cv, i, [236.0, 236.0, 232.0], lc * band(m, py, 376.0, 640.0));
    }
    label_border(cv, m, p, [120.0, 100.0, 50.0], 3.0);
    // Sunburst also across the dark middle band of the label, around both reels.
    if lc > 0.0 {
        let mid = band(m, py, 200.0, 372.0);
        for (cx, cy) in [REEL_LEFT, REEL_RIGHT] {
            let dx = px - cx;
            let dy = py - cy;
            let d = dx.hypot(dy);
            if d > 64.0 && d < 150.0 {
                let ang = dy.atan2(dx);
                let n = 48.0;
                let f = ((ang * n / std::f32::consts::TAU).fract() - 0.5).abs();
                let arc = f * std::f32::consts::TAU / n * d;
                let line = m.cov(arc - 0.9);
                let fade = clamp01((150.0 - d) / 50.0) * clamp01((d - 64.0) / 8.0);
                paint(cv, i, ray, line * fade * lc * mid * 0.7);
            }
        }
    }    let wd = window_sd(px, py, CassetteModel::MetalSunburst);
    paint(cv, i, GOLD_DARK, m.cov((wd - 3.0).abs() - 2.2) * p.cov_fill);
}

// ---------------------------------------------------------------- overlay (tape + reels + model extras)

pub fn render_model_overlay(
    full_w: u32,
    full_h: u32,
    progress: f32,
    angle_deg: impl Into<super::super::ReelAngles>,
    tape_idx: u8,
    model: CassetteModel,
    hub: u8,
) -> (u32, u32, Vec<u8>) {
    let (ox0, oy0, ox1, oy1) = WIDE_OVERLAY_SRC;
    let sx = LW / full_w as f32;
    let sy = LH / full_h as f32;
    let ow = (((ox1 - ox0) / sx).round() as u32).max(1);
    let oh = (((oy1 - oy0) / sy).round() as u32).max(1);
    let cv = if full_w <= 360 {
        let raw = overlay_canvas(ow * 2, oh * 2, progress, angle_deg.into(), 1.15, tape_idx, model, hub);
        let mut down = downsample_area(&raw, ow, oh);
        let sigma = if full_w <= 180 { 0.45 } else { 0.35 };
        gaussian_soften_premul(&mut down, sigma);
        down
    } else {
        overlay_canvas(ow, oh, progress, angle_deg.into(), 1.0, tape_idx, model, hub)
    };
    (ow, oh, cv.to_premul_bgra())
}

fn overlay_canvas(
    ow: u32,
    oh: u32,
    progress: f32,
    angle_deg: impl Into<super::super::ReelAngles>,
    aa_scale: f32,
    tape_idx: u8,
    model: CassetteModel,
    hub: u8,
) -> Canvas {
    let (ox0, oy0, ox1, oy1) = WIDE_OVERLAY_SRC;
    let sx = (ox1 - ox0) / ow as f32;
    let sy = (oy1 - oy0) / oh as f32;
    let m = Map { sx, sy, aa: (sx * sy).sqrt() * aa_scale };
    let mut cv = Canvas::new(ow, oh);
    let (rl, rr) = spool_radii(progress);
    let angles = angle_deg.into();
    let (sn_l, cs_l) = angles.left.to_radians().sin_cos();
    let (sn_r, cs_r) = angles.right.to_radians().sin_cos();
    let paths = traced_paths();
    let outer_margin = 4.0 + m.aa;
    let mut ro = Rows::new();

    for oy in 0..oh {
        let py = oy0 + (oy as f32 + 0.5) * m.sy;
        paths.outer.row_prep(py, outer_margin, &mut ro.xs, &mut ro.near);
        for ox in 0..ow {
            let px = ox0 + (ox as f32 + 0.5) * m.sx;
            let i = (oy * ow + ox) as usize;
            let dl = (px - REEL_LEFT.0).hypot(py - REEL_LEFT.1);
            let dr = (px - REEL_RIGHT.0).hypot(py - REEL_RIGHT.1);

            // Large tape spools visible through the translucent shell (ClearSmoke).
            if model == CassetteModel::ClearSmoke {
                let sd_outer = paths.outer.sd_at(px, py, outer_margin, &ro.xs, &ro.near);
                let inside = m.cov(sd_outer + 22.0f32.min(outer_margin - 1.0));
                let vert = band(&m, py, 200.0, 372.0);
                let cl = clamp01(0.5 - (dl - rl) / m.aa);
                let cr = clamp01(0.5 - (dr - rr) / m.aa);
                let tape = 1.0 - (1.0 - cl) * (1.0 - cr);
                // Keep the reel hub interiors hollow.
                let hub = clamp01(0.5 - (dl - 25.0) / m.aa).max(clamp01(0.5 - (dr - 25.0) / m.aa));
                let a = tape * inside * vert * (1.0 - hub);
                if a > 0.0 {
                    let tl = tape_color(dl, py, WIN, m.aa, tape_idx);
                    let tr = tape_color(dr, py, WIN, m.aa, tape_idx);
                    let w = if cl + cr > 0.0 { cr / (cl + cr) } else { 0.0 };
                    cv.over(i, shade(mix3(tl, tr, w), 0.92), a * 0.92);
                }
            }

            // GoldReel: magnetic tape pack BEHIND the gold flange, clamped inside the flange.
            if model == CassetteModel::GoldReel {
                let hub_r = 56.0;
                // Full natural winding radius, capped so a full pack stays inside the smoky window.
                let gl = rl.clamp(hub_r, 170.0);
                let gr = rr.clamp(hub_r, 170.0);
                let below_label = band(&m, py, 196.0, 426.0);
                let in_window = if px > 78.0 && px < 900.0 { 1.0 } else { 0.0 };
                let cl = clamp01(0.5 - (dl - gl) / m.aa) * clamp01(0.5 - (hub_r - dl) / m.aa);
                let cr = clamp01(0.5 - (dr - gr) / m.aa) * clamp01(0.5 - (hub_r - dr) / m.aa);
                let tape = 1.0 - (1.0 - cl) * (1.0 - cr);
                if tape > 0.0 {
                    // Warm oxide brown, lifted so the pack stays obvious even when the track
                    // tape colour is black or charcoal. Concentric grooves plus a light sheen.
                    let _ = tape_idx;
                    let groove_l = 0.5 + 0.5 * (dl * 0.62).sin();
                    let groove_r = 0.5 + 0.5 * (dr * 0.62).sin();
                    let w = if cl + cr > 0.0 { cr / (cl + cr) } else { 0.0 };
                    let groove = groove_l * (1.0 - w) + groove_r * w;
                    let mut col = mix3([138.0, 74.0, 30.0], [206.0, 132.0, 62.0], 0.25 + 0.7 * groove);
                    let sheen = (0.5 + 0.5 * ((py - 286.0) / 70.0)).clamp(0.0, 1.0);
                    col = mix3(col, [232.0, 176.0, 96.0], (1.0 - (sheen - 0.35).abs() * 2.2).max(0.0) * 0.22);
                    cv.over(i, col, tape * below_label * in_window * 0.98);
                }
            }

            // Giant brushed-gold open reels (GoldReel), rotating with the reel angle.
            // Drawn IN FRONT of the tape. The 3 sector cutouts stay transparent so the tape
            // pack (or the smoky interior when the spool is small) shows through them.
            if model == CassetteModel::GoldReel {
                for (is_left, (cx, cy)) in [(true, REEL_LEFT), (false, REEL_RIGHT)] {
                    let (sn, cs) = if is_left { (sn_l, cs_l) } else { (sn_r, cs_r) };
                    let dx = px - cx;
                    let dy = py - cy;
                    let d = dx.hypot(dy);
                    if d > 112.0 + m.aa || d < 50.0 {
                        continue;
                    }
                    let vert = band(&m, py, 196.0, 426.0);
                    let disk = m.cov(d - 108.0) * m.cov(54.0 - d) * vert;
                    if disk <= 0.0 {
                        continue;
                    }
                    let rx = dx * cs + dy * sn;
                    let ry = -dx * sn + dy * cs;
                    let ang = ry.atan2(rx);
                    let sector = std::f32::consts::TAU / 3.0;
                    let rel = (ang / sector).rem_euclid(1.0) - 0.5;
                    let half = 0.20;
                    let in_cut = rel.abs() < half && d > 66.0 && d < 98.0;
                    let brush = 0.5 + 0.5 * ((ang * 3.0).sin() * 0.6 + (d * 0.35).sin() * 0.4);
                    let mut g = mix3(GOLD_DARK, GOLD_LIGHT, 0.35 + 0.45 * brush);
                    let rim = m.cov((d - 104.0).abs() - 3.0);
                    g = mix3(g, GOLD_LIGHT, rim * 0.7);
                    if in_cut {
                        let edge = ((half - rel.abs()) * sector * d).min(d - 66.0).min(98.0 - d);
                        let cut = clamp01(0.5 + edge / m.aa);
                        cv.over(i, g, disk * (1.0 - cut));
                    } else {
                        cv.over(i, g, disk);
                    }
                }
            }
            // Empty portions of the GoldReel cutouts: lighter translucent smoky glass, not pitch black.
            if model == CassetteModel::GoldReel {
                let hub_r = 56.0;
                // Full natural winding radius, capped so a full pack stays inside the smoky window.
                let gl = rl.clamp(hub_r, 170.0);
                let gr = rr.clamp(hub_r, 170.0);
                let below_label = band(&m, py, 196.0, 426.0);
                let in_window = if px > 78.0 && px < 900.0 { 1.0 } else { 0.0 };
                for (is_left, cx, cy, tape_r) in [(true, REEL_LEFT.0, REEL_LEFT.1, gl), (false, REEL_RIGHT.0, REEL_RIGHT.1, gr)] {
                    let (sn, cs) = if is_left { (sn_l, cs_l) } else { (sn_r, cs_r) };
                    let dx = px - cx;
                    let dy = py - cy;
                    let d = dx.hypot(dy);
                    if d < 66.0 || d > 98.0 {
                        continue;
                    }
                    let rx = dx * cs + dy * sn;
                    let ry = -dx * sn + dy * cs;
                    let ang = ry.atan2(rx);
                    let sector = std::f32::consts::TAU / 3.0;
                    let rel = (ang / sector).rem_euclid(1.0) - 0.5;
                    let half = 0.20;
                    if rel.abs() >= half {
                        continue;
                    }
                    let edge = ((half - rel.abs()) * sector * d).min(d - 66.0).min(98.0 - d);
                    let cut = clamp01(0.5 + edge / m.aa);
                    let taped = clamp01(0.5 - (d - tape_r) / m.aa);
                    let empty = cut * (1.0 - taped) * below_label * in_window;
                    if empty > 0.0 {
                        cv.over(i, [118.0, 126.0, 138.0], empty * 0.55);
                    }
                }
            }
            // GoldReel tape is drawn behind the gold flanges, never in a central window.
            if model != CassetteModel::GoldReel {
            // Tape inside the model's window.
            let cov = m.cov(window_sd(px, py, model));
            if cov > 0.0 {
                let cl = clamp01(0.5 - (dl - rl) / m.aa);
                let cr = clamp01(0.5 - (dr - rr) / m.aa);
                let tape = 1.0 - (1.0 - cl) * (1.0 - cr);
                if tape > 0.0 {
                    let tl = tape_color(dl, py, WIN, m.aa, tape_idx);
                    let tr = tape_color(dr, py, WIN, m.aa, tape_idx);
                    let col = [
                        (tl[0] * cl + tr[0] * cr) / (cl + cr),
                        (tl[1] * cl + tr[1] * cr) / (cl + cr),
                        (tl[2] * cl + tr[2] * cr) / (cl + cr),
                    ];
                    let hub = clamp01(0.5 - (dl - 24.0) / m.aa).max(clamp01(0.5 - (dr - 24.0) / m.aa));
                    cv.over(i, col, cov * tape * (1.0 - hub));
                }
            }

            }

            // Spinning reels (same delicate 6-tooth hubs as Classic).
            for (is_left, (cx, cy)) in [(true, REEL_LEFT), (false, REEL_RIGHT)] {
                let (sn, cs) = if is_left { (sn_l, cs_l) } else { (sn_r, cs_r) };
                let dx = px - cx;
                let dy = py - cy;
                let d = dx.hypot(dy);
                if d > super::super::REEL_DISK_R + m.aa {
                    continue;
                }
                let disk = m.cov(d - super::super::REEL_DISK_R);
                let (dark_cov, white_cov) = reel_layers_cov(dx, dy, sn, cs, m.aa);
                if dark_cov > 0.0 {
                    cv.over(i, [36.0, 29.0, 56.0], dark_cov * disk);
                }
                if white_cov > 0.0 {
                    cv.over(i, hub_rgb(hub), white_cov * disk);
                }
            }

            // Soft cast shadow under the bottom edge of the top label, painted over tape and reels.
            let label_bottom = match model {
                CassetteModel::GoldReel => 194.0,
                CassetteModel::ChromeChevron => 186.0,
                CassetteModel::SvemaVintage => 214.0,
                _ => 196.0,
            };
            if px >= 68.0 && px <= 910.0 && py >= label_bottom - 1.0 && py <= label_bottom + 14.0 {
                let t = ((py - label_bottom) / 14.0).clamp(0.0, 1.0);
                let fade = (1.0 - t) * (1.0 - t);
                let a = 0.45 * fade;
                if a > 0.01 {
                    cv.over(i, [8.0, 9.0, 12.0], a);
                }
            }
        }
    }
    cv
}

pub fn composite_model_overlay(
    dst: &mut [u8],
    tw: u32,
    th: u32,
    progress: f32,
    angle_deg: impl Into<super::super::ReelAngles>,
    tape_idx: u8,
    model: CassetteModel,
    hub: u8,
) {
    let (ow, oh, ov) = render_model_overlay(tw, th, progress, angle_deg.into(), tape_idx, model, hub);
    let sx = tw as f32 / LW;
    let sy = th as f32 / LH;
    let dx0 = (WIDE_OVERLAY_SRC.0 * sx).round() as u32;
    let dy0 = (WIDE_OVERLAY_SRC.1 * sy).round() as u32;
    for oy in 0..oh {
        let dy = dy0 + oy;
        if dy >= th {
            break;
        }
        for ox in 0..ow {
            let dx = dx0 + ox;
            if dx >= tw {
                break;
            }
            let si = ((oy * ow + ox) * 4) as usize;
            let a = ov[si + 3] as f32 / 255.0;
            if a <= 0.0 {
                continue;
            }
            let di = ((dy * tw + dx) * 4) as usize;
            for k in 0..4 {
                let s = ov[si + k] as f32;
                let d = dst[di + k] as f32;
                dst[di + k] = (s + d * (1.0 - a)).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
}
