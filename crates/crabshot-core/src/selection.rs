//! Selection rectangles from pointer positions. A pointer position identifies the pixel
//! under it, so selections cover whole pixels and include the one under the cursor;
//! otherwise a 1920-pixel-wide screen could only ever yield 1919.

use crate::{
    document::Handle,
    geometry::{Point, Rect},
};

/// The selection made by pressing at `anchor` and dragging to `pointer`.
pub fn drag_out(anchor: Point, pointer: Point) -> Rect {
    let (left, right) = span(anchor.x, pointer.x);
    let (top, bottom) = span(anchor.y, pointer.y);
    Rect::from_points(Point::new(left, top), Point::new(right, bottom))
}

/// Like [`drag_out`], but square: the side follows the longer axis of the drag, and the
/// square shrinks rather than leaving `bounds`, so it never gets clipped into a rectangle.
pub fn drag_out_square(anchor: Point, pointer: Point, bounds: &Rect) -> Rect {
    let (ax, ay) = (anchor.x.floor(), anchor.y.floor());
    let (dx, dy) = (pointer.x.floor() - ax, pointer.y.floor() - ay);
    let (sx, sy) = (dx.signum_or_one(), dy.signum_or_one());
    // Pixels available from the anchor's pixel to the edge, in each chosen direction.
    let room_x = if sx > 0.0 {
        bounds.right() - ax
    } else {
        ax + 1.0 - bounds.left()
    };
    let room_y = if sy > 0.0 {
        bounds.bottom() - ay
    } else {
        ay + 1.0 - bounds.top()
    };
    let side = (dx.abs().max(dy.abs()) + 1.0)
        .min(room_x)
        .min(room_y)
        .max(1.0);
    let x = if sx > 0.0 { ax } else { ax + 1.0 - side };
    let y = if sy > 0.0 { ay } else { ay + 1.0 - side };
    Rect::new(x, y, side, side)
}

trait SignumOrOne {
    fn signum_or_one(self) -> f32;
}

impl SignumOrOne for f32 {
    fn signum_or_one(self) -> f32 {
        if self < 0.0 { -1.0 } else { 1.0 }
    }
}

/// `original` with `handle` dragged to `pointer`; the opposite edges stay where they are.
pub fn resize(original: &Rect, handle: Handle, pointer: Point) -> Rect {
    use Handle::*;
    let (mut left, mut right) = (original.left(), original.right());
    let (mut top, mut bottom) = (original.top(), original.bottom());
    match handle {
        Left | TopLeft | BottomLeft => (left, right) = edge(original.right(), pointer.x),
        Right | TopRight | BottomRight => (left, right) = edge(original.left(), pointer.x),
        _ => {}
    }
    match handle {
        Top | TopLeft | TopRight => (top, bottom) = edge(original.bottom(), pointer.y),
        Bottom | BottomLeft | BottomRight => (top, bottom) = edge(original.top(), pointer.y),
        _ => {}
    }
    Rect::from_points(Point::new(left, top), Point::new(right, bottom))
}

fn span(a: f32, b: f32) -> (f32, f32) {
    (a.min(b).floor(), a.max(b).floor() + 1.0)
}

/// The extent between a fixed edge and the pixel under the pointer.
fn edge(fixed: f32, pointer: f32) -> (f32, f32) {
    if pointer < fixed {
        (pointer.floor(), fixed)
    } else {
        (fixed, pointer.floor() + 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dragging_corner_to_corner_selects_every_pixel() {
        let full = drag_out(Point::new(0.0, 0.0), Point::new(1919.0, 1079.0));
        assert_eq!(full, Rect::new(0.0, 0.0, 1920.0, 1080.0));
        let reversed = drag_out(Point::new(1919.4, 1079.9), Point::new(0.2, 0.0));
        assert_eq!(reversed, full);
    }

    #[test]
    fn a_drag_within_one_pixel_selects_that_pixel() {
        let r = drag_out(Point::new(10.2, 20.7), Point::new(10.9, 20.1));
        assert_eq!(r, Rect::new(10.0, 20.0, 1.0, 1.0));
    }

    const SCREEN: Rect = Rect {
        origin: Point::new(0.0, 0.0),
        size: crate::geometry::Size::new(1920.0, 1080.0),
    };

    #[test]
    fn square_follows_the_longer_axis_in_every_direction() {
        let anchor = Point::new(500.4, 400.7);
        assert_eq!(
            drag_out_square(anchor, Point::new(699.0, 450.0), &SCREEN),
            Rect::new(500.0, 400.0, 200.0, 200.0)
        );
        assert_eq!(
            drag_out_square(anchor, Point::new(450.0, 201.0), &SCREEN),
            Rect::new(301.0, 201.0, 200.0, 200.0)
        );
        assert_eq!(
            drag_out_square(anchor, Point::new(500.9, 400.1), &SCREEN),
            Rect::new(500.0, 400.0, 1.0, 1.0)
        );
    }

    #[test]
    fn square_shrinks_to_stay_on_screen() {
        // Dragging far right from near the bottom edge: only 80 pixels of height remain.
        let r = drag_out_square(
            Point::new(1000.0, 1000.0),
            Point::new(1600.0, 1079.0),
            &SCREEN,
        );
        assert_eq!(r, Rect::new(1000.0, 1000.0, 80.0, 80.0));
        let r = drag_out_square(Point::new(30.0, 500.0), Point::new(-200.0, 100.0), &SCREEN);
        assert_eq!(r, Rect::new(0.0, 470.0, 31.0, 31.0));
    }

    #[test]
    fn resizing_to_the_last_pixel_reaches_the_screen_edge() {
        let sel = Rect::new(100.0, 100.0, 200.0, 200.0);
        let r = resize(&sel, Handle::BottomRight, Point::new(1919.0, 1079.0));
        assert_eq!(r, Rect::new(100.0, 100.0, 1820.0, 980.0));
        let l = resize(&sel, Handle::TopLeft, Point::new(0.0, 0.0));
        assert_eq!(l, Rect::new(0.0, 0.0, 300.0, 300.0));
    }

    #[test]
    fn resizing_one_edge_leaves_the_others_alone_and_can_flip() {
        let sel = Rect::new(100.0, 100.0, 200.0, 200.0);
        assert_eq!(
            resize(&sel, Handle::Right, Point::new(149.5, 999.0)),
            Rect::new(100.0, 100.0, 50.0, 200.0)
        );
        assert_eq!(
            resize(&sel, Handle::Right, Point::new(40.0, 0.0)),
            Rect::new(40.0, 100.0, 60.0, 200.0)
        );
    }
}
