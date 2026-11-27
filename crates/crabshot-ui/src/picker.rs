//! The draggable controls of the options panel: sliders and the colour wheel.

use std::sync::{Arc, OnceLock};

use crabshot_core::{
    document::Color,
    geometry::{Point, Rect},
};
use gpui::{
    App, Bounds, Canvas, Corners, CursorStyle, DispatchPhase, Entity, Hitbox, HitboxBehavior, Hsla,
    MouseButton, MouseDownEvent, Pixels, RenderImage, Window, black, canvas, fill, point, px, size,
};
use image::{Frame, Rgba, RgbaImage};

use crate::{
    session::{Control, Session},
    theme,
};

/// Knob radius; a slider's value runs between its bounds inset by this much.
pub const SLIDER_KNOB: f32 = 6.0;

/// Hue by angle and saturation by radius at full brightness. Drawn square; the caller
/// clips it to a circle and darkens it for the current brightness.
fn wheel_image() -> Arc<RenderImage> {
    static IMAGE: OnceLock<Arc<RenderImage>> = OnceLock::new();
    IMAGE
        .get_or_init(|| {
            const SIZE: u32 = 192;
            let half = SIZE as f32 / 2.0;
            let buffer = RgbaImage::from_fn(SIZE, SIZE, |x, y| {
                let (dx, dy) = (x as f32 + 0.5 - half, y as f32 + 0.5 - half);
                let saturation = (dx.hypot(dy) / half).min(1.0);
                let c = Color::from_hsv(dy.atan2(dx).to_degrees(), saturation, 1.0);
                // GPUI images are BGRA.
                Rgba([c.b, c.g, c.r, 0xff])
            });
            Arc::new(RenderImage::new(vec![Frame::new(buffer)]))
        })
        .clone()
}

/// Starts a control drag when the element is pressed. `monitor` is the window's origin in
/// global logical pixels.
fn start_drag_on_press(
    window: &mut Window,
    hitbox: Hitbox,
    bounds: Bounds<Pixels>,
    control: Control,
    session: Entity<Session>,
    monitor: Point,
) {
    window.set_cursor_style(CursorStyle::PointingHand, &hitbox);
    window.on_mouse_event(move |e: &MouseDownEvent, phase, window, cx: &mut App| {
        if phase == DispatchPhase::Bubble
            && e.button == MouseButton::Left
            && hitbox.is_hovered(window)
        {
            let global =
                |p: gpui::Point<Pixels>| Point::new(f32::from(p.x), f32::from(p.y)) + monitor;
            let origin = global(bounds.origin);
            let rect = Rect::new(
                origin.x,
                origin.y,
                f32::from(bounds.size.width),
                f32::from(bounds.size.height),
            );
            session.update(cx, |s, cx| {
                s.begin_control_drag(control, rect, global(e.position), cx)
            });
            cx.stop_propagation();
        }
    });
}

/// A horizontal slider showing `value` (0 at the left, 1 at the right).
pub fn slider(
    control: Control,
    value: f32,
    filled: impl Into<Hsla>,
    session: &Entity<Session>,
    monitor: Point,
) -> Canvas<Hitbox> {
    let session = session.clone();
    let filled = filled.into();
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |bounds, hitbox: Hitbox, window, _| {
            let knob = px(SLIDER_KNOB);
            let (left, right) = (bounds.left() + knob, bounds.right() - knob);
            let middle = bounds.center().y;
            let at = left + (right - left) * value.clamp(0.0, 1.0);
            let track = |from: Pixels, to: Pixels| {
                Bounds::new(point(from, middle - px(2.0)), size(to - from, px(4.0)))
            };
            window.paint_quad(
                fill(
                    track(left - px(2.0), right + px(2.0)),
                    theme::surface_hover(),
                )
                .corner_radii(px(2.0)),
            );
            window.paint_quad(fill(track(left - px(2.0), at), filled).corner_radii(px(2.0)));
            window.paint_quad(
                fill(
                    Bounds::new(
                        point(at - knob, middle - knob),
                        size(knob * 2.0, knob * 2.0),
                    ),
                    theme::knob(),
                )
                .corner_radii(knob)
                .border_widths(px(1.0))
                .border_color(theme::border()),
            );
            start_drag_on_press(window, hitbox, bounds, control, session, monitor);
        },
    )
}

/// The hue/saturation wheel with a marker at the current colour.
pub fn wheel(
    control: Control,
    (hue, saturation, value): (f32, f32, f32),
    session: &Entity<Session>,
    monitor: Point,
) -> Canvas<Hitbox> {
    let session = session.clone();
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |bounds, hitbox: Hitbox, window, _| {
            let radius = bounds.size.width / 2.0;
            window
                .paint_image(
                    bounds,
                    bounds,
                    Corners::all(radius),
                    wheel_image(),
                    0,
                    false,
                )
                .ok();
            window.paint_quad(fill(bounds, black().opacity(1.0 - value)).corner_radii(radius));

            let angle = hue.to_radians();
            let center = bounds.center();
            let at = point(
                center.x + radius * (angle.cos() * saturation),
                center.y + radius * (angle.sin() * saturation),
            );
            let ring = |r: Pixels| Bounds::new(point(at.x - r, at.y - r), size(r * 2.0, r * 2.0));
            window.paint_quad(fill(ring(px(6.0)), black().opacity(0.6)).corner_radii(px(6.0)));
            window.paint_quad(
                fill(
                    ring(px(5.0)),
                    theme::color(Color::from_hsv(hue, saturation, value)),
                )
                .corner_radii(px(5.0))
                .border_widths(px(1.5))
                .border_color(theme::accent_fg()),
            );
            start_drag_on_press(window, hitbox, bounds, control, session, monitor);
        },
    )
}
