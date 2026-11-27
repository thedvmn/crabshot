use std::ops::{Add, Neg, Sub};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

impl Point {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    pub fn distance(self, other: Point) -> f32 {
        (self - other).length()
    }

    pub fn length(self) -> f32 {
        self.x.hypot(self.y)
    }

    pub fn scale(self, factor: f32) -> Point {
        Point::new(self.x * factor, self.y * factor)
    }

    pub fn distance_to_segment(self, a: Point, b: Point) -> f32 {
        let ab = b - a;
        let len_sq = ab.x * ab.x + ab.y * ab.y;
        if len_sq == 0.0 {
            return self.distance(a);
        }
        let t = (((self.x - a.x) * ab.x + (self.y - a.y) * ab.y) / len_sq).clamp(0.0, 1.0);
        self.distance(a + ab.scale(t))
    }
}

impl Add for Point {
    type Output = Point;
    fn add(self, rhs: Point) -> Point {
        Point::new(self.x + rhs.x, self.y + rhs.y)
    }
}

impl Sub for Point {
    type Output = Point;
    fn sub(self, rhs: Point) -> Point {
        Point::new(self.x - rhs.x, self.y - rhs.y)
    }
}

impl Neg for Point {
    type Output = Point;
    fn neg(self) -> Point {
        Point::new(-self.x, -self.y)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Size {
    pub width: f32,
    pub height: f32,
}

impl Size {
    pub const fn new(width: f32, height: f32) -> Self {
        Self { width, height }
    }
}

/// Axis-aligned rectangle; always normalized (non-negative size).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub origin: Point,
    pub size: Size,
}

impl Rect {
    pub fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self::from_points(Point::new(x, y), Point::new(x + width, y + height))
    }

    pub fn from_origin_size(origin: Point, size: Size) -> Self {
        Self::new(origin.x, origin.y, size.width, size.height)
    }

    pub fn from_points(a: Point, b: Point) -> Self {
        let origin = Point::new(a.x.min(b.x), a.y.min(b.y));
        Self {
            origin,
            size: Size::new((a.x - b.x).abs(), (a.y - b.y).abs()),
        }
    }

    pub fn left(&self) -> f32 {
        self.origin.x
    }

    pub fn top(&self) -> f32 {
        self.origin.y
    }

    pub fn right(&self) -> f32 {
        self.origin.x + self.size.width
    }

    pub fn bottom(&self) -> f32 {
        self.origin.y + self.size.height
    }

    pub fn center(&self) -> Point {
        Point::new(
            self.origin.x + self.size.width / 2.0,
            self.origin.y + self.size.height / 2.0,
        )
    }

    pub fn top_left(&self) -> Point {
        self.origin
    }

    pub fn bottom_right(&self) -> Point {
        Point::new(self.right(), self.bottom())
    }

    pub fn is_empty(&self) -> bool {
        self.size.width <= 0.0 || self.size.height <= 0.0
    }

    pub fn area(&self) -> f32 {
        self.size.width * self.size.height
    }

    /// Inclusive on all edges, so points on a border count as inside.
    pub fn contains(&self, p: Point) -> bool {
        p.x >= self.left() && p.x <= self.right() && p.y >= self.top() && p.y <= self.bottom()
    }

    pub fn contains_rect(&self, other: &Rect) -> bool {
        other.left() >= self.left()
            && other.right() <= self.right()
            && other.top() >= self.top()
            && other.bottom() <= self.bottom()
    }

    /// True only when the overlap has positive area.
    pub fn intersects(&self, other: &Rect) -> bool {
        self.left() < other.right()
            && other.left() < self.right()
            && self.top() < other.bottom()
            && other.top() < self.bottom()
    }

    pub fn intersection(&self, other: &Rect) -> Option<Rect> {
        self.intersects(other).then(|| {
            Rect::from_points(
                Point::new(self.left().max(other.left()), self.top().max(other.top())),
                Point::new(
                    self.right().min(other.right()),
                    self.bottom().min(other.bottom()),
                ),
            )
        })
    }

    pub fn union(&self, other: &Rect) -> Rect {
        Rect::from_points(
            Point::new(self.left().min(other.left()), self.top().min(other.top())),
            Point::new(
                self.right().max(other.right()),
                self.bottom().max(other.bottom()),
            ),
        )
    }

    pub fn translate(&self, delta: Point) -> Rect {
        Rect {
            origin: self.origin + delta,
            size: self.size,
        }
    }

    /// Grows the rect by `amount` on every side (shrinks when negative, never below zero size).
    pub fn inflate(&self, amount: f32) -> Rect {
        let width = (self.size.width + 2.0 * amount).max(0.0);
        let height = (self.size.height + 2.0 * amount).max(0.0);
        let center = self.center();
        Rect {
            origin: Point::new(center.x - width / 2.0, center.y - height / 2.0),
            size: Size::new(width, height),
        }
    }

    pub fn clamp_point(&self, p: Point) -> Point {
        Point::new(
            p.x.clamp(self.left(), self.right()),
            p.y.clamp(self.top(), self.bottom()),
        )
    }

    /// Moves the rect fully inside `bounds`; if it is larger than `bounds` on an axis,
    /// it aligns to the leading edge on that axis.
    pub fn moved_within(&self, bounds: &Rect) -> Rect {
        let fit = |pos: f32, len: f32, lo: f32, hi: f32| {
            if len >= hi - lo {
                lo
            } else {
                pos.clamp(lo, hi - len)
            }
        };
        Rect {
            origin: Point::new(
                fit(self.left(), self.size.width, bounds.left(), bounds.right()),
                fit(self.top(), self.size.height, bounds.top(), bounds.bottom()),
            ),
            size: self.size,
        }
    }

    /// Distance from `p` to the rectangle's outline (zero on the border).
    pub fn distance_to_border(&self, p: Point) -> f32 {
        if self.contains(p) {
            (p.x - self.left())
                .min(self.right() - p.x)
                .min(p.y - self.top())
                .min(self.bottom() - p.y)
        } else {
            p.distance(self.clamp_point(p))
        }
    }

    pub fn scale(&self, factor: f32) -> Rect {
        Rect {
            origin: self.origin.scale(factor),
            size: Size::new(self.size.width * factor, self.size.height * factor),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_points_normalizes_any_drag_direction() {
        let a = Rect::from_points(Point::new(10.0, 20.0), Point::new(4.0, 2.0));
        assert_eq!(a, Rect::new(4.0, 2.0, 6.0, 18.0));
        assert_eq!(
            Rect::new(10.0, 10.0, -5.0, -5.0),
            Rect::new(5.0, 5.0, 5.0, 5.0)
        );
    }

    #[test]
    fn intersection_requires_positive_area() {
        let a = Rect::new(0.0, 0.0, 10.0, 10.0);
        assert_eq!(a.intersection(&Rect::new(10.0, 0.0, 5.0, 5.0)), None);
        assert_eq!(
            a.intersection(&Rect::new(5.0, 5.0, 10.0, 10.0)),
            Some(Rect::new(5.0, 5.0, 5.0, 5.0))
        );
    }

    #[test]
    fn moved_within_clamps_and_aligns_oversized() {
        let bounds = Rect::new(0.0, 0.0, 100.0, 100.0);
        assert_eq!(
            Rect::new(90.0, -5.0, 20.0, 20.0).moved_within(&bounds),
            Rect::new(80.0, 0.0, 20.0, 20.0)
        );
        assert_eq!(
            Rect::new(30.0, 30.0, 150.0, 10.0).moved_within(&bounds),
            Rect::new(0.0, 30.0, 150.0, 10.0)
        );
    }

    #[test]
    fn distance_to_border_inside_and_outside() {
        let r = Rect::new(0.0, 0.0, 10.0, 10.0);
        assert_eq!(r.distance_to_border(Point::new(2.0, 5.0)), 2.0);
        assert_eq!(r.distance_to_border(Point::new(13.0, 14.0)), 5.0);
        assert_eq!(r.distance_to_border(Point::new(10.0, 3.0)), 0.0);
    }

    #[test]
    fn segment_distance_clamps_to_endpoints() {
        let (a, b) = (Point::new(0.0, 0.0), Point::new(10.0, 0.0));
        assert_eq!(Point::new(5.0, 3.0).distance_to_segment(a, b), 3.0);
        assert_eq!(Point::new(-4.0, 3.0).distance_to_segment(a, b), 5.0);
        assert_eq!(Point::new(1.0, 1.0).distance_to_segment(a, a), 2f32.sqrt());
    }

    #[test]
    fn inflate_never_goes_negative() {
        let r = Rect::new(0.0, 0.0, 4.0, 2.0).inflate(-3.0);
        assert_eq!(r.size, Size::new(0.0, 0.0));
        assert_eq!(r.center(), Point::new(2.0, 1.0));
    }
}
