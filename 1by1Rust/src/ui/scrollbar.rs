//! Theme-aware vertical scrollbars for scrollable GPUI containers.
//!
//! A scrollbar is an overlay pinned to the right edge of its container. It is only drawn when
//! the content overflows the viewport (as measured by the container's scroll handle on the
//! previous frame). The thumb can be dragged, clicking the track jumps there, and the mouse
//! wheel keeps working as before.

use crate::ui::theme::Theme;
use gpui::{
    AnyElement, Bounds, Context, MouseButton, MouseDownEvent, Pixels, ScrollHandle, UniformListScrollHandle, Window,
    canvas, div, point, prelude::*, px, relative, rems,
};
use std::cell::Cell;
use std::rc::Rc;

/// Width of the scrollbar strip, in rem.
pub const BAR_WIDTH_REM: f32 = 0.625;
/// Smallest thumb height, in rem.
pub const MIN_THUMB_REM: f32 = 1.5;
/// Ignore sub-pixel overflow (layout rounding) when deciding whether to show the bar.
const OVERFLOW_EPSILON: f32 = 1.0;

/// Scroll metrics in pixels, with the offset as a positive distance scrolled down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollMetrics {
    pub viewport: f32,
    pub content: f32,
    pub offset: f32,
}

impl ScrollMetrics {
    pub fn new(viewport: f32, max_offset: f32, offset: f32) -> Self {
        let viewport = viewport.max(0.0);
        let max_offset = max_offset.max(0.0);
        Self { viewport, content: viewport + max_offset, offset: offset.clamp(0.0, max_offset) }
    }

    /// Reads metrics from a ScrollHandle. GPUI stores offsets as negative values going down.
    pub fn from_handle(handle: &ScrollHandle) -> Self {
        let viewport: f32 = handle.bounds().size.height.into();
        let max: f32 = handle.max_offset().y.into();
        let off: f32 = handle.offset().y.into();
        Self::new(viewport, max, -off)
    }

    pub fn from_uniform(handle: &UniformListScrollHandle) -> Self {
        let base = handle.0.borrow().base_handle.clone();
        Self::from_handle(&base)
    }

    pub fn max_offset(&self) -> f32 {
        (self.content - self.viewport).max(0.0)
    }

    /// The bar is shown only when the content is taller than the viewport.
    pub fn overflows(&self) -> bool {
        self.viewport > 0.0 && self.max_offset() > OVERFLOW_EPSILON
    }

    /// Thumb height: proportional to the visible fraction, never below min_thumb.
    pub fn thumb_height(&self, min_thumb: f32) -> f32 {
        if self.content <= 0.0 {
            return self.viewport;
        }
        let h = self.viewport * self.viewport / self.content;
        h.max(min_thumb.min(self.viewport)).min(self.viewport)
    }

    /// Distance from the top of the track to the top of the thumb.
    pub fn thumb_top(&self, min_thumb: f32) -> f32 {
        let max = self.max_offset();
        if max <= 0.0 {
            return 0.0;
        }
        let travel = (self.viewport - self.thumb_height(min_thumb)).max(0.0);
        (self.offset / max).clamp(0.0, 1.0) * travel
    }

    /// Inverse of thumb_top: scroll offset for a thumb whose top is at y.
    pub fn offset_for_thumb_top(&self, y: f32, min_thumb: f32) -> f32 {
        let travel = (self.viewport - self.thumb_height(min_thumb)).max(0.0);
        if travel <= 0.0 {
            return 0.0;
        }
        (y / travel).clamp(0.0, 1.0) * self.max_offset()
    }

    /// Grab offset inside the thumb when pressing at track position y; if the press is on the
    /// track outside the thumb, the thumb is centred on the press.
    pub fn grab_offset(&self, y: f32, min_thumb: f32) -> f32 {
        let top = self.thumb_top(min_thumb);
        let h = self.thumb_height(min_thumb);
        if y >= top && y <= top + h { y - top } else { h / 2.0 }
    }
}

/// Minimum thumb height in px for the current zoom (rem size).
pub fn min_thumb_px(rem_size: f32) -> f32 {
    MIN_THUMB_REM * rem_size
}

/// Writes a positive scroll distance (clamped) into a handle, keeping the horizontal offset.
pub fn set_handle_offset(handle: &ScrollHandle, offset: f32) {
    let max: f32 = handle.max_offset().y.into();
    let cur = handle.offset();
    handle.set_offset(point(cur.x, px(-offset.clamp(0.0, max.max(0.0)))));
}

pub fn set_uniform_offset(handle: &UniformListScrollHandle, offset: f32) {
    let base = handle.0.borrow().base_handle.clone();
    set_handle_offset(&base, offset);
}

/// Which scrollable area a scrollbar controls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScrollTarget {
    List,
    SettingsContent,
    SettingsSidebar,
    EqPanel,
    FontDropdown,
    Details,
}

/// An in-progress thumb drag.
#[derive(Clone, Copy, Debug)]
pub struct ScrollDrag {
    pub target: ScrollTarget,
    /// Pointer distance from the top of the thumb when the drag started.
    pub grab: f32,
}

/// Draws the scrollbar overlay for a container. Returns None when everything fits.
/// Thumb geometry is expressed as fractions of the track, so it scales with ui_zoom.
/// on_press receives the pointer's y within the track and the minimum thumb height in px.
pub fn vertical_scrollbar<V: 'static>(
    id: &'static str,
    metrics: ScrollMetrics,
    track_bounds: Rc<Cell<Bounds<Pixels>>>,
    theme: Theme,
    dragging: bool,
    cx: &mut Context<V>,
    on_press: impl Fn(&mut V, f32, f32, &mut Context<V>) + 'static,
) -> Option<AnyElement> {
    if !metrics.overflows() {
        return None;
    }
    let bounds_for_canvas = track_bounds.clone();
    // Use the default rem for the fraction estimate; the ratio is independent of zoom because
    // both thumb and viewport scale together, except for the minimum thumb which is in rem.
    let min_thumb = MIN_THUMB_REM * 16.0;
    let thumb_h = metrics.thumb_height(min_thumb);
    let thumb_top = metrics.thumb_top(min_thumb);
    let top_frac = (thumb_top / metrics.viewport).clamp(0.0, 1.0);
    let h_frac = (thumb_h / metrics.viewport).clamp(0.0, 1.0);

    let thumb_color = if dragging { theme.accent.opacity(0.85) } else { theme.fg.opacity(0.32) };
    let hover_color = if dragging { theme.accent.opacity(0.85) } else { theme.fg.opacity(0.5) };

    Some(
        div()
            .id(id)
            .absolute()
            .top_0()
            .bottom_0()
            .right_0()
            .w(rems(BAR_WIDTH_REM))
            .rounded_full()
            .bg(theme.fg.opacity(0.05))
            .occlude()
            .child(
                canvas(move |b, _, _| bounds_for_canvas.set(b), |_, _, _, _| {})
                    .absolute()
                    .size_full(),
            )
            .child(
                div()
                    .absolute()
                    .top(relative(top_frac))
                    .h(relative(h_frac))
                    .left(rems(0.125))
                    .right(rems(0.125))
                    .rounded_full()
                    .bg(thumb_color)
                    .hover(move |s| s.bg(hover_color)),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseDownEvent, window: &mut Window, cx| {
                    let b = track_bounds.get();
                    let y: f32 = (ev.position.y - b.origin.y).into();
                    let rem: f32 = window.rem_size().into();
                    on_press(this, y, min_thumb_px(rem), cx);
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidden_when_content_fits_and_shown_when_it_overflows() {
        assert!(!ScrollMetrics::new(400.0, 0.0, 0.0).overflows());
        assert!(!ScrollMetrics::new(400.0, 0.5, 0.0).overflows()); // rounding noise
        assert!(ScrollMetrics::new(400.0, 50.0, 0.0).overflows());
        assert!(!ScrollMetrics::new(0.0, 50.0, 0.0).overflows()); // not laid out yet
    }

    #[test]
    fn thumb_size_is_proportional_with_a_minimum() {
        // content twice the viewport -> thumb is half the track
        let m = ScrollMetrics::new(400.0, 400.0, 0.0);
        assert!((m.thumb_height(24.0) - 200.0).abs() < 0.01);
        // very long content -> clamped to the minimum
        let long = ScrollMetrics::new(400.0, 40_000.0, 0.0);
        assert!((long.thumb_height(24.0) - 24.0).abs() < 0.01);
        // minimum never exceeds the viewport
        let tiny = ScrollMetrics::new(10.0, 1000.0, 0.0);
        assert!(tiny.thumb_height(24.0) <= 10.0);
        // fitting content -> thumb fills the track
        let fit = ScrollMetrics::new(400.0, 0.0, 0.0);
        assert!((fit.thumb_height(24.0) - 400.0).abs() < 0.01);
    }

    #[test]
    fn thumb_position_maps_to_offset_and_back() {
        let m = ScrollMetrics::new(400.0, 600.0, 0.0);
        assert_eq!(m.thumb_top(24.0), 0.0);
        let end = ScrollMetrics::new(400.0, 600.0, 600.0);
        let travel = 400.0 - end.thumb_height(24.0);
        assert!((end.thumb_top(24.0) - travel).abs() < 0.01);

        for off in [0.0, 75.0, 300.0, 599.0, 600.0] {
            let m = ScrollMetrics::new(400.0, 600.0, off);
            let back = m.offset_for_thumb_top(m.thumb_top(24.0), 24.0);
            assert!((back - off).abs() < 0.01, "{off} -> {back}");
        }
        // dragging beyond the track clamps
        assert_eq!(m.offset_for_thumb_top(-50.0, 24.0), 0.0);
        assert!((m.offset_for_thumb_top(10_000.0, 24.0) - 600.0).abs() < 0.01);
    }

    #[test]
    fn offsets_are_clamped_to_the_scrollable_range() {
        let m = ScrollMetrics::new(400.0, 100.0, 500.0);
        assert_eq!(m.offset, 100.0);
        let m = ScrollMetrics::new(400.0, 100.0, -20.0);
        assert_eq!(m.offset, 0.0);
        let m = ScrollMetrics::new(400.0, -5.0, 10.0);
        assert_eq!(m.max_offset(), 0.0);
    }

    #[test]
    fn grab_offset_keeps_pointer_inside_thumb_or_centres_on_track_click() {
        let m = ScrollMetrics::new(400.0, 400.0, 0.0); // thumb 0..200
        assert_eq!(m.grab_offset(50.0, 24.0), 50.0);
        assert_eq!(m.grab_offset(300.0, 24.0), 100.0);
    }
}
