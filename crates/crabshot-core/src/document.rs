use crate::geometry::{Point, Rect, Size};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const fn rgb(hex: u32) -> Self {
        Self {
            r: (hex >> 16) as u8,
            g: (hex >> 8) as u8,
            b: hex as u8,
            a: 0xff,
        }
    }

    pub const fn with_alpha(self, a: u8) -> Self {
        Self { a, ..self }
    }

    /// `#RRGGBB`. Opacity is separate from the notation.
    pub fn to_hex(self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }

    /// Parses `#RGB` or `#RRGGBB` (the `#` is optional) as an opaque colour.
    pub fn from_hex(text: &str) -> Option<Self> {
        let text = text.trim();
        let hex = text.strip_prefix('#').unwrap_or(text);
        let digits: Vec<u8> = hex
            .chars()
            .map(|c| c.to_digit(16).map(|d| d as u8))
            .collect::<Option<_>>()?;
        let channel: Vec<u8> = match digits.len() {
            3 => digits.iter().map(|d| d * 17).collect(),
            6 => digits.chunks(2).map(|d| d[0] * 16 + d[1]).collect(),
            _ => return None,
        };
        Some(Self {
            r: channel[0],
            g: channel[1],
            b: channel[2],
            a: 0xff,
        })
    }

    /// Hue in degrees, saturation and value from 0 to 1; the result is opaque.
    pub fn from_hsv(h: f32, s: f32, v: f32) -> Self {
        let (s, v) = (s.clamp(0.0, 1.0), v.clamp(0.0, 1.0));
        let h = h.rem_euclid(360.0) / 60.0;
        let c = v * s;
        let x = c * (1.0 - (h % 2.0 - 1.0).abs());
        let (r, g, b) = match h as u32 {
            0 => (c, x, 0.0),
            1 => (x, c, 0.0),
            2 => (0.0, c, x),
            3 => (0.0, x, c),
            4 => (x, 0.0, c),
            _ => (c, 0.0, x),
        };
        let byte = |channel: f32| ((channel + v - c) * 255.0).round() as u8;
        Self {
            r: byte(r),
            g: byte(g),
            b: byte(b),
            a: 0xff,
        }
    }

    /// (hue in degrees, saturation, value). Hue is 0 for greys.
    pub fn to_hsv(self) -> (f32, f32, f32) {
        let [r, g, b] = [self.r, self.g, self.b].map(|c| c as f32 / 255.0);
        let max = r.max(g).max(b);
        let delta = max - r.min(g).min(b);
        let hue = if delta == 0.0 {
            0.0
        } else if max == r {
            60.0 * ((g - b) / delta).rem_euclid(6.0)
        } else if max == g {
            60.0 * ((b - r) / delta + 2.0)
        } else {
            60.0 * ((r - g) / delta + 4.0)
        };
        (hue, if max == 0.0 { 0.0 } else { delta / max }, max)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stroke {
    pub color: Color,
    pub width: f32,
}

/// Stroke, fill, or both. A shape with neither is treated as stroke-only for hit-testing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Outline {
    pub stroke: Option<Stroke>,
    pub fill: Option<Color>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LineStyle {
    pub stroke: Stroke,
    pub dashed: bool,
    pub arrow_start: bool,
    pub arrow_end: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextStyle {
    pub color: Color,
    pub font_size: f32,
    pub background: Option<Color>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StrokePattern {
    #[default]
    Solid,
    Dashed,
    Dotted,
}

/// A pen or highlighter stroke.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FreehandStyle {
    pub stroke: Stroke,
    pub pattern: StrokePattern,
    pub highlighter: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepShape {
    Circle,
    Square,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StepStyle {
    pub diameter: f32,
    pub fill: Color,
    pub text: Color,
    pub shape: StepShape,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ShapeKind {
    Rect {
        rect: Rect,
        outline: Outline,
    },
    Ellipse {
        rect: Rect,
        outline: Outline,
    },
    Line {
        from: Point,
        to: Point,
        style: LineStyle,
    },
    Freehand {
        /// The pointer's path, smoothed when drawn.
        points: Vec<Point>,
        style: FreehandStyle,
    },
    Text {
        origin: Point,
        /// Laid-out size, measured by the renderer whenever the content or style changes.
        extent: Size,
        content: String,
        style: TextStyle,
    },
    Blur {
        rect: Rect,
        radius: f32,
    },
    Obfuscate {
        rect: Rect,
        block_size: f32,
        seed: u64,
    },
    Step {
        center: Point,
        style: StepStyle,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ShapeId(u64);

#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    pub id: ShapeId,
    pub kind: ShapeKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Handle {
    TopLeft,
    Top,
    TopRight,
    Right,
    BottomRight,
    Bottom,
    BottomLeft,
    Left,
    LineStart,
    LineEnd,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HitPart {
    Body,
    Handle(Handle),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hit {
    pub id: ShapeId,
    pub part: HitPart,
}

pub fn arrow_head_length(stroke_width: f32) -> f32 {
    (stroke_width * 4.0).max(12.0)
}

impl ShapeKind {
    pub fn bounds(&self) -> Rect {
        match self {
            ShapeKind::Rect { rect, outline } | ShapeKind::Ellipse { rect, outline } => {
                rect.inflate(outline.stroke.map_or(0.0, |s| s.width / 2.0))
            }
            ShapeKind::Line { from, to, style } => {
                let arrows = style.arrow_start || style.arrow_end;
                let pad = if arrows {
                    arrow_head_length(style.stroke.width)
                } else {
                    style.stroke.width / 2.0
                };
                Rect::from_points(*from, *to).inflate(pad)
            }
            ShapeKind::Freehand { points, style } => points_bounds(points)
                .unwrap_or_default()
                .inflate(style.stroke.width / 2.0),
            ShapeKind::Text { origin, extent, .. } => Rect::from_origin_size(*origin, *extent),
            ShapeKind::Blur { rect, .. } | ShapeKind::Obfuscate { rect, .. } => *rect,
            ShapeKind::Step { center, style } => {
                let r = style.diameter / 2.0;
                Rect::new(center.x - r, center.y - r, style.diameter, style.diameter)
            }
        }
    }

    pub fn translate(&mut self, delta: Point) {
        match self {
            ShapeKind::Rect { rect, .. }
            | ShapeKind::Ellipse { rect, .. }
            | ShapeKind::Blur { rect, .. }
            | ShapeKind::Obfuscate { rect, .. } => *rect = rect.translate(delta),
            ShapeKind::Line { from, to, .. } => {
                *from = *from + delta;
                *to = *to + delta;
            }
            ShapeKind::Freehand { points, .. } => {
                for p in points {
                    *p = *p + delta;
                }
            }
            ShapeKind::Text { origin, .. } => *origin = *origin + delta,
            ShapeKind::Step { center, .. } => *center = *center + delta,
        }
    }

    fn box_rect(&self) -> Option<Rect> {
        match self {
            ShapeKind::Rect { rect, .. }
            | ShapeKind::Ellipse { rect, .. }
            | ShapeKind::Blur { rect, .. }
            | ShapeKind::Obfuscate { rect, .. } => Some(*rect),
            _ => None,
        }
    }

    fn box_rect_mut(&mut self) -> Option<&mut Rect> {
        match self {
            ShapeKind::Rect { rect, .. }
            | ShapeKind::Ellipse { rect, .. }
            | ShapeKind::Blur { rect, .. }
            | ShapeKind::Obfuscate { rect, .. } => Some(rect),
            _ => None,
        }
    }

    /// Resize handles and their positions. Freehand strokes, text and steps are move-only.
    pub fn handles(&self) -> Vec<(Handle, Point)> {
        if let ShapeKind::Line { from, to, .. } = self {
            return vec![(Handle::LineStart, *from), (Handle::LineEnd, *to)];
        }
        let Some(r) = self.box_rect() else {
            return Vec::new();
        };
        let c = r.center();
        vec![
            (Handle::TopLeft, r.top_left()),
            (Handle::Top, Point::new(c.x, r.top())),
            (Handle::TopRight, Point::new(r.right(), r.top())),
            (Handle::Right, Point::new(r.right(), c.y)),
            (Handle::BottomRight, r.bottom_right()),
            (Handle::Bottom, Point::new(c.x, r.bottom())),
            (Handle::BottomLeft, Point::new(r.left(), r.bottom())),
            (Handle::Left, Point::new(r.left(), c.y)),
        ]
    }

    /// Moves `handle` to `to`. Call on the shape as it was when the drag started, so a
    /// handle dragged past the opposite edge flips the box instead of collapsing it.
    pub fn drag_handle(&mut self, handle: Handle, to: Point) {
        if let ShapeKind::Line { from, to: end, .. } = self {
            match handle {
                Handle::LineStart => *from = to,
                Handle::LineEnd => *end = to,
                _ => {}
            }
            return;
        }
        let Some(rect) = self.box_rect_mut() else {
            return;
        };
        let (mut l, mut t, mut r, mut b) = (rect.left(), rect.top(), rect.right(), rect.bottom());
        match handle {
            Handle::TopLeft => (l, t) = (to.x, to.y),
            Handle::Top => t = to.y,
            Handle::TopRight => (r, t) = (to.x, to.y),
            Handle::Right => r = to.x,
            Handle::BottomRight => (r, b) = (to.x, to.y),
            Handle::Bottom => b = to.y,
            Handle::BottomLeft => (l, b) = (to.x, to.y),
            Handle::Left => l = to.x,
            Handle::LineStart | Handle::LineEnd => {}
        }
        *rect = Rect::from_points(Point::new(l, t), Point::new(r, b));
    }

    /// Whether `p` grabs the shape's body for moving (§6.3 of the architecture doc):
    /// unfilled outlines and lines only on their stroke, effect regions only on their edge.
    pub fn hits(&self, p: Point, tolerance: f32) -> bool {
        match self {
            ShapeKind::Rect { rect, outline } => {
                (outline.fill.is_some() && rect.contains(p))
                    || rect.distance_to_border(p) <= tolerance + stroke_half(outline)
            }
            ShapeKind::Ellipse { rect, outline } => {
                let (inside, border) = ellipse_metrics(rect, p);
                (outline.fill.is_some() && inside) || border <= tolerance + stroke_half(outline)
            }
            ShapeKind::Line { from, to, style } => {
                p.distance_to_segment(*from, *to) <= tolerance + style.stroke.width / 2.0
            }
            ShapeKind::Freehand { points, style } => {
                let reach = tolerance + style.stroke.width / 2.0;
                match points.as_slice() {
                    [only] => p.distance(*only) <= reach,
                    _ => points
                        .windows(2)
                        .any(|w| p.distance_to_segment(w[0], w[1]) <= reach),
                }
            }
            ShapeKind::Text { .. } => self.bounds().inflate(tolerance).contains(p),
            ShapeKind::Blur { rect, .. } | ShapeKind::Obfuscate { rect, .. } => {
                rect.distance_to_border(p) <= tolerance
            }
            ShapeKind::Step { center, style } => match style.shape {
                StepShape::Circle => p.distance(*center) <= style.diameter / 2.0 + tolerance,
                StepShape::Square => self.bounds().inflate(tolerance).contains(p),
            },
        }
    }
}

fn points_bounds(points: &[Point]) -> Option<Rect> {
    let first = *points.first()?;
    let (min, max) = points.iter().fold((first, first), |(lo, hi), p| {
        (
            Point::new(lo.x.min(p.x), lo.y.min(p.y)),
            Point::new(hi.x.max(p.x), hi.y.max(p.y)),
        )
    });
    Some(Rect::from_points(min, max))
}

/// Averages each pointer sample with its neighbours within `radius` of stroke length,
/// weighted by closeness, twice (which filters steps much better than one wider pass and
/// rounds corners less). This irons out the stair-steps of pixel-snapped input and small
/// hand jitter, which anti-aliasing alone can't hide. The window shrinks towards the ends,
/// so the stroke still starts and stops exactly where the pointer did.
pub fn smooth_stroke(raw: &[Point], radius: f32) -> Vec<Point> {
    let once = average_along(raw, radius);
    average_along(&once, radius)
}

fn average_along(raw: &[Point], radius: f32) -> Vec<Point> {
    let n = raw.len();
    if n < 3 || radius <= 0.0 {
        return raw.to_vec();
    }
    let mut length = Vec::with_capacity(n);
    length.push(0.0);
    for pair in raw.windows(2) {
        length.push(length[length.len() - 1] + pair[0].distance(pair[1]));
    }
    let total = length[n - 1];
    let (mut lo, mut hi) = (0, 0);
    (0..n)
        .map(|i| {
            let at = length[i];
            let r = radius.min(at).min(total - at);
            if r <= 0.0 {
                return raw[i];
            }
            // Both window edges only move forward as `i` does.
            while length[lo] < at - r {
                lo += 1;
            }
            hi = hi.max(i);
            while hi + 1 < n && length[hi + 1] <= at + r {
                hi += 1;
            }
            let (mut sum, mut weight) = (Point::new(0.0, 0.0), 0.0);
            for j in lo..=hi {
                let w = 1.0 - (length[j] - at).abs() / (r * 1.0001);
                sum = sum + raw[j].scale(w);
                weight += w;
            }
            sum.scale(1.0 / weight)
        })
        .collect()
}

/// Drops points that deviate less than `tolerance` from the line through their neighbours
/// (Ramer–Douglas–Peucker), so finished strokes stay cheap to redraw every frame.
pub fn simplify(points: &[Point], tolerance: f32) -> Vec<Point> {
    if points.len() < 3 {
        return points.to_vec();
    }
    let mut keep = vec![false; points.len()];
    keep[0] = true;
    keep[points.len() - 1] = true;
    let mut stack = vec![(0, points.len() - 1)];
    while let Some((a, b)) = stack.pop() {
        let (index, distance) = (a + 1..b)
            .map(|i| (i, points[i].distance_to_segment(points[a], points[b])))
            .fold((a, 0.0), |best, c| if c.1 > best.1 { c } else { best });
        if distance > tolerance {
            keep[index] = true;
            stack.push((a, index));
            stack.push((index, b));
        }
    }
    points
        .iter()
        .zip(keep)
        .filter_map(|(p, k)| k.then_some(*p))
        .collect()
}

fn stroke_half(outline: &Outline) -> f32 {
    outline.stroke.map_or(0.0, |s| s.width / 2.0)
}

/// Returns (is `p` inside, approximate distance from `p` to the ellipse outline).
/// The distance is measured radially from the centre, which is exact on the axes and
/// close enough elsewhere for hit-testing.
fn ellipse_metrics(rect: &Rect, p: Point) -> (bool, f32) {
    let (a, b) = (rect.size.width / 2.0, rect.size.height / 2.0);
    let d = p - rect.center();
    if a <= 0.0 || b <= 0.0 {
        let half = Point::new(a, b);
        let c = rect.center();
        return (false, p.distance_to_segment(c - half, c + half));
    }
    let k = ((d.x / a).powi(2) + (d.y / b).powi(2)).sqrt();
    let r = d.length();
    if k == 0.0 {
        return (true, a.min(b));
    }
    (k <= 1.0, (r - r / k).abs())
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Document {
    selection: Option<Rect>,
    shapes: Vec<Shape>,
    next_id: u64,
}

impl Document {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn selection(&self) -> Option<Rect> {
        self.selection
    }

    pub fn set_selection(&mut self, selection: Option<Rect>) {
        self.selection = selection.filter(|r| !r.is_empty());
    }

    /// In placement order, which is also paint order (last is topmost).
    pub fn shapes(&self) -> &[Shape] {
        &self.shapes
    }

    pub fn shape(&self, id: ShapeId) -> Option<&Shape> {
        self.shapes.iter().find(|s| s.id == id)
    }

    pub fn add(&mut self, kind: ShapeKind) -> ShapeId {
        let id = ShapeId(self.next_id);
        self.next_id += 1;
        self.shapes.push(Shape { id, kind });
        id
    }

    pub fn remove(&mut self, id: ShapeId) -> Option<Shape> {
        let index = self.shapes.iter().position(|s| s.id == id)?;
        Some(self.shapes.remove(index))
    }

    pub fn update(&mut self, id: ShapeId, f: impl FnOnce(&mut ShapeKind)) -> bool {
        match self.shapes.iter_mut().find(|s| s.id == id) {
            Some(shape) => {
                f(&mut shape.kind);
                true
            }
            None => false,
        }
    }

    pub fn duplicate(&mut self, id: ShapeId, offset: Point) -> Option<ShapeId> {
        let mut kind = self.shape(id)?.kind.clone();
        kind.translate(offset);
        Some(self.add(kind))
    }

    /// 1-based position among steps in placement order, so removing a step renumbers the
    /// ones placed after it.
    pub fn step_number(&self, id: ShapeId) -> Option<u32> {
        self.steps().position(|s| s.id == id).map(|i| i as u32 + 1)
    }

    pub fn next_step_number(&self) -> u32 {
        self.steps().count() as u32 + 1
    }

    fn steps(&self) -> impl Iterator<Item = &Shape> {
        self.shapes
            .iter()
            .filter(|s| matches!(s.kind, ShapeKind::Step { .. }))
    }

    /// Shapes that intersect the selection; the rest exist but are hidden and not exported.
    pub fn visible_shapes(&self) -> impl Iterator<Item = &Shape> {
        let selection = self.selection;
        self.shapes.iter().filter(move |s| {
            selection.is_some_and(|sel| s.kind.bounds().inflate(1.0).intersects(&sel))
        })
    }

    /// Topmost hit at `p`. Handles of the `selected` shape win over any body, since they
    /// are drawn on top. Points outside the selection never hit.
    pub fn hit_test(
        &self,
        p: Point,
        tolerance: f32,
        handle_radius: f32,
        selected: Option<ShapeId>,
    ) -> Option<Hit> {
        if !self.selection.is_some_and(|sel| sel.contains(p)) {
            return None;
        }
        if let Some(shape) = selected.and_then(|id| self.shape(id)) {
            let handle = shape
                .kind
                .handles()
                .into_iter()
                .filter(|(_, at)| at.distance(p) <= handle_radius)
                .min_by(|(_, a), (_, b)| a.distance(p).total_cmp(&b.distance(p)));
            if let Some((handle, _)) = handle {
                return Some(Hit {
                    id: shape.id,
                    part: HitPart::Handle(handle),
                });
            }
        }
        self.shapes
            .iter()
            .rev()
            .find(|s| s.kind.hits(p, tolerance))
            .map(|s| Hit {
                id: s.id,
                part: HitPart::Body,
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Color = Color::rgb(0xef4444);

    fn stroked() -> Outline {
        Outline {
            stroke: Some(Stroke {
                color: RED,
                width: 4.0,
            }),
            fill: None,
        }
    }

    fn step_at(x: f32, y: f32) -> ShapeKind {
        ShapeKind::Step {
            center: Point::new(x, y),
            style: StepStyle {
                diameter: 28.0,
                fill: RED,
                text: Color::rgb(0xffffff),
                shape: StepShape::Circle,
            },
        }
    }

    fn doc() -> Document {
        let mut d = Document::new();
        d.set_selection(Some(Rect::new(0.0, 0.0, 1000.0, 1000.0)));
        d
    }

    #[test]
    fn colors_parse_from_hex_only() {
        let red = Color::rgb(0xef4444);
        assert_eq!(Color::from_hex("#EF4444"), Some(red));
        assert_eq!(Color::from_hex(" ef4444 "), Some(red));
        assert_eq!(Color::from_hex("#f00"), Some(Color::rgb(0xff0000)));
        for bad in [
            "",
            "#12",
            "#12345",
            "#gggggg",
            "#ef444480",
            "#f008",
            "rgb(1,2,3)",
            "red",
        ] {
            assert_eq!(Color::from_hex(bad), None, "{bad:?}");
        }
        assert_eq!(red.with_alpha(0x40).to_hex(), "#EF4444");
    }

    #[test]
    fn hsv_round_trips_and_hits_the_primaries() {
        assert_eq!(Color::from_hsv(0.0, 1.0, 1.0), Color::rgb(0xff0000));
        assert_eq!(Color::from_hsv(120.0, 1.0, 1.0), Color::rgb(0x00ff00));
        assert_eq!(Color::from_hsv(240.0, 1.0, 1.0), Color::rgb(0x0000ff));
        assert_eq!(Color::from_hsv(77.0, 0.0, 1.0), Color::rgb(0xffffff));
        assert_eq!(Color::from_hsv(77.0, 1.0, 0.0), Color::rgb(0x000000));
        for hex in [0xef4444, 0xeab308, 0x3b82f6, 0x22c55e, 0x0c0a09, 0x7f7f7f] {
            let color = Color::rgb(hex);
            let (h, s, v) = color.to_hsv();
            assert_eq!(Color::from_hsv(h, s, v), color, "{hex:06x}");
        }
    }

    #[test]
    fn steps_number_by_placement_and_renumber_on_removal() {
        let mut d = doc();
        let s1 = d.add(step_at(10.0, 10.0));
        d.add(ShapeKind::Rect {
            rect: Rect::new(0.0, 0.0, 5.0, 5.0),
            outline: stroked(),
        });
        let s2 = d.add(step_at(20.0, 20.0));
        let s3 = d.add(step_at(30.0, 30.0));
        assert_eq!(
            [s1, s2, s3].map(|id| d.step_number(id)),
            [Some(1), Some(2), Some(3)]
        );
        assert_eq!(d.next_step_number(), 4);

        d.remove(s2);
        assert_eq!(d.step_number(s3), Some(2));
        assert_eq!(d.next_step_number(), 3);
    }

    #[test]
    fn moving_a_step_keeps_its_number() {
        let mut d = doc();
        let s1 = d.add(step_at(10.0, 10.0));
        let s2 = d.add(step_at(20.0, 20.0));
        d.update(s1, |k| k.translate(Point::new(500.0, 500.0)));
        assert_eq!((d.step_number(s1), d.step_number(s2)), (Some(1), Some(2)));
    }

    #[test]
    fn unfilled_rect_is_grabbed_by_its_stroke_only() {
        let mut d = doc();
        let id = d.add(ShapeKind::Rect {
            rect: Rect::new(100.0, 100.0, 200.0, 200.0),
            outline: stroked(),
        });
        assert_eq!(d.hit_test(Point::new(200.0, 200.0), 4.0, 6.0, None), None);
        assert_eq!(
            d.hit_test(Point::new(104.0, 200.0), 4.0, 6.0, None)
                .map(|h| h.id),
            Some(id)
        );
    }

    #[test]
    fn filled_ellipse_is_grabbed_anywhere_inside_only() {
        let mut d = doc();
        let id = d.add(ShapeKind::Ellipse {
            rect: Rect::new(100.0, 100.0, 200.0, 100.0),
            outline: Outline {
                stroke: None,
                fill: Some(RED),
            },
        });
        assert_eq!(
            d.hit_test(Point::new(200.0, 150.0), 2.0, 6.0, None)
                .map(|h| h.id),
            Some(id)
        );
        // Inside the bounding box but outside the ellipse.
        assert_eq!(d.hit_test(Point::new(110.0, 105.0), 2.0, 6.0, None), None);
    }

    #[test]
    fn blur_is_grabbed_by_edge_so_new_blurs_can_be_drawn_inside() {
        let mut d = doc();
        let id = d.add(ShapeKind::Blur {
            rect: Rect::new(100.0, 100.0, 200.0, 200.0),
            radius: 8.0,
        });
        assert_eq!(d.hit_test(Point::new(200.0, 200.0), 4.0, 6.0, None), None);
        assert_eq!(
            d.hit_test(Point::new(299.0, 200.0), 4.0, 6.0, None)
                .map(|h| h.id),
            Some(id)
        );
    }

    #[test]
    fn topmost_shape_wins_and_selected_handles_win_over_bodies() {
        let mut d = doc();
        let below = d.add(ShapeKind::Rect {
            rect: Rect::new(100.0, 100.0, 200.0, 200.0),
            outline: stroked(),
        });
        let above = d.add(step_at(100.0, 100.0));
        let corner = Point::new(100.0, 100.0);
        assert_eq!(
            d.hit_test(corner, 4.0, 6.0, None).map(|h| h.id),
            Some(above)
        );
        assert_eq!(
            d.hit_test(corner, 4.0, 6.0, Some(below)),
            Some(Hit {
                id: below,
                part: HitPart::Handle(Handle::TopLeft)
            })
        );
    }

    #[test]
    fn nothing_hits_outside_the_selection() {
        let mut d = doc();
        d.add(step_at(990.0, 990.0));
        assert!(
            d.hit_test(Point::new(990.0, 990.0), 4.0, 6.0, None)
                .is_some()
        );
        d.set_selection(Some(Rect::new(0.0, 0.0, 500.0, 500.0)));
        assert_eq!(d.hit_test(Point::new(990.0, 990.0), 4.0, 6.0, None), None);
        assert_eq!(d.visible_shapes().count(), 0);
    }

    #[test]
    fn dragging_a_handle_past_the_opposite_edge_flips_the_box() {
        let mut kind = ShapeKind::Rect {
            rect: Rect::new(100.0, 100.0, 50.0, 50.0),
            outline: stroked(),
        };
        kind.drag_handle(Handle::Right, Point::new(60.0, 999.0));
        assert_eq!(kind.box_rect(), Some(Rect::new(60.0, 100.0, 40.0, 50.0)));
    }

    #[test]
    fn line_handles_move_endpoints() {
        let mut kind = ShapeKind::Line {
            from: Point::new(0.0, 0.0),
            to: Point::new(10.0, 0.0),
            style: LineStyle {
                stroke: Stroke {
                    color: RED,
                    width: 2.0,
                },
                dashed: false,
                arrow_start: false,
                arrow_end: true,
            },
        };
        kind.drag_handle(Handle::LineEnd, Point::new(5.0, 5.0));
        assert_eq!(
            kind.handles(),
            vec![
                (Handle::LineStart, Point::new(0.0, 0.0)),
                (Handle::LineEnd, Point::new(5.0, 5.0))
            ]
        );
    }

    fn freehand(points: Vec<Point>) -> ShapeKind {
        ShapeKind::Freehand {
            points,
            style: FreehandStyle {
                stroke: Stroke {
                    color: RED,
                    width: 4.0,
                },
                pattern: StrokePattern::Solid,
                highlighter: false,
            },
        }
    }

    #[test]
    fn freehand_is_grabbed_along_its_stroke_and_moves_whole() {
        let mut d = doc();
        let points = vec![
            Point::new(100.0, 100.0),
            Point::new(200.0, 100.0),
            Point::new(200.0, 200.0),
        ];
        let id = d.add(freehand(points));
        let hit = |d: &Document, x, y| d.hit_test(Point::new(x, y), 2.0, 6.0, None);
        assert_eq!(hit(&d, 150.0, 103.0).map(|h| h.id), Some(id));
        assert_eq!(hit(&d, 150.0, 150.0), None);
        assert_eq!(
            d.shape(id).map(|s| s.kind.bounds()),
            Some(Rect::new(98.0, 98.0, 104.0, 104.0))
        );
        d.update(id, |k| k.translate(Point::new(10.0, 0.0)));
        assert_eq!(hit(&d, 160.0, 103.0).map(|h| h.id), Some(id));
        assert!(d.shape(id).is_some_and(|s| s.kind.handles().is_empty()));
    }

    #[test]
    fn simplify_keeps_corners_and_drops_collinear_points() {
        let line: Vec<Point> = (0..=10).map(|i| Point::new(i as f32, 0.0)).collect();
        assert_eq!(simplify(&line, 0.5), vec![line[0], line[10]]);
        let corner = vec![
            Point::new(0.0, 0.0),
            Point::new(5.0, 0.1),
            Point::new(10.0, 0.0),
            Point::new(10.0, 10.0),
        ];
        assert_eq!(
            simplify(&corner, 0.5),
            vec![corner[0], corner[2], corner[3]]
        );
    }

    #[test]
    fn smoothing_irons_out_pixel_steps_but_keeps_the_ends() {
        // A shallow line snapped to whole pixels: a staircase around y = x / 8.
        let raw: Vec<Point> = (0..=80)
            .map(|x| Point::new(x as f32, (x as f32 / 8.0).round()))
            .collect();
        let smooth = smooth_stroke(&raw, 4.0);
        assert_eq!(smooth.len(), raw.len());
        assert_eq!((smooth[0], smooth[80]), (raw[0], raw[80]));
        let error = |points: &[Point]| {
            points[8..72]
                .iter()
                .map(|p| (p.y - p.x / 8.0).abs())
                .fold(0.0, f32::max)
        };
        assert!(error(&raw) >= 0.49);
        assert!(error(&smooth) < 0.15, "{}", error(&smooth));

        let straight = vec![Point::new(0.0, 0.0), Point::new(5.0, 5.0)];
        assert_eq!(smooth_stroke(&straight, 4.0), straight);
    }

    #[test]
    fn empty_selection_is_no_selection() {
        let mut d = Document::new();
        d.set_selection(Some(Rect::new(5.0, 5.0, 0.0, 10.0)));
        assert_eq!(d.selection(), None);
    }
}
