//! Pure geometry rules for remembering independent normal and floating window rectangles.
use super::SavedWindowRect as R;

pub fn valid(r: R) -> bool {
    r.width > 0 && r.height > 0
}

fn clamp64(v: i64, lo: i64, hi: i64) -> i64 {
    v.max(lo).min(hi.max(lo))
}

fn to_i32(v: i64) -> i32 {
    v.clamp(i32::MIN as i64, i32::MAX as i64) as i32
}

fn fit_floating(width: i32, aspect: f64, scale: f64, min_lw: i32, max_lw: i32, work: Option<R>) -> (i32, i32) {
    let aspect = if aspect.is_finite() && aspect > 0.0 { aspect } else { 1.0 };
    let min_w = ((min_lw as f64) * scale).round().max(1.0) as i32;
    let max_w = (((max_lw as f64) * scale).round() as i32).max(min_w);
    let mut w = width.max(min_w).min(max_w);
    if let Some(a) = work.filter(|a| valid(*a)) {
        let by_h = ((a.height as f64) * aspect).floor().max(1.0) as i32;
        w = w.min(a.width).min(by_h).max(1);
    }
    let h = ((w as f64) / aspect).round().max(1.0) as i32;
    (w, h)
}

/// Moves a rectangle into the monitor work area without changing its size.
pub fn move_into(r: R, work: R) -> R {
    let x = clamp64(r.x as i64, work.x as i64, work.x as i64 + work.width as i64 - r.width as i64);
    let y = clamp64(r.y as i64, work.y as i64, work.y as i64 + work.height as i64 - r.height as i64);
    R { x: to_i32(x), y: to_i32(y), ..r }
}

/// First use: minimum-width floating window centred on the normal window.
/// Later uses: saved floating position and width, with height derived from the current aspect.
pub fn floating_entry(
    normal: R,
    saved: Option<R>,
    aspect: f64,
    scale: f64,
    min_lw: i32,
    max_lw: i32,
    work: Option<R>,
) -> R {
    let saved = saved.filter(|s| valid(*s));
    let min_w = ((min_lw as f64) * scale).round().max(1.0) as i32;
    let (width, height) = fit_floating(saved.map(|s| s.width).unwrap_or(min_w), aspect, scale, min_lw, max_lw, work);
    let r = match saved {
        Some(s) => R { x: s.x, y: s.y, width, height },
        None => R {
            x: to_i32(normal.x as i64 + (normal.width as i64 - width as i64) / 2),
            y: to_i32(normal.y as i64 + (normal.height as i64 - height as i64) / 2),
            width,
            height,
        },
    };
    match work.filter(|a| valid(*a)) {
        Some(a) => move_into(r, a),
        None => r,
    }
}

/// Restores the normal window exactly. Only when its monitor is gone or the window is no longer
/// usable there is it moved back onto a visible monitor.
pub fn normal_exit(saved: R, work: Option<R>) -> R {
    let Some(a) = work.filter(|a| valid(*a)) else { return saved };
    let left = (saved.x as i64).max(a.x as i64);
    let top = (saved.y as i64).max(a.y as i64);
    let right = (saved.x as i64 + saved.width as i64).min(a.x as i64 + a.width as i64);
    let bottom = (saved.y as i64 + saved.height as i64).min(a.y as i64 + a.height as i64);
    let visible_w = right - left;
    let visible_h = bottom - top;
    // Windows can extend a few pixels beyond the work area because of invisible resize borders.
    let top_visible = saved.y as i64 >= a.y as i64 - 16
        && saved.y as i64 <= a.y as i64 + a.height as i64 - 32.min(a.height) as i64;
    if top_visible && visible_w >= saved.width.min(80) as i64 && visible_h >= saved.height.min(32) as i64 {
        saved
    } else {
        let width = saved.width.max(1).min(a.width);
        let height = saved.height.max(1).min(a.height);
        move_into(R { x: saved.x, y: saved.y, width, height }, a)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::settings::Settings;

    const CASSETTE: f64 = 1090.0 / 748.0;
    const SCREEN: R = R { x: 0, y: 0, width: 1920, height: 1040 };
    const NORMAL: R = R { x: 300, y: 150, width: 700, height: 650 };

    fn entry(saved: Option<R>, aspect: f64) -> R {
        floating_entry(NORMAL, saved, aspect, 1.0, 160, 1200, Some(SCREEN))
    }

    #[test]
    fn first_floating_entry_uses_minimum_size_and_centres() {
        let r = entry(None, CASSETTE);
        assert_eq!(r.width, 160);
        assert_eq!(r.height, (160.0 / CASSETTE).round() as i32);
        assert_eq!(r.x, NORMAL.x + (NORMAL.width - r.width) / 2);
        assert_eq!(r.y, NORMAL.y + (NORMAL.height - r.height) / 2);

        let dancer = entry(None, 0.5);
        assert_eq!((dancer.width, dancer.height), (160, 320));

        let hidpi = floating_entry(NORMAL, None, CASSETTE, 1.5, 160, 1200, Some(SCREEN));
        assert_eq!(hidpi.width, 240);
    }

    #[test]
    fn subsequent_floating_entry_restores_saved_geometry() {
        let saved = R { x: 900, y: 220, width: 420, height: (420.0 / CASSETTE).round() as i32 };
        assert_eq!(entry(Some(saved), CASSETTE), saved);
        assert_eq!(entry(Some(saved), 0.5), R { x: 900, y: 200, width: 420, height: 840 });

        let dancer = R { x: 900, y: 100, width: 250, height: 500 };
        assert_eq!(entry(Some(dancer), 0.5), dancer);
        assert_eq!(entry(Some(dancer), CASSETTE).height, (250.0 / CASSETTE).round() as i32);
    }

    #[test]
    fn floating_entry_clamps_to_screen() {
        let off = R { x: 5000, y: -300, width: 400, height: 274 };
        let r = entry(Some(off), CASSETTE);
        assert_eq!((r.x, r.y, r.width), (1520, 0, 400));

        let huge = entry(Some(R { x: 0, y: 0, width: 1200, height: 2400 }), 0.5);
        assert!(huge.width <= SCREEN.width && huge.height <= SCREEN.height);
        assert_eq!((huge.width, huge.height), (520, 1040));

        let tiny = entry(Some(R { x: 10, y: 10, width: 50, height: 30 }), CASSETTE);
        assert_eq!(tiny.width, 160);

        let left = R { x: -1280, y: -100, width: 1280, height: 900 };
        let near_edge = R { x: -1300, y: -120, width: 300, height: 400 };
        let r = floating_entry(near_edge, None, CASSETTE, 1.0, 160, 1200, Some(left));
        assert!(r.x >= left.x && r.y >= left.y);
        assert!(r.x + r.width <= left.x + left.width);
        assert!(r.y + r.height <= left.y + left.height);

        let extreme = entry(Some(R { x: i32::MAX, y: i32::MIN, width: i32::MAX, height: i32::MAX }), CASSETTE);
        assert!(extreme.x >= 0 && extreme.x + extreme.width <= SCREEN.width);
        assert!(extreme.y >= 0 && extreme.y + extreme.height <= SCREEN.height);
    }

    #[test]
    fn exiting_floating_restores_normal_geometry_exactly() {
        let mut s = Settings::default();
        s.set_normal_geometry(NORMAL, false);
        let f = entry(s.saved_floating_rect(), CASSETTE);
        s.set_floating_geometry(f);
        let moved = R { x: 1200, y: 700, ..f };
        s.set_floating_geometry(moved);

        let saved: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(normal_exit(saved.saved_window_rect().unwrap(), Some(SCREEN)), NORMAL);
        assert_eq!(saved.saved_floating_rect(), Some(moved));

        let off = R { x: -2000, y: 2000, width: 700, height: 650 };
        assert_eq!(normal_exit(off, Some(SCREEN)), R { x: 0, y: 390, width: 700, height: 650 });

        let border = R { x: -7, y: -7, width: 700, height: 650 };
        assert_eq!(normal_exit(border, Some(SCREEN)), border);
    }

    #[test]
    fn window_geometry_serde_defaults_and_maximized_state() {
        let old: Settings = serde_json::from_str(
            r#"{"window_mode":"FloatingCassette","window_x":300,"window_y":150,"window_width":700,"window_height":650}"#,
        ).unwrap();
        assert_eq!(old.saved_floating_rect(), None);
        assert!(!old.window_maximized);
        assert_eq!(entry(old.saved_floating_rect(), CASSETTE).width, 160);
        assert_eq!(old.saved_window_rect(), Some(NORMAL));

        let empty: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(empty.saved_floating_rect(), None);
        assert!(!empty.window_maximized);

        let legacy: Settings = serde_json::from_str(
            r#"{"floating_x":800,"floating_y":200,"floating_width":420,"floating_height":288}"#,
        ).unwrap();
        assert_eq!(legacy.saved_floating_rect(), Some(R { x: 800, y: 200, width: 420, height: 288 }));

        let mut s = old;
        s.set_normal_geometry(NORMAL, true);
        s.set_floating_geometry(entry(None, CASSETTE));
        let back: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert!(back.window_maximized);
        assert_eq!(back.saved_window_rect(), Some(NORMAL));
        assert_eq!(back.saved_floating_rect(), s.saved_floating_rect());
    }
}
