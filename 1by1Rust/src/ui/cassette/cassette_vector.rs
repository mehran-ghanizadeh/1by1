//! Pure vector cassette artwork in the logical 978x636 source coordinate space.
//!
//! Every contour (arched top edge, subtly tapered sides, protruding wide bottom trapezoid chin,
//! full left-and-top inner specular bevel highlight, curved paper label, central window housing,
//! 13 moulded trapezoid ribs, pixel-matched right flank trapezoid shadow + inner bevel highlight,
//! 4 recessed circular holes, 4 delicate 45-degree corner screws, and delicate 6-tooth white reel
//! with bold dark inner contour) is traced directly via cubic Beziers from the original 1by1
//! cassette artwork and rasterised analytically at any requested resolution. Small renders
//! (mini cassette, compact floating mipmap, and taskbar thumbnails) are 2x supersampled,
//! area-downsampled, and gently Gaussian-softened for silky anti-aliasing without Moire.

use smallvec::SmallVec;
use std::sync::OnceLock;

use super::{tape_index, CassetteModel, CassetteShellColor, LabelStyle, TAPE_PALETTE};

#[path = "cassette_models.rs"]
mod cassette_models;

pub const LW: f32 = 978.0;
pub const LH: f32 = 636.0;

// ---------------------------------------------------------------- geometry (logical px)

const SHELL_T: f32 = 6.0;
const SHELL_B: f32 = 630.0;
const SHELL_BORDER: f32 = 9.5;

const LABEL_T: f32 = 66.0;
const LABEL_B: f32 = 432.0;
const LABEL_SPLIT_Y: f32 = 206.0;
const LABEL_SPLIT_Y_LEFT: f32 = 208.0;
const LABEL_SPLIT_Y_RIGHT: f32 = 204.0;
const LABEL_BORDER: f32 = 6.5;

const WINFRAME_T: f32 = 204.0;
const WINFRAME_B: f32 = 369.0;
const WINFRAME_BORDER: f32 = 7.5;

const REEL_HOLE_R: f32 = 52.5;

const TRAP_TOP_Y: f32 = 452.0;
const TRAP_BOT_Y: f32 = 626.0;
const TRAP_BORDER: f32 = 10.0;

const SCREWS: [(f32, f32); 4] = [
    (51.0, 56.5),
    (923.0, 52.5),
    (63.0, 571.0),
    (918.5, 565.5),
];
const SCREW_R: f32 = 12.0;
const SCREW_BORDER: f32 = 6.2;

const CAPSTAN_HOLES: [(f32, f32); 2] = [(265.2, 577.3), (720.0, 574.8)];
const CAPSTAN_R: f32 = 19.0;
const CAPSTAN_BORDER: f32 = 6.5;

const GUIDE_HOLES: [(f32, f32); 2] = [(361.2, 545.8), (622.1, 544.6)];
const GUIDE_R: f32 = 14.0;
const GUIDE_BORDER: f32 = 6.2;

const REEL_OUTER_R: f32 = 51.5;
const REEL_RING_INNER_R: f32 = 44.5;
const REEL_TOOTH_TIP_R: f32 = 31.5;
const REEL_DARK_INNER_R: f32 = 37.5;
const REEL_DARK_TOOTH_TIP_R: f32 = 24.5;

// ---------------------------------------------------------------- math helpers

#[inline]
fn clamp01(v: f32) -> f32 {
    v.clamp(0.0, 1.0)
}

#[inline]
fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[inline]
fn mix3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [mix(a[0], b[0], t), mix(a[1], b[1], t), mix(a[2], b[2], t)]
}

#[inline]
fn shade(rgb: [f32; 3], k: f32) -> [f32; 3] {
    [
        (rgb[0] * k).clamp(0.0, 255.0),
        (rgb[1] * k).clamp(0.0, 255.0),
        (rgb[2] * k).clamp(0.0, 255.0),
    ]
}

#[inline]
fn tint(rgb: [f32; 3], t: f32) -> [f32; 3] {
    [
        (rgb[0] + (255.0 - rgb[0]) * t).clamp(0.0, 255.0),
        (rgb[1] + (255.0 - rgb[1]) * t).clamp(0.0, 255.0),
        (rgb[2] + (255.0 - rgb[2]) * t).clamp(0.0, 255.0),
    ]
}

#[inline]
fn grad_stops(t: f32, stops: &[(f32, [f32; 3])]) -> [f32; 3] {
    let t = clamp01(t);
    for w in stops.windows(2) {
        let (t0, c0) = w[0];
        let (t1, c1) = w[1];
        if t <= t1 {
            let u = if t1 > t0 { (t - t0) / (t1 - t0) } else { 0.0 };
            return mix3(c0, c1, u);
        }
    }
    stops[stops.len() - 1].1
}

/// Signed distance to a rounded rectangle (negative inside).
#[inline]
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

#[inline]
fn circle_sd(px: f32, py: f32, cx: f32, cy: f32, r: f32) -> f32 {
    (px - cx).hypot(py - cy) - r
}

// ---------------------------------------------------------------- cubic-Bezier path engine

#[derive(Clone, Copy)]
enum Cmd {
    M(f32, f32),
    L(f32, f32),
    C(f32, f32, f32, f32, f32, f32),
    Z,
}

#[derive(Clone, Copy)]
struct Seg {
    x0: f32,
    y0: f32,
    y1: f32,
    min_x: f32,
    max_x: f32,
    min_y: f32,
    max_y: f32,
    dx: f32,
    dy: f32,
    inv_len2: f32,
}

struct PolyPath {
    segs: Vec<Seg>,
    min_y: f32,
    max_y: f32,
    closed: bool,
}

impl PolyPath {
    fn from_cmds(cmds: &[Cmd], cubic_steps: usize) -> Self {
        let mut pts: Vec<(f32, f32)> = Vec::new();
        let mut cur = (0.0f32, 0.0f32);
        let mut start = (0.0f32, 0.0f32);
        let mut closed = false;
        for &cmd in cmds {
            match cmd {
                Cmd::M(x, y) => {
                    cur = (x, y);
                    start = cur;
                    pts.push(cur);
                }
                Cmd::L(x, y) => {
                    cur = (x, y);
                    pts.push(cur);
                }
                Cmd::C(x1, y1, x2, y2, x3, y3) => {
                    let (x0, y0) = cur;
                    for s in 1..=cubic_steps {
                        let t = s as f32 / cubic_steps as f32;
                        let mt = 1.0 - t;
                        let mt2 = mt * mt;
                        let t2 = t * t;
                        let x = mt2 * mt * x0
                            + 3.0 * mt2 * t * x1
                            + 3.0 * mt * t2 * x2
                            + t2 * t * x3;
                        let y = mt2 * mt * y0
                            + 3.0 * mt2 * t * y1
                            + 3.0 * mt * t2 * y2
                            + t2 * t * y3;
                        pts.push((x, y));
                    }
                    cur = (x3, y3);
                }
                Cmd::Z => {
                    closed = true;
                    if (cur.0 - start.0).hypot(cur.1 - start.1) > 1e-4 {
                        pts.push(start);
                    }
                }
            }
        }
        let mut segs = Vec::with_capacity(pts.len());
        let mut min_y = f32::MAX;
        let mut max_y = f32::MIN;
        for w in pts.windows(2) {
            let (x0, y0) = w[0];
            let (x1, y1) = w[1];
            let dx = x1 - x0;
            let dy = y1 - y0;
            let len2 = dx * dx + dy * dy;
            if len2 <= 1e-8 {
                continue;
            }
            let sy0 = y0.min(y1);
            let sy1 = y0.max(y1);
            min_y = min_y.min(sy0);
            max_y = max_y.max(sy1);
            segs.push(Seg {
                x0,
                y0,
                y1,
                min_x: x0.min(x1),
                max_x: x0.max(x1),
                min_y: sy0,
                max_y: sy1,
                dx,
                dy,
                inv_len2: 1.0 / len2,
            });
        }
        Self { segs, min_y, max_y, closed }
    }

    /// Precomputes scanline X-intersections and nearby segments for row `py`.
    fn row_prep(
        &self,
        py: f32,
        margin: f32,
        xs: &mut SmallVec<[f32; 8]>,
        near: &mut SmallVec<[usize; 32]>,
    ) {
        xs.clear();
        near.clear();
        if py < self.min_y - margin || py > self.max_y + margin {
            return;
        }
        for (idx, s) in self.segs.iter().enumerate() {
            if self.closed && ((s.y0 <= py && s.y1 > py) || (s.y1 <= py && s.y0 > py)) {
                let t = (py - s.y0) / s.dy;
                xs.push(s.x0 + t * s.dx);
            }
            if py >= s.min_y - margin && py <= s.max_y + margin {
                near.push(idx);
            }
        }
        if xs.len() > 1 {
            xs.sort_unstable_by(|a, b| a.total_cmp(b));
        }
    }

    /// Signed distance (negative inside) clamped to [-margin, +margin].
    #[inline]
    fn sd_at(&self, px: f32, py: f32, margin: f32, xs: &[f32], near: &[usize]) -> f32 {
        let mut inside = false;
        for &x in xs {
            if x < px {
                inside = !inside;
            } else {
                break;
            }
        }
        let m2 = margin * margin;
        let mut d2 = m2;
        for &idx in near {
            let s = &self.segs[idx];
            if px >= s.min_x - margin && px <= s.max_x + margin {
                let wx = px - s.x0;
                let wy = py - s.y0;
                let t = ((wx * s.dx + wy * s.dy) * s.inv_len2).clamp(0.0, 1.0);
                let qx = wx - s.dx * t;
                let qy = wy - s.dy * t;
                let cand = qx * qx + qy * qy;
                if cand < d2 {
                    d2 = cand;
                }
            }
        }
        let d = if d2 < m2 { d2.sqrt() } else { margin };
        if inside { -d } else { d }
    }

    /// Unsigned distance to an open polyline clamped to [0, margin].
    #[inline]
    fn unsigned_d_at(&self, px: f32, py: f32, margin: f32, near: &[usize]) -> f32 {
        let m2 = margin * margin;
        let mut d2 = m2;
        for &idx in near {
            let s = &self.segs[idx];
            if px >= s.min_x - margin && px <= s.max_x + margin {
                let wx = px - s.x0;
                let wy = py - s.y0;
                let t = ((wx * s.dx + wy * s.dy) * s.inv_len2).clamp(0.0, 1.0);
                let qx = wx - s.dx * t;
                let qy = wy - s.dy * t;
                let cand = qx * qx + qy * qy;
                if cand < d2 {
                    d2 = cand;
                }
            }
        }
        if d2 < m2 { d2.sqrt() } else { margin }
    }
}

struct TracedPaths {
    outer: PolyPath,
    top_bevel: PolyPath,
    label: PolyPath,
    winframe: PolyPath,
    trapezoid: PolyPath,
    trap_shadow: PolyPath,
    trap_highlight: PolyPath,
}

fn traced_paths() -> &'static TracedPaths {
    static PATHS: OnceLock<TracedPaths> = OnceLock::new();
    PATHS.get_or_init(|| {
        use Cmd::*;
        let outer = PolyPath::from_cmds(
            &[
                M(55.0, 17.5),
                C(250.0, 11.5, 680.0, 9.0, 924.0, 15.0),
                C(952.0, 16.0, 966.0, 29.5, 967.0, 58.0),
                C(968.5, 220.0, 966.5, 420.0, 961.5, 572.0),
                C(960.0, 597.5, 946.5, 609.0, 918.0, 610.5),
                C(880.0, 611.0, 840.0, 611.5, 818.0, 612.0),
                C(808.0, 612.5, 801.0, 623.5, 786.0, 624.0),
                C(640.0, 625.0, 340.0, 626.0, 194.0, 625.0),
                C(180.0, 624.5, 174.0, 615.0, 162.0, 614.5),
                C(132.0, 614.5, 96.0, 614.0, 63.0, 613.0),
                C(36.0, 611.5, 22.5, 597.5, 20.0, 570.0),
                C(15.5, 450.0, 9.5, 250.0, 11.0, 60.0),
                C(12.0, 31.5, 26.5, 18.5, 55.0, 17.5),
                Z,
            ],
            16,
        );
        // Full continuous inner specular highlight rim running all the way up the left edge,
        // around the top-left corner, across the arched top edge, and tapering at top-right.
        let top_bevel = PolyPath::from_cmds(
            &[
                M(31.5, 584.0),
                C(27.0, 495.0, 17.5, 300.0, 18.5, 62.0),
                C(19.0, 34.0, 31.0, 24.5, 58.0, 23.5),
                C(250.0, 17.5, 680.0, 15.0, 922.0, 21.0),
                C(940.0, 22.0, 950.0, 28.0, 954.0, 42.0),
            ],
            16,
        );
        let label = PolyPath::from_cmds(
            &[
                M(110.0, 72.5),
                C(290.0, 66.5, 660.0, 65.5, 868.0, 69.5),
                C(898.0, 70.5, 911.0, 86.0, 911.5, 118.0),
                C(912.5, 210.0, 911.0, 315.0, 905.5, 386.0),
                C(903.0, 415.0, 888.0, 428.0, 858.0, 429.0),
                C(680.0, 431.5, 300.0, 433.0, 122.0, 431.5),
                C(90.0, 431.0, 76.0, 417.0, 73.5, 386.0),
                C(69.0, 315.0, 67.5, 210.0, 68.5, 118.0),
                C(69.0, 87.0, 82.0, 73.5, 110.0, 72.5),
                Z,
            ],
            16,
        );
        let winframe = PolyPath::from_cmds(
            &[
                M(214.0, 207.0),
                C(380.0, 205.0, 600.0, 204.0, 764.0, 205.0),
                C(771.0, 205.0, 774.0, 208.0, 774.0, 215.0),
                C(774.5, 265.0, 774.0, 315.0, 772.5, 359.0),
                C(772.0, 365.5, 769.0, 367.5, 762.0, 367.5),
                C(590.0, 368.5, 380.0, 369.0, 215.0, 368.5),
                C(208.5, 368.5, 206.5, 366.0, 206.0, 359.0),
                C(205.0, 315.0, 204.5, 265.0, 205.0, 215.0),
                C(205.0, 209.0, 208.0, 207.0, 214.0, 207.0),
                Z,
            ],
            12,
        );
        let trapezoid = PolyPath::from_cmds(
            &[
                M(232.0, 453.0),
                C(380.0, 451.0, 600.0, 451.0, 750.0, 452.0),
                C(774.0, 452.5, 785.0, 463.0, 792.0, 486.0),
                C(802.0, 518.0, 811.0, 558.0, 816.0, 598.0),
                C(818.0, 616.0, 807.0, 624.0, 786.0, 624.5),
                C(640.0, 625.5, 340.0, 626.5, 194.0, 625.5),
                C(174.0, 625.0, 165.0, 616.0, 167.0, 598.0),
                C(172.0, 558.0, 181.0, 518.0, 192.0, 486.0),
                C(199.0, 464.0, 210.0, 453.5, 232.0, 453.0),
                Z,
            ],
            16,
        );
        let trap_shadow = PolyPath::from_cmds(
            &[
                M(772.0, 453.0),
                C(786.0, 456.0, 796.0, 466.0, 804.0, 486.0),
                C(815.0, 514.0, 830.0, 560.0, 847.0, 613.0),
                L(816.0, 614.0),
                C(808.0, 560.0, 796.0, 506.0, 782.0, 468.0),
                Z,
            ],
            14,
        );
        let trap_highlight = PolyPath::from_cmds(
            &[
                M(174.0, 614.0),
                C(177.0, 562.0, 187.0, 518.0, 198.0, 486.0),
                C(204.0, 468.0, 214.0, 460.0, 234.0, 459.5),
                C(380.0, 457.5, 600.0, 457.5, 748.0, 458.5),
                C(764.0, 459.0, 773.0, 463.0, 778.0, 470.0),
            ],
            14,
        );
        TracedPaths {
            outer,
            top_bevel,
            label,
            winframe,
            trapezoid,
            trap_shadow,
            trap_highlight,
        }
    })
}

// ---------------------------------------------------------------- colours

fn hsv(h: f32, s: f32, v: f32) -> [f32; 3] {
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
    [(r + m) * 255.0, (g + m) * 255.0, (b + m) * 255.0]
}

/// Base plastic colour of a shell (Slate / Random = the original purple slate).
fn shell_base(shell: CassetteShellColor) -> [f32; 3] {
    let [r, g, b] = shell.rgb();
    [r as f32, g as f32, b as f32]
}

/// Label colours (upper pastel strip, lower vivid accent band) for a label colourway;
/// None = original classic cream / orange.
fn label_colors(label: Option<LabelStyle>) -> ([f32; 3], [f32; 3]) {
    match label {
        None => ([249.0, 248.0, 226.0], [250.0, 149.0, 50.0]),
        Some(l) => {
            // tone: (lower s, lower v, upper s, upper v)
            let (ls, lv, us, uv) = match l.tone % 4 {
                0 => (0.80, 0.96, 0.18, 0.98),
                1 => (0.68, 0.90, 0.22, 0.97),
                2 => (0.88, 0.86, 0.15, 0.98),
                _ => (0.56, 0.94, 0.24, 0.97),
            };
            (hsv(l.hue, us, uv), hsv(l.hue, ls, lv))
        }
    }
}

// ---------------------------------------------------------------- canvas, resampling & softening

/// Straight-alpha float canvas.
struct Canvas {
    w: u32,
    h: u32,
    px: Vec<[f32; 4]>,
}

impl Canvas {
    fn new(w: u32, h: u32) -> Self {
        Self { w, h, px: vec![[0.0; 4]; (w * h) as usize] }
    }

    /// Source-over of a straight colour with coverage.
    #[inline]
    fn over(&mut self, i: usize, c: [f32; 3], a: f32) {
        if a <= 0.0 {
            return;
        }
        let a = a.min(1.0);
        let d = &mut self.px[i];
        let da = d[3];
        let oa = a + da * (1.0 - a);
        if oa <= 0.0 {
            return;
        }
        let inv = 1.0 / oa;
        let d_term = da * (1.0 - a);
        d[0] = (c[0] * a + d[0] * d_term) * inv;
        d[1] = (c[1] * a + d[1] * d_term) * inv;
        d[2] = (c[2] * a + d[2] * d_term) * inv;
        d[3] = oa;
    }

    fn to_straight_rgba(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.px.len() * 4);
        for p in &self.px {
            let a = (p[3] * 255.0).round().clamp(0.0, 255.0) as u8;
            if a == 0 {
                out.extend_from_slice(&[0, 0, 0, 0]);
            } else {
                out.push(p[0].round().clamp(0.0, 255.0) as u8);
                out.push(p[1].round().clamp(0.0, 255.0) as u8);
                out.push(p[2].round().clamp(0.0, 255.0) as u8);
                out.push(a);
            }
        }
        out
    }

    fn to_premul_bgra(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.px.len() * 4);
        for p in &self.px {
            let a = (p[3] * 255.0).round().clamp(0.0, 255.0) as u8;
            if a == 0 {
                out.extend_from_slice(&[0, 0, 0, 0]);
                continue;
            }
            let pm = |c: f32| ((c.round().clamp(0.0, 255.0) as u32 * a as u32 + 127) / 255) as u8;
            out.extend_from_slice(&[pm(p[2]), pm(p[1]), pm(p[0]), a]);
        }
        out
    }
}

/// Premultiplied-alpha box area downsample from `src` to `dst_w x dst_h`.
fn downsample_area(src: &Canvas, dst_w: u32, dst_h: u32) -> Canvas {
    let mut dst = Canvas::new(dst_w, dst_h);
    let sx = src.w as f32 / dst_w as f32;
    let sy = src.h as f32 / dst_h as f32;
    for dy in 0..dst_h {
        let fy0 = dy as f32 * sy;
        let fy1 = (dy + 1) as f32 * sy;
        let y0 = (fy0.floor() as u32).min(src.h - 1);
        let y1 = (fy1.ceil() as u32).min(src.h);
        for dx in 0..dst_w {
            let fx0 = dx as f32 * sx;
            let fx1 = (dx + 1) as f32 * sx;
            let x0 = (fx0.floor() as u32).min(src.w - 1);
            let x1 = (fx1.ceil() as u32).min(src.w);
            let mut acc = [0.0f32; 4];
            let mut wsum = 0.0f32;
            for py in y0..y1 {
                let wy = (fy1.min((py + 1) as f32) - fy0.max(py as f32)).max(0.0);
                for px in x0..x1 {
                    let wx = (fx1.min((px + 1) as f32) - fx0.max(px as f32)).max(0.0);
                    let w = wx * wy;
                    let p = src.px[(py * src.w + px) as usize];
                    let a = p[3];
                    acc[0] += p[0] * a * w;
                    acc[1] += p[1] * a * w;
                    acc[2] += p[2] * a * w;
                    acc[3] += a * w;
                    wsum += w;
                }
            }
            if wsum > 0.0 {
                let oa = acc[3] / wsum;
                let di = (dy * dst_w + dx) as usize;
                if oa > 1e-5 {
                    let inv = 1.0 / (oa * wsum);
                    dst.px[di] = [acc[0] * inv, acc[1] * inv, acc[2] * inv, oa.min(1.0)];
                }
            }
        }
    }
    dst
}

/// Separable Gaussian soften in premultiplied float RGBA (zero dark/white halo bleeding).
fn gaussian_soften_premul(cv: &mut Canvas, sigma: f32) {
    if sigma <= 0.05 || cv.w < 3 || cv.h < 3 {
        return;
    }
    let rad = (sigma * 2.5).ceil() as usize;
    let mut kern = SmallVec::<[f32; 16]>::new();
    let inv2s2 = 1.0 / (2.0 * sigma * sigma);
    let mut ksum = 0.0f32;
    for k in 0..=rad {
        let w = (-(k as f32 * k as f32) * inv2s2).exp();
        kern.push(w);
        ksum += if k == 0 { w } else { 2.0 * w };
    }
    for w in &mut kern {
        *w /= ksum;
    }

    let (w, h) = (cv.w as usize, cv.h as usize);
    let mut pm = vec![[0.0f32; 4]; w * h];
    for (dst, src) in pm.iter_mut().zip(cv.px.iter()) {
        let a = src[3];
        *dst = [src[0] * a, src[1] * a, src[2] * a, a];
    }

    // Horizontal pass.
    let mut tmp = vec![[0.0f32; 4]; w * h];
    for y in 0..h {
        let row = y * w;
        for x in 0..w {
            let mut acc = [0.0f32; 4];
            let p0 = pm[row + x];
            let k0 = kern[0];
            for c in 0..4 {
                acc[c] = p0[c] * k0;
            }
            for k in 1..=rad {
                let wk = kern[k];
                let xl = x.saturating_sub(k);
                let xr = (x + k).min(w - 1);
                let pl = pm[row + xl];
                let pr = pm[row + xr];
                for c in 0..4 {
                    acc[c] += (pl[c] + pr[c]) * wk;
                }
            }
            tmp[row + x] = acc;
        }
    }

    // Vertical pass + un-premultiply back into cv.px.
    for y in 0..h {
        for x in 0..w {
            let mut acc = [0.0f32; 4];
            let p0 = tmp[y * w + x];
            let k0 = kern[0];
            for c in 0..4 {
                acc[c] = p0[c] * k0;
            }
            for k in 1..=rad {
                let wk = kern[k];
                let yu = y.saturating_sub(k);
                let yd = (y + k).min(h - 1);
                let pu = tmp[yu * w + x];
                let pd = tmp[yd * w + x];
                for c in 0..4 {
                    acc[c] += (pu[c] + pd[c]) * wk;
                }
            }
            let a = acc[3].clamp(0.0, 1.0);
            cv.px[y * w + x] = if a > 0.002 {
                let inv = 1.0 / a;
                [acc[0] * inv, acc[1] * inv, acc[2] * inv, a]
            } else {
                [0.0; 4]
            };
        }
    }
}

/// Mapping from output pixels to logical coordinates.
#[derive(Clone, Copy)]
struct Map {
    sx: f32,
    sy: f32,
    /// Logical units per output pixel (average), scaled for analytical anti-aliasing width.
    aa: f32,
}

impl Map {
    fn new(w: u32, h: u32, aa_scale: f32) -> Self {
        let sx = LW / w as f32;
        let sy = LH / h as f32;
        Self { sx, sy, aa: (sx * sy).sqrt() * aa_scale }
    }

    #[inline]
    fn cov(&self, sd: f32) -> f32 {
        clamp01(0.5 - sd / self.aa)
    }
}

// ---------------------------------------------------------------- static shell rendering

/// Renders the static cassette shell (everything except the wound tape and the spinning
/// reels, which are drawn by the overlay) at w x h, straight RGBA.
pub fn render_shell_rgba(w: u32, h: u32, hue: Option<LabelStyle>, shell: CassetteShellColor) -> Vec<u8> {
    render_shell(w, h, hue, shell).to_straight_rgba()
}

/// Same as render_shell_rgba but premultiplied BGRA (GPUI / DWM format).
pub fn render_shell_bgra(w: u32, h: u32, hue: Option<LabelStyle>, shell: CassetteShellColor) -> Vec<u8> {
    render_shell(w, h, hue, shell).to_premul_bgra()
}

fn render_shell(w: u32, h: u32, hue: Option<LabelStyle>, shell: CassetteShellColor) -> Canvas {
    if w <= 360 {
        // 2x supersampled render -> smooth box area downsample -> gentle Gaussian soften -> clean cutout punch.
        let sw = (w * 2).min(978);
        let sh = (h * 2).min(636);
        let raw = render_shell_raw(sw, sh, hue, shell, 1.15);
        let mut cv = downsample_area(&raw, w, h);
        let sigma = if w <= 180 { 0.60 } else { 0.50 };
        gaussian_soften_premul(&mut cv, sigma);
        punch_dynamic(&mut cv, &Map::new(w, h, 1.25));
        cv
    } else {
        let mut cv = render_shell_raw(w, h, hue, shell, 1.35);
        punch_dynamic(&mut cv, &Map::new(w, h, 1.0));
        cv
    }
}

fn render_shell_raw(w: u32, h: u32, hue: Option<LabelStyle>, shell: CassetteShellColor, aa_scale: f32) -> Canvas {
    let mut cv = Canvas::new(w, h);
    let m = Map::new(w, h, aa_scale);
    let paths = traced_paths();

    let base = shell_base(shell);
    let border = shade(base, 0.42);
    let frame_rgb = shade(base, 0.92);
    let (upper_rgb, lower_rgb) = label_colors(hue);

    // Precomputed vertical gradient palettes.
    let shell_stops = [
        (0.0, tint(base, 0.04)),
        (0.65, base),
        (0.86, shade(base, 0.90)),
        (0.875, shade(base, 0.80)),
        (1.0, shade(base, 0.76)),
    ];
    let top_bevel_col = tint(base, 0.22);
    let upper_top = tint(upper_rgb, 0.10);
    let lower_stops = [
        (0.0, tint(lower_rgb, 0.03)),
        (0.6, lower_rgb),
        (1.0, shade(lower_rgb, 0.96)),
    ];
    let winframe_stops = [
        (0.0, tint(frame_rgb, 0.05)),
        (0.5, frame_rgb),
        (1.0, shade(frame_rgb, 0.92)),
    ];
    let trap_top_col = tint(base, 0.08);
    let trap_bot_col = shade(base, 0.94);
    let trap_shadow_col = shade(base, 0.58);
    let trap_hi_col = tint(base, 0.36);
    let rib_groove_col = shade(base, 0.72);
    let rib_hi_col = tint(base, 0.16);
    let hole_fill_col = shade(base, 0.56);

    let outer_margin = SHELL_BORDER * 0.5 + m.aa + 1.0;
    let bevel_margin = 3.0 + m.aa + 1.0;
    let label_margin = LABEL_BORDER * 0.5 + m.aa + 1.0;
    let wf_margin = WINFRAME_BORDER * 0.5 + m.aa + 1.0;
    let trap_margin = TRAP_BORDER * 0.5 + m.aa + 1.0;
    let trap_sh_margin = m.aa + 1.5;
    let trap_hi_margin = 4.75 + m.aa + 1.0;

    let mut xs_outer = SmallVec::<[f32; 8]>::new();
    let mut near_outer = SmallVec::<[usize; 32]>::new();
    let mut xs_bevel = SmallVec::<[f32; 8]>::new();
    let mut near_bevel = SmallVec::<[usize; 32]>::new();
    let mut xs_label = SmallVec::<[f32; 8]>::new();
    let mut near_label = SmallVec::<[usize; 32]>::new();
    let mut xs_wf = SmallVec::<[f32; 8]>::new();
    let mut near_wf = SmallVec::<[usize; 32]>::new();
    let mut xs_trap = SmallVec::<[f32; 8]>::new();
    let mut near_trap = SmallVec::<[usize; 32]>::new();
    let mut xs_tsh = SmallVec::<[f32; 8]>::new();
    let mut near_tsh = SmallVec::<[usize; 32]>::new();
    let mut xs_thi = SmallVec::<[f32; 8]>::new();
    let mut near_thi = SmallVec::<[usize; 32]>::new();

    let cav_outer = (
        super::WIN.0 - 2.0,
        super::WIN.1 - 2.0,
        super::WIN.2 + 2.0,
        super::WIN.3 + 2.0,
    );

    for y in 0..h {
        let py = (y as f32 + 0.5) * m.sy;

        paths.outer.row_prep(py, outer_margin, &mut xs_outer, &mut near_outer);
        if xs_outer.is_empty() && near_outer.is_empty() {
            continue;
        }

        let in_bevel = py <= 595.0;
        if in_bevel {
            paths.top_bevel.row_prep(py, bevel_margin, &mut xs_bevel, &mut near_bevel);
        }
        let in_label = py >= 56.0 && py <= 444.0;
        if in_label {
            paths.label.row_prep(py, label_margin, &mut xs_label, &mut near_label);
        }
        let in_wf = py >= 194.0 && py <= 380.0;
        if in_wf {
            paths.winframe.row_prep(py, wf_margin, &mut xs_wf, &mut near_wf);
        }
        let in_trap_band = py >= 440.0 && py <= 635.0;
        if in_trap_band {
            paths.trapezoid.row_prep(py, trap_margin, &mut xs_trap, &mut near_trap);
            paths.trap_shadow.row_prep(py, trap_sh_margin, &mut xs_tsh, &mut near_tsh);
            paths.trap_highlight.row_prep(py, trap_hi_margin, &mut xs_thi, &mut near_thi);
        }

        // Row-invariant vertical gradient colours.
        let shell_col = grad_stops((py - SHELL_T) / (SHELL_B - SHELL_T), &shell_stops);
        let upper_col = mix3(upper_top, upper_rgb, clamp01((py - LABEL_T) / (LABEL_SPLIT_Y - LABEL_T)));
        let lower_col = grad_stops((py - LABEL_SPLIT_Y) / (LABEL_B - LABEL_SPLIT_Y), &lower_stops);
        let wf_col = grad_stops((py - WINFRAME_T) / (WINFRAME_B - WINFRAME_T), &winframe_stops);
        let trap_col = mix3(trap_top_col, trap_bot_col, clamp01((py - TRAP_TOP_Y) / (TRAP_BOT_Y - TRAP_TOP_Y)));

        // Precompute trapezoid rib coverages for this scanline (13 ribs: y = 467.0 + k * 12.6, k = 0..=12).
        let (rib_groove_cov, rib_hi_cov) = if in_trap_band && py >= 463.0 && py <= 626.0 {
            let mut g_cov = 0.0f32;
            let mut h_cov = 0.0f32;
            let k0 = (((py - 467.0) / 12.6).floor() as i32 - 1).max(0);
            let k1 = (k0 + 2).min(12);
            for k in k0..=k1 {
                let ry = 467.0 + k as f32 * 12.6;
                let g_sd = (ry - 2.6 - py).max(py - (ry + 2.8));
                g_cov = g_cov.max(m.cov(g_sd));
                let h_sd = (ry + 2.8 - py).max(py - (ry + 6.0));
                h_cov = h_cov.max(m.cov(h_sd));
            }
            (g_cov, h_cov)
        } else {
            (0.0, 0.0)
        };

        for x in 0..w {
            let px = (x as f32 + 0.5) * m.sx;
            let i = (y * w + x) as usize;

            let sd_outer = paths.outer.sd_at(px, py, outer_margin, &xs_outer, &near_outer);
            let cov_fill = m.cov(sd_outer);
            let cov_outer_stroke = m.cov(sd_outer.abs() - SHELL_BORDER * 0.5);
            if cov_fill <= 0.0 && cov_outer_stroke <= 0.0 {
                continue;
            }

            // 1. Outer plastic shell fill.
            if cov_fill > 0.0 {
                cv.over(i, shell_col, cov_fill);

                // Full continuous inner specular bevel highlight ribbon (entire left edge + top edge).
                if in_bevel && !near_bevel.is_empty() && (py <= 54.0 || px <= 46.0) {
                    let d = paths.top_bevel.unsigned_d_at(px, py, bevel_margin, &near_bevel);
                    let c = m.cov(d - 3.0) * cov_fill;
                    if c > 0.0 {
                        cv.over(i, top_bevel_col, c * (224.0 / 255.0));
                    }
                }

                // 2. Inset paper label (hue-tinted pastel upper band + vivid lower band, no ruled lines).
                if in_label && px >= 58.0 && px <= 922.0 {
                    let sd_lb = paths.label.sd_at(px, py, label_margin, &xs_label, &near_label);
                    let cov_lb = m.cov(sd_lb) * cov_fill;
                    if cov_lb > 0.0 {
                        let t_split = ((px - 60.0) / (920.0 - 60.0)).clamp(0.0, 1.0);
                        let split_y = LABEL_SPLIT_Y_LEFT + (LABEL_SPLIT_Y_RIGHT - LABEL_SPLIT_Y_LEFT) * t_split;
                        let split = clamp01(0.5 + (py - split_y) / m.aa);
                        let lcol = mix3(upper_col, lower_col, split);
                        cv.over(i, lcol, cov_lb);
                    }
                    let cov_lb_st = m.cov(sd_lb.abs() - LABEL_BORDER * 0.5) * cov_fill;
                    if cov_lb_st > 0.0 {
                        cv.over(i, border, cov_lb_st);
                    }
                }

                // 3. Central recessed tape window housing + crisp opening rims.
                if in_wf && px >= 195.0 && px <= 784.0 {
                    let sd_wf = paths.winframe.sd_at(px, py, wf_margin, &xs_wf, &near_wf);
                    let cov_wf = m.cov(sd_wf) * cov_fill;
                    if cov_wf > 0.0 {
                        cv.over(i, wf_col, cov_wf);
                    }
                    let cov_wf_st = m.cov(sd_wf.abs() - WINFRAME_BORDER * 0.5) * cov_fill;
                    if cov_wf_st > 0.0 {
                        cv.over(i, border, cov_wf_st);
                    }

                    // Crisp dark-tinted rims framing the reel cutouts and central viewing cavity.
                    for (rx, ry) in [super::REEL_LEFT, super::REEL_RIGHT] {
                        let d_rim = ((px - rx).hypot(py - ry) - (REEL_HOLE_R + 2.0)).abs() - 3.5;
                        let c = m.cov(d_rim) * cov_fill;
                        if c > 0.0 {
                            cv.over(i, border, c);
                        }
                    }
                    let d_cav = rrect_sd(px, py, cav_outer, super::WIN_RADIUS).abs() - 3.25;
                    let c_cav = m.cov(d_cav) * cov_fill;
                    if c_cav > 0.0 {
                        cv.over(i, border, c_cav);
                    }
                }

                // 4. Wide bottom raised trapezoid (head bridge) with exact shadow, 13 ribs, inner bevel & 4 holes.
                if in_trap_band && px >= 150.0 && px <= 858.0 {
                    // Exact pixel-matched cast shadow wedge along the right outer flank.
                    if px >= 765.0 && (!xs_tsh.is_empty() || !near_tsh.is_empty()) {
                        let sd_sh = paths.trap_shadow.sd_at(px, py, trap_sh_margin, &xs_tsh, &near_tsh);
                        let c_sh = m.cov(sd_sh) * cov_fill;
                        if c_sh > 0.0 {
                            cv.over(i, trap_shadow_col, c_sh * (242.0 / 255.0));
                        }
                    }

                    let sd_tr = paths.trapezoid.sd_at(px, py, trap_margin, &xs_trap, &near_trap);
                    let cov_tr = m.cov(sd_tr) * cov_fill;
                    if cov_tr > 0.0 {
                        cv.over(i, trap_col, cov_tr);

                        // 13 crisp horizontal moulded ribs clipped inside the trapezoid.
                        if rib_groove_cov > 0.0 {
                            cv.over(i, rib_groove_col, rib_groove_cov * cov_tr * (225.0 / 255.0));
                        }
                        if rib_hi_cov > 0.0 {
                            cv.over(i, rib_hi_col, rib_hi_cov * cov_tr * (150.0 / 255.0));
                        }

                        // Subtle specular highlight along the inner top & left edge of the trapezoid.
                        if !near_thi.is_empty() {
                            let d_hi = paths.trap_highlight.unsigned_d_at(px, py, trap_hi_margin, &near_thi);
                            let c_hi = m.cov(d_hi - 4.75) * cov_tr;
                            if c_hi > 0.0 {
                                cv.over(i, trap_hi_col, c_hi * (148.0 / 255.0));
                            }
                        }
                    }

                    // Bold dark-tinted trapezoid outline (10.0 px).
                    let cov_tr_st = m.cov(sd_tr.abs() - TRAP_BORDER * 0.5) * cov_fill;
                    if cov_tr_st > 0.0 {
                        cv.over(i, border, cov_tr_st);
                    }

                    // 4 circular recessed alignment & capstan holes.
                    if py >= 520.0 && py <= 608.0 {
                        for (hx, hy) in CAPSTAN_HOLES {
                            draw_hole(&mut cv, i, &m, px, py, hx, hy, CAPSTAN_R, CAPSTAN_BORDER, hole_fill_col, border, cov_fill);
                        }
                        for (hx, hy) in GUIDE_HOLES {
                            draw_hole(&mut cv, i, &m, px, py, hx, hy, GUIDE_R, GUIDE_BORDER, hole_fill_col, border, cov_fill);
                        }
                    }
                }

                // 5. Four delicate corner screws (always neutral silver with 45-degree Phillips cross).
                if py <= 82.0 || py >= 540.0 {
                    for (sx, sy) in SCREWS {
                        draw_screw(&mut cv, i, &m, px, py, sx, sy, border, cov_fill);
                    }
                }
            }

            // Crisp dark-tinted outer shell border (drawn unclipped on top).
            if cov_outer_stroke > 0.0 {
                cv.over(i, border, cov_outer_stroke);
            }
        }
    }

    cv
}

#[inline]
#[allow(clippy::too_many_arguments)]
fn draw_hole(
    cv: &mut Canvas,
    i: usize,
    m: &Map,
    px: f32,
    py: f32,
    cx: f32,
    cy: f32,
    r: f32,
    border_w: f32,
    fill_col: [f32; 3],
    border: [f32; 3],
    clip: f32,
) {
    let d = (px - cx).hypot(py - cy);
    let max_r = r + border_w * 0.5 + m.aa;
    if d > max_r {
        return;
    }
    let inside = m.cov(d - r) * clip;
    if inside > 0.0 {
        cv.over(i, fill_col, inside);
        let t = ((py - (cy - r)) / (2.0 * r)).clamp(0.0, 1.0);
        let sh_a = (1.0 - t) * (110.0 / 255.0);
        if sh_a > 0.0 {
            cv.over(i, [0.0, 0.0, 0.0], inside * sh_a);
        }
    }
    let rim = m.cov((d - r).abs() - border_w * 0.5) * clip;
    if rim > 0.0 {
        cv.over(i, border, rim);
    }
}

#[inline]
#[allow(clippy::too_many_arguments)]
fn draw_screw(
    cv: &mut Canvas,
    i: usize,
    m: &Map,
    px: f32,
    py: f32,
    cx: f32,
    cy: f32,
    border: [f32; 3],
    clip: f32,
) {
    let disc_r = SCREW_R + SCREW_BORDER * 0.5;
    let d = (px - cx).hypot(py - cy);
    if d > disc_r + SCREW_BORDER * 0.5 + m.aa {
        return;
    }
    let body = m.cov(d - disc_r) * clip;
    if body > 0.0 {
        let gx = cx - SCREW_R * 0.3;
        let gy = cy - SCREW_R * 0.3;
        let gt = ((px - gx).hypot(py - gy) / (SCREW_R * 1.45)).clamp(0.0, 1.0);
        let silver = grad_stops(
            gt,
            &[
                (0.0, [242.0, 241.0, 236.0]),
                (0.65, [225.0, 224.0, 218.0]),
                (1.0, [190.0, 188.0, 186.0]),
            ],
        );
        cv.over(i, silver, body);
    }
    let ring = m.cov((d - disc_r).abs() - SCREW_BORDER * 0.5) * clip;
    if ring > 0.0 {
        cv.over(i, border, ring);
    }
    if d <= SCREW_R + m.aa {
        let f = std::f32::consts::FRAC_1_SQRT_2;
        let rx = ((px - cx) + (py - cy)) * f;
        let ry = (-(px - cx) + (py - cy)) * f;
        let arm = SCREW_R * 0.56;
        let hw = 1.9;
        let bar1 = rrect_sd(rx, ry, (-arm - hw, -hw, arm + hw, hw), hw);
        let bar2 = rrect_sd(rx, ry, (-hw, -arm - hw, hw, arm + hw), hw);
        let cross = m.cov(bar1.min(bar2)) * body;
        if cross > 0.0 {
            cv.over(i, [40.0, 34.0, 62.0], cross);
        }
    }
}

fn punch_dynamic(cv: &mut Canvas, m: &Map) {
    let (w, h) = (cv.w, cv.h);
    for y in 0..h {
        let py = (y as f32 + 0.5) * m.sy;
        if py < 225.0 || py > 348.0 {
            continue;
        }
        for x in 0..w {
            let px = (x as f32 + 0.5) * m.sx;
            if px < 230.0 || px > 748.0 {
                continue;
            }
            let i = (y * w + x) as usize;
            let mut keep = 1.0f32;
            keep *= 1.0 - m.cov(rrect_sd(px, py, super::WIN, super::WIN_RADIUS));
            for (cx, cy) in [super::REEL_LEFT, super::REEL_RIGHT] {
                keep *= 1.0 - m.cov(circle_sd(px, py, cx, cy, super::REEL_DISK_R));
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

// ---------------------------------------------------------------- overlay (tape + delicate 6-tooth reels)

/// Tape colour at distance d from the reel centre and vertical logical position py.
/// Uses a gentle radial pitch with analytical Gaussian low-pass damping so downscaled views
/// never exhibit concentric Moire aliasing.
fn tape_color(d: f32, py: f32, win: (f32, f32, f32, f32), aa: f32, tape_idx: u8) -> [f32; 3] {
    let period = 14.0;
    let freq = std::f32::consts::TAU / period;
    // Exact Gaussian low-pass attenuation for the pixel footprint `aa`.
    let damp = (-0.5 * (freq * aa * 0.75).powi(2)).exp();
    let s = 0.5 + 0.5 * damp * (d * freq).cos();
    let (dark, light) = TAPE_PALETTE[tape_index(tape_idx)];
    let mut col = mix3(dark, light, s);
    let y0 = win.1 - 4.0;
    let y1 = win.3 + 4.0;
    let t = ((py - y0) / (y1 - y0)).clamp(0.0, 1.0);
    let sh = 1.0
        - 0.38 * ((0.18 - t) / 0.18).clamp(0.0, 1.0)
        - 0.42 * ((t - 0.82) / 0.18).clamp(0.0, 1.0);
    col = shade(col, sh);
    col
}

/// Computes (dark_contour_cov, white_reel_cov) for the delicate 6-tooth reel at (dx, dy)
/// relative to the reel centre. (sn, cs) = sin/cos of clockwise rotation angle.
#[inline]
fn reel_layers_cov(dx: f32, dy: f32, sn: f32, cs: f32, aa: f32) -> (f32, f32) {
    let d = dx.hypot(dy);
    if d > REEL_OUTER_R + aa || d < REEL_DARK_TOOTH_TIP_R - aa {
        return (0.0, 0.0);
    }
    let rx = dx * cs + dy * sn;
    let ry = -dx * sn + dy * cs;

    let base_rad = 15.0f32.to_radians();
    let sector = std::f32::consts::TAU / 6.0;
    let ang = ry.atan2(rx);
    let k = ((ang - base_rad) / sector).round();
    let tooth_ang = base_rad + k * sector;
    let (tsn, tcs) = tooth_ang.sin_cos();
    let tx = rx * tcs + ry * tsn;
    let ty = -rx * tsn + ry * tcs;

    let cov = |sd: f32| clamp01(0.5 - sd / aa);

    let dark_ring = (d - (REEL_OUTER_R - 0.5)).max(REEL_DARK_INNER_R - d);
    let dark_tooth = rrect_sd(tx, ty, (REEL_DARK_TOOTH_TIP_R, -11.2, REEL_OUTER_R - 1.5, 11.2), 6.5);
    let dark_cov = cov(dark_ring.min(dark_tooth));

    let white_ring = (d - REEL_OUTER_R).max(REEL_RING_INNER_R - d);
    let white_tooth = rrect_sd(tx, ty, (REEL_TOOTH_TIP_R, -4.2, REEL_OUTER_R - 0.5, 4.2), 2.8);
    let white_cov = cov(white_ring.min(white_tooth));

    (dark_cov, white_cov)
}


/// Retro reel-hub colours. Index 0 is the original cream-white hub, used when no track is loaded.
pub const HUB_PALETTE: [[f32; 3]; 8] = [
    [242.0, 241.0, 229.0], // white (original hub)
    [245.0, 233.0, 200.0], // cream
    [124.0, 203.0, 255.0], // sky blue
    [255.0, 216.0, 77.0],  // yellow
    [255.0, 148.0, 66.0],  // orange
    [255.0, 92.0, 92.0],   // bright red
    [102.0, 224.0, 122.0], // bright green
    [199.0, 155.0, 255.0], // lilac
];

pub fn hub_rgb(hub: u8) -> [f32; 3] {
    HUB_PALETTE[(hub as usize) % HUB_PALETTE.len()]
}

fn render_overlay_canvas(ow: u32, oh: u32, progress: f32, angles: super::ReelAngles, aa_scale: f32, tape_idx: u8, hub: u8) -> Canvas {
    let (ox0, oy0, ox1, oy1) = super::OVERLAY_SRC;
    let sx = (ox1 - ox0) / ow as f32;
    let sy = (oy1 - oy0) / oh as f32;
    let m = Map { sx, sy, aa: (sx * sy).sqrt() * aa_scale };
    let mut cv = Canvas::new(ow, oh);
    let (rl, rr) = super::spool_radii(progress);
    let (sn_l, cs_l) = angles.left.to_radians().sin_cos();
    let (sn_r, cs_r) = angles.right.to_radians().sin_cos();
    let win = super::WIN;
    for oy in 0..oh {
        let py = oy0 + (oy as f32 + 0.5) * m.sy;
        for ox in 0..ow {
            let px = ox0 + (ox as f32 + 0.5) * m.sx;
            let i = (oy * ow + ox) as usize;
            let cov = m.cov(rrect_sd(px, py, win, super::WIN_RADIUS));
            if cov > 0.0 {
                let dl = (px - super::REEL_LEFT.0).hypot(py - super::REEL_LEFT.1);
                let dr = (px - super::REEL_RIGHT.0).hypot(py - super::REEL_RIGHT.1);
                let cl = clamp01(0.5 - (dl - rl) / m.aa);
                let cr = clamp01(0.5 - (dr - rr) / m.aa);
                let tape = 1.0 - (1.0 - cl) * (1.0 - cr);
                if tape > 0.0 {
                    let tl = tape_color(dl, py, win, m.aa, tape_idx);
                    let tr = tape_color(dr, py, win, m.aa, tape_idx);
                    let col = [
                        (tl[0] * cl + tr[0] * cr) / (cl + cr),
                        (tl[1] * cl + tr[1] * cr) / (cl + cr),
                        (tl[2] * cl + tr[2] * cr) / (cl + cr),
                    ];
                    cv.over(i, col, cov * tape);
                }
            }
            for (is_left, (cx, cy)) in [(true, super::REEL_LEFT), (false, super::REEL_RIGHT)] {
                let (sn, cs) = if is_left { (sn_l, cs_l) } else { (sn_r, cs_r) };
                let dx = px - cx;
                let dy = py - cy;
                let d = dx.hypot(dy);
                if d > super::REEL_DISK_R + m.aa {
                    continue;
                }
                let disk = m.cov(d - super::REEL_DISK_R);
                let (dark_cov, white_cov) = reel_layers_cov(dx, dy, sn, cs, m.aa);
                if dark_cov > 0.0 {
                    cv.over(i, [36.0, 29.0, 56.0], dark_cov * disk);
                }
                if white_cov > 0.0 {
                    cv.over(i, hub_rgb(hub), white_cov * disk);
                }
            }
        }
    }
    cv
}

/// Renders the overlay crop (OVERLAY_SRC) at the scale of a full_w x full_h cassette.
/// Returns (width, height, premultiplied BGRA).
pub fn render_overlay_bgra(full_w: u32, full_h: u32, progress: f32, angle_deg: impl Into<super::ReelAngles>, tape_idx: u8, hub: u8) -> (u32, u32, Vec<u8>) {
    let (ox0, oy0, ox1, oy1) = super::OVERLAY_SRC;
    let sx = LW / full_w as f32;
    let sy = LH / full_h as f32;
    let ow = (((ox1 - ox0) / sx).round() as u32).max(1);
    let oh = (((oy1 - oy0) / sy).round() as u32).max(1);
    let cv = if full_w <= 360 {
        let raw = render_overlay_canvas(ow * 2, oh * 2, progress, angle_deg.into(), 1.15, tape_idx, hub);
        let mut down = downsample_area(&raw, ow, oh);
        let sigma = if full_w <= 180 { 0.45 } else { 0.35 };
        gaussian_soften_premul(&mut down, sigma);
        down
    } else {
        render_overlay_canvas(ow, oh, progress, angle_deg.into(), 1.0, tape_idx, hub)
    };
    (ow, oh, cv.to_premul_bgra())
}

/// Composites the overlay (tape + reels) onto a premultiplied BGRA cassette of tw x th.
pub fn composite_overlay_bgra(dst: &mut [u8], tw: u32, th: u32, progress: f32, angle_deg: impl Into<super::ReelAngles>, tape_idx: u8, hub: u8) {
    let (ow, oh, ov) = render_overlay_bgra(tw, th, progress, angle_deg.into(), tape_idx, hub);
    let sx = tw as f32 / LW;
    let sy = th as f32 / LH;
    let dx0 = (super::OVERLAY_SRC.0 * sx).round() as u32;
    let dy0 = (super::OVERLAY_SRC.1 * sy).round() as u32;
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

/// Static shell of any body model (Classic keeps its original renderer byte-for-byte).
pub fn render_model_shell_bgra(w: u32, h: u32, hue: Option<LabelStyle>, shell: CassetteShellColor, model: CassetteModel) -> Vec<u8> {
    if model == CassetteModel::Classic {
        render_shell_bgra(w, h, hue, shell)
    } else {
        cassette_models::render_model_shell(w, h, hue, shell, model).to_premul_bgra()
    }
}

/// Overlay crop rectangle (source px) for a body model.
pub fn overlay_src_for(model: CassetteModel) -> (f32, f32, f32, f32) {
    if model == CassetteModel::Classic {
        super::OVERLAY_SRC
    } else {
        cassette_models::WIDE_OVERLAY_SRC
    }
}

/// Overlay (tape + reels + model extras) for any body model.
pub fn render_model_overlay_bgra(full_w: u32, full_h: u32, progress: f32, angle_deg: impl Into<super::ReelAngles>, tape_idx: u8, model: CassetteModel, hub: u8) -> (u32, u32, Vec<u8>) {
    if model == CassetteModel::Classic {
        render_overlay_bgra(full_w, full_h, progress, angle_deg.into(), tape_idx, hub)
    } else {
        cassette_models::render_model_overlay(full_w, full_h, progress, angle_deg.into(), tape_idx, model, hub)
    }
}

/// Composites the model overlay onto a premultiplied BGRA cassette of tw x th.
pub fn composite_model_overlay_bgra(dst: &mut [u8], tw: u32, th: u32, progress: f32, angle_deg: impl Into<super::ReelAngles>, tape_idx: u8, model: CassetteModel, hub: u8) {
    if model == CassetteModel::Classic {
        composite_overlay_bgra(dst, tw, th, progress, angle_deg.into(), tape_idx, hub);
    } else {
        cassette_models::composite_model_overlay(dst, tw, th, progress, angle_deg.into(), tape_idx, model, hub);
    }
}