pub use tiny_skia::Pixmap;

use cosmic_text::{Attrs, Buffer, Family, FontSystem, Metrics, Shaping, SwashCache, Weight};
use tiny_skia::{
    FillRule, FilterQuality, LineCap, LineJoin, Paint, Path, PathBuilder, PixmapPaint, StrokeDash,
    Transform,
};

use crate::{
    document::{
        Color, Document, FreehandStyle, LineStyle, Outline, Shape, ShapeId, ShapeKind, StepShape,
        StepStyle, StrokePattern, TextStyle, arrow_head_length,
    },
    geometry::{Point, Rect, Size},
};

/// Integer pixel rectangle in canvas space.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PixelRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl PixelRect {
    pub fn enclosing(rect: &Rect) -> Option<Self> {
        let (left, top) = (rect.left().floor() as i32, rect.top().floor() as i32);
        let (right, bottom) = (rect.right().ceil() as i32, rect.bottom().ceil() as i32);
        (right > left && bottom > top).then(|| Self {
            x: left,
            y: top,
            width: (right - left) as u32,
            height: (bottom - top) as u32,
        })
    }

    pub fn to_rect(self) -> Rect {
        Rect::new(
            self.x as f32,
            self.y as f32,
            self.width as f32,
            self.height as f32,
        )
    }
}

/// One monitor's capture placed in canvas space. `bounds` may be larger than the pixmap
/// when the monitor's scale is below the canvas scale.
pub struct Tile {
    pub bounds: Rect,
    pub pixmap: Pixmap,
}

impl Tile {
    /// From straight (non-premultiplied) RGBA bytes, as captures produce.
    pub fn from_rgba(bounds: Rect, width: u32, height: u32, mut rgba: Vec<u8>) -> Option<Self> {
        for px in rgba.as_chunks_mut::<4>().0 {
            let a = px[3] as u16;
            if a != 255 {
                for c in &mut px[..3] {
                    *c = ((*c as u16 * a + 127) / 255) as u8;
                }
            }
        }
        let pixmap = Pixmap::from_vec(rgba, tiny_skia::IntSize::from_wh(width, height)?)?;
        Some(Self { bounds, pixmap })
    }
}

pub struct Backdrop {
    tiles: Vec<Tile>,
}

impl Backdrop {
    pub fn new(tiles: Vec<Tile>) -> Self {
        Self { tiles }
    }

    pub fn tiles(&self) -> &[Tile] {
        &self.tiles
    }

    pub fn bounds(&self) -> Option<Rect> {
        self.tiles
            .iter()
            .map(|t| t.bounds)
            .reduce(|a, b| a.union(&b))
    }

    pub fn render(&self, region: PixelRect) -> Pixmap {
        let mut out = Pixmap::new(region.width, region.height).expect("PixelRect is never empty");
        for tile in &self.tiles {
            if !tile.bounds.intersects(&region.to_rect()) {
                continue;
            }
            let sx = tile.bounds.size.width / tile.pixmap.width() as f32;
            let sy = tile.bounds.size.height / tile.pixmap.height() as f32;
            let tx = tile.bounds.left() - region.x as f32;
            let ty = tile.bounds.top() - region.y as f32;
            if sx == 1.0 && sy == 1.0 && tx.fract() == 0.0 && ty.fract() == 0.0 {
                copy_rows(&mut out, &tile.pixmap, tx as i32, ty as i32);
                continue;
            }
            let paint = PixmapPaint {
                quality: FilterQuality::Bilinear,
                ..Default::default()
            };
            out.draw_pixmap(
                0,
                0,
                tile.pixmap.as_ref(),
                &paint,
                Transform::from_row(sx, 0.0, 0.0, sy, tx, ty),
                None,
            );
        }
        out
    }
}

/// Copies `src`, placed at (`dx`, `dy`) in `dst`'s pixel space, clipped to `dst`.
fn copy_rows(dst: &mut Pixmap, src: &Pixmap, dx: i32, dy: i32) {
    let (dw, dh) = (dst.width() as i32, dst.height() as i32);
    let (sw, sh) = (src.width() as i32, src.height() as i32);
    let (x0, x1) = (dx.max(0), (dx + sw).min(dw));
    let (y0, y1) = (dy.max(0), (dy + sh).min(dh));
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    let len = ((x1 - x0) * 4) as usize;
    let (from, to) = (src.data(), dst.data_mut());
    for y in y0..y1 {
        let s = (((y - dy) * sw + (x0 - dx)) * 4) as usize;
        let d = ((y * dw + x0) * 4) as usize;
        to[d..d + len].copy_from_slice(&from[s..s + len]);
    }
}

pub const TEXT_LINE_HEIGHT: f32 = 1.25;
pub const STEP_LINE_HEIGHT: f32 = 1.0;
/// Step label font size as a fraction of the step's diameter.
pub const STEP_LABEL_SCALE: f32 = 0.55;

/// Padding between a text annotation's background and its glyphs.
pub fn text_padding(style: &TextStyle) -> f32 {
    if style.background.is_some() {
        (style.font_size * 0.25).round()
    } else {
        0.0
    }
}

/// How a line annotation is drawn. Shared by the export renderer and the GPU preview so
/// both produce the same shape.
#[derive(Clone, Debug, PartialEq)]
pub struct LineGeometry {
    /// The stroked segment, shortened under arrowheads so caps can't poke past the tips.
    pub shaft: (Point, Point),
    /// Dash and gap lengths, if dashed.
    pub dash: Option<[f32; 2]>,
    pub round_caps: bool,
    pub heads: Vec<[Point; 3]>,
}

pub fn line_geometry(from: Point, to: Point, style: &LineStyle) -> Option<LineGeometry> {
    let delta = to - from;
    let len = delta.length();
    if len < 0.5 {
        return None;
    }
    let dir = delta.scale(1.0 / len);
    let width = style.stroke.width;
    let head = arrow_head_length(width);
    // A translucent shaft must not overlap its arrowheads, or the overlap shows as a darker
    // patch; opaque ones overlap generously so no seam can appear.
    let opaque = style.stroke.color.a == 0xff;
    let has_heads = style.arrow_start || style.arrow_end;
    let inset = dir.scale(if opaque { head * 0.8 } else { head - 0.5 });
    let head_at = |tip: Point, d: Point| {
        let base = tip - d.scale(head);
        let half = Point::new(-d.y, d.x).scale(head * 0.5);
        [tip, base + half, base - half]
    };
    let mut heads = Vec::new();
    if style.arrow_end {
        heads.push(head_at(to, dir));
    }
    if style.arrow_start {
        heads.push(head_at(from, -dir));
    }
    Some(LineGeometry {
        shaft: (
            if style.arrow_start {
                from + inset
            } else {
                from
            },
            if style.arrow_end { to - inset } else { to },
        ),
        dash: style
            .dashed
            .then(|| [(width * 3.0).max(6.0), (width * 2.0).max(4.0)]),
        round_caps: !style.dashed && (opaque || !has_heads),
        heads,
    })
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Segment {
    Line(Point),
    /// Control point, end point.
    Quad(Point, Point),
}

/// How a freehand stroke is drawn; shared by the export renderer and the GPU preview. The
/// path runs through the midpoints between pointer samples, using the samples as curve
/// controls, which rounds off the corners a polyline would have.
#[derive(Clone, Debug, PartialEq)]
pub struct FreehandGeometry {
    pub start: Point,
    pub segments: Vec<Segment>,
    /// Dash and gap lengths, before the round caps add half the width to each end of a
    /// dash. Dots are near-zero dashes that the caps turn into circles.
    pub dash: Option<[f32; 2]>,
}

pub fn freehand_geometry(points: &[Point], style: &FreehandStyle) -> Option<FreehandGeometry> {
    let (&start, rest) = points.split_first()?;
    let mut segments = Vec::with_capacity(points.len());
    match rest {
        // Stroking needs a non-empty path; a click draws a round dot.
        [] => segments.push(Segment::Line(start + Point::new(0.01, 0.0))),
        [.., last] => {
            for pair in rest.windows(2) {
                let middle = (pair[0] + pair[1]).scale(0.5);
                segments.push(Segment::Quad(pair[0], middle));
            }
            segments.push(Segment::Line(*last));
        }
    }
    let width = style.stroke.width;
    Some(FreehandGeometry {
        start,
        segments,
        dash: match style.pattern {
            StrokePattern::Solid => None,
            // Seen with caps: dashes of 3 widths, gaps of 2, as for dashed lines.
            StrokePattern::Dashed => Some([
                (width * 3.0).max(6.0) - width,
                (width * 2.0).max(4.0) + width,
            ]),
            StrokePattern::Dotted => {
                let dot = 0.01;
                Some([dot, (width * 2.0).max(width + 3.0) - dot])
            }
        },
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quality {
    /// Pixel-identical to the export.
    Exact,
    /// Cheaper approximation for use while a gesture is in progress.
    Draft,
}

/// What must be rendered to produce one blur/obfuscate shape exactly as the export would.
#[derive(Clone, Debug, PartialEq)]
pub struct EffectPlan {
    /// The pixels the effect covers: its rect clipped to the selection.
    pub tile: PixelRect,
    /// `tile` grown to contain every lower effect that feeds into it.
    pub render: PixelRect,
    /// Shapes to draw, bottom to top, ending with the effect itself.
    pub shapes: Vec<ShapeId>,
}

pub struct EffectTile {
    /// The canvas pixels the effect covers; the tile is clipped to this.
    pub region: PixelRect,
    /// The canvas area the pixmap maps onto. Equals `region` for exact tiles; draft tiles
    /// are lower resolution and may overhang it.
    pub bounds: Rect,
    pub pixmap: Pixmap,
    pub exact: bool,
}

fn is_effect(kind: &ShapeKind) -> bool {
    matches!(kind, ShapeKind::Blur { .. } | ShapeKind::Obfuscate { .. })
}

fn union(a: PixelRect, b: PixelRect) -> PixelRect {
    PixelRect::enclosing(&a.to_rect().union(&b.to_rect())).expect("union of non-empty rects")
}

pub fn effect_plan(doc: &Document, id: ShapeId) -> Option<EffectPlan> {
    let selection = PixelRect::enclosing(&doc.selection()?)?.to_rect();
    let clipped = |rect: &Rect| PixelRect::enclosing(&rect.intersection(&selection)?);
    let shapes = doc.shapes();
    let index = shapes.iter().position(|s| s.id == id)?;
    if !is_effect(&shapes[index].kind) {
        return None;
    }
    let tile = clipped(&shapes[index].kind.bounds())?;

    // Walking down the stack, a lower effect matters if it overlaps what is needed so far;
    // its whole area then becomes needed too, since its result depends on all of it.
    let mut render = tile;
    let mut effects = vec![id];
    for shape in shapes[..index].iter().rev().filter(|s| is_effect(&s.kind)) {
        if let Some(area) = clipped(&shape.kind.bounds())
            && area.to_rect().intersects(&render.to_rect())
        {
            render = union(render, area);
            effects.push(shape.id);
        }
    }
    let region = render.to_rect();
    let shapes = shapes[..=index]
        .iter()
        .filter(|s| {
            if is_effect(&s.kind) {
                effects.contains(&s.id)
            } else {
                s.kind.bounds().inflate(1.0).intersects(&region)
            }
        })
        .map(|s| s.id)
        .collect();
    Some(EffectPlan {
        tile,
        render,
        shapes,
    })
}

pub struct Renderer {
    fonts: FontSystem,
    glyphs: SwashCache,
}

impl Default for Renderer {
    fn default() -> Self {
        Self::new()
    }
}

impl Renderer {
    /// Loads system fonts, which takes a noticeable moment; create once and keep it.
    pub fn new() -> Self {
        Self::with_font_system(FontSystem::new())
    }

    pub fn with_font_system(fonts: FontSystem) -> Self {
        Self {
            fonts,
            glyphs: SwashCache::new(),
        }
    }

    /// The concrete family behind the generic sans-serif used for annotations, so the UI can
    /// render with the same face.
    pub fn sans_family(&self) -> String {
        self.fonts
            .db()
            .family_name(&cosmic_text::fontdb::Family::SansSerif)
            .to_owned()
    }

    /// The extent to store in [`ShapeKind::Text`], including background padding.
    pub fn measure_text(&mut self, content: &str, style: &TextStyle) -> Size {
        let buffer = layout(
            &mut self.fonts,
            content,
            style.font_size,
            TEXT_LINE_HEIGHT,
            Weight::NORMAL,
        );
        let (w, h) = buffer_extent(&buffer);
        let pad = 2.0 * text_padding(style);
        Size::new(w + pad, h + pad)
    }

    /// The selection with every visible annotation, as exported. `None` without a selection.
    pub fn render(&mut self, doc: &Document, backdrop: &Backdrop) -> Option<Pixmap> {
        let region = PixelRect::enclosing(&doc.selection()?)?;
        let mut pixmap = backdrop.render(region);
        self.draw_shapes(&mut pixmap, region, doc, doc.visible_shapes());
        Some(pixmap)
    }

    /// Renders one blur/obfuscate shape as its own tile, for the live preview.
    pub fn render_effect(
        &mut self,
        doc: &Document,
        backdrop: &Backdrop,
        plan: &EffectPlan,
        quality: Quality,
    ) -> Option<EffectTile> {
        let (effect, below) = plan.shapes.split_last()?;
        let effect = doc.shape(*effect)?;
        let mut pixmap = backdrop.render(plan.render);
        let below = below.iter().filter_map(|id| doc.shape(*id));
        self.draw_shapes(&mut pixmap, plan.render, doc, below);

        let crop = |pixmap: Pixmap| {
            if plan.render == plan.tile {
                return Some(pixmap);
            }
            pixmap.clone_rect(tiny_skia::IntRect::from_xywh(
                plan.tile.x - plan.render.x,
                plan.tile.y - plan.render.y,
                plan.tile.width,
                plan.tile.height,
            )?)
        };

        if quality == Quality::Draft {
            let draft = |(bounds, pixmap)| EffectTile {
                region: plan.tile,
                bounds,
                pixmap,
                exact: false,
            };
            match &effect.kind {
                ShapeKind::Blur { radius, .. } if draft_blur_factor(*radius) > 1 => {
                    return draft_blur(crop(pixmap)?, plan.tile, *radius).map(draft);
                }
                ShapeKind::Obfuscate {
                    rect,
                    block_size,
                    seed,
                } => {
                    let offset = Point::new(-plan.render.x as f32, -plan.render.y as f32);
                    if let Some(tile) = draft_obfuscate(&pixmap, rect, offset, *block_size, *seed) {
                        return Some(draft(tile));
                    }
                }
                _ => {}
            }
        }

        self.draw_shapes(&mut pixmap, plan.render, doc, [effect]);
        Some(EffectTile {
            region: plan.tile,
            bounds: plan.tile.to_rect(),
            pixmap: crop(pixmap)?,
            exact: true,
        })
    }

    /// Paints `shapes` in order onto `target`, which covers `region` of the canvas.
    ///
    /// Blur and obfuscate read only pixels inside both their own rect and `target`, so a
    /// partial re-render matches a full one as long as `region` contains those rects.
    pub fn draw_shapes<'a>(
        &mut self,
        target: &mut Pixmap,
        region: PixelRect,
        doc: &Document,
        shapes: impl IntoIterator<Item = &'a Shape>,
    ) {
        let offset = Point::new(-region.x as f32, -region.y as f32);
        for shape in shapes {
            self.draw_shape(target, offset, doc, shape);
        }
    }

    fn draw_shape(&mut self, target: &mut Pixmap, offset: Point, doc: &Document, shape: &Shape) {
        let transform = Transform::from_translate(offset.x, offset.y);
        match &shape.kind {
            ShapeKind::Rect { rect, outline } => {
                if let Some(r) = sk_rect(rect) {
                    draw_outline(target, &PathBuilder::from_rect(r), outline, transform);
                }
            }
            ShapeKind::Ellipse { rect, outline } => {
                if let Some(path) = sk_rect(rect).and_then(PathBuilder::from_oval) {
                    draw_outline(target, &path, outline, transform);
                }
            }
            ShapeKind::Line { from, to, style } => draw_line(target, *from, *to, style, transform),
            ShapeKind::Freehand { points, style } => {
                draw_freehand(target, points, style, transform)
            }
            ShapeKind::Text {
                origin,
                content,
                style,
                extent,
            } => self.draw_text(target, *origin + offset, *extent, content, style),
            ShapeKind::Blur { rect, radius } => {
                if let Some(area) = local_area(rect, offset, target) {
                    let mut px = read_area(target, area);
                    let mut scratch = vec![[0u8; 4]; px.len()];
                    let r = radius.round().max(0.0) as usize;
                    for _ in 0..3 {
                        box_blur(
                            &mut px,
                            &mut scratch,
                            area.width as usize,
                            area.height as usize,
                            r,
                        );
                    }
                    write_area(target, area, &px);
                }
            }
            ShapeKind::Obfuscate {
                rect,
                block_size,
                seed,
            } => obfuscate(target, rect, offset, *block_size, *seed),
            ShapeKind::Step { center, style } => {
                let number = doc.step_number(shape.id).unwrap_or(0);
                self.draw_step(target, *center + offset, style, number);
            }
        }
    }

    fn draw_text(
        &mut self,
        target: &mut Pixmap,
        origin: Point,
        extent: Size,
        content: &str,
        style: &TextStyle,
    ) {
        if let Some(bg) = style.background
            && let Some(r) = sk_rect(&Rect::from_origin_size(origin, extent))
        {
            target.fill_rect(r, &paint(bg), Transform::identity(), None);
        }
        let pad = text_padding(style);
        let mut buffer = layout(
            &mut self.fonts,
            content,
            style.font_size,
            TEXT_LINE_HEIGHT,
            Weight::NORMAL,
        );
        draw_buffer(
            &mut buffer,
            &mut self.fonts,
            &mut self.glyphs,
            target,
            origin + Point::new(pad, pad),
            style.color,
        );
    }

    fn draw_step(&mut self, target: &mut Pixmap, center: Point, style: &StepStyle, number: u32) {
        let r = style.diameter / 2.0;
        let path = match style.shape {
            StepShape::Circle => PathBuilder::from_circle(center.x, center.y, r),
            StepShape::Square => tiny_skia::Rect::from_xywh(
                center.x - r,
                center.y - r,
                style.diameter,
                style.diameter,
            )
            .map(PathBuilder::from_rect),
        };
        if let Some(path) = path {
            target.fill_path(
                &path,
                &paint(style.fill),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
        let label = number.to_string();
        let mut buffer = layout(
            &mut self.fonts,
            &label,
            style.diameter * STEP_LABEL_SCALE,
            STEP_LINE_HEIGHT,
            Weight::BOLD,
        );
        let (w, h) = buffer_extent(&buffer);
        let origin = Point::new(center.x - w / 2.0, center.y - h / 2.0);
        draw_buffer(
            &mut buffer,
            &mut self.fonts,
            &mut self.glyphs,
            target,
            origin,
            style.text,
        );
    }
}

fn layout(
    fonts: &mut FontSystem,
    text: &str,
    size: f32,
    line_height: f32,
    weight: Weight,
) -> Buffer {
    let mut buffer = Buffer::new(fonts, Metrics::new(size, size * line_height));
    buffer.set_size(None, None);
    let attrs = Attrs::new().family(Family::SansSerif).weight(weight);
    buffer.set_text(text, &attrs, Shaping::Advanced, None);
    buffer.shape_until_scroll(fonts, false);
    buffer
}

fn buffer_extent(buffer: &Buffer) -> (f32, f32) {
    buffer
        .layout_runs()
        .fold((0.0_f32, 0.0_f32), |(w, h), run| {
            (w.max(run.line_w), h.max(run.line_top + run.line_height))
        })
}

fn draw_buffer(
    buffer: &mut Buffer,
    fonts: &mut FontSystem,
    glyphs: &mut SwashCache,
    target: &mut Pixmap,
    origin: Point,
    color: Color,
) {
    let (ox, oy) = (origin.x.round() as i32, origin.y.round() as i32);
    let color = cosmic_text::Color::rgba(color.r, color.g, color.b, color.a);
    let (tw, th) = (target.width() as i32, target.height() as i32);
    let data = target.data_mut();
    buffer.draw(fonts, glyphs, color, |x, y, w, h, c| {
        for py in (oy + y).max(0)..(oy + y + h as i32).min(th) {
            for px in (ox + x).max(0)..(ox + x + w as i32).min(tw) {
                let i = ((py * tw + px) * 4) as usize;
                blend_over(&mut data[i..i + 4], c.as_rgba());
            }
        }
    });
}

/// Source-over of a straight-alpha colour onto a premultiplied pixel.
fn blend_over(dst: &mut [u8], [r, g, b, a]: [u8; 4]) {
    let a32 = a as u32;
    let inv = 255 - a32;
    for (d, s) in dst[..3].iter_mut().zip([r, g, b]) {
        *d = ((s as u32 * a32 + *d as u32 * inv + 127) / 255) as u8;
    }
    dst[3] = (a32 + (dst[3] as u32 * inv + 127) / 255) as u8;
}

fn paint(color: Color) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color_rgba8(color.r, color.g, color.b, color.a);
    paint.anti_alias = true;
    paint
}

fn sk_rect(rect: &Rect) -> Option<tiny_skia::Rect> {
    tiny_skia::Rect::from_xywh(rect.left(), rect.top(), rect.size.width, rect.size.height)
}

fn draw_outline(target: &mut Pixmap, path: &Path, outline: &Outline, transform: Transform) {
    if let Some(fill) = outline.fill {
        target.fill_path(path, &paint(fill), FillRule::Winding, transform, None);
    }
    if let Some(stroke) = outline.stroke {
        let sk_stroke = tiny_skia::Stroke {
            width: stroke.width,
            ..Default::default()
        };
        target.stroke_path(path, &paint(stroke.color), &sk_stroke, transform, None);
    }
}

fn draw_line(target: &mut Pixmap, from: Point, to: Point, style: &LineStyle, transform: Transform) {
    let Some(geometry) = line_geometry(from, to, style) else {
        return;
    };
    let color = paint(style.stroke.color);
    let (start, end) = geometry.shaft;
    let mut pb = PathBuilder::new();
    pb.move_to(start.x, start.y);
    pb.line_to(end.x, end.y);
    if let Some(path) = pb.finish() {
        let stroke = tiny_skia::Stroke {
            width: style.stroke.width,
            line_cap: if geometry.round_caps {
                LineCap::Round
            } else {
                LineCap::Butt
            },
            dash: geometry.dash.and_then(|d| StrokeDash::new(d.to_vec(), 0.0)),
            ..Default::default()
        };
        target.stroke_path(&path, &color, &stroke, transform, None);
    }
    for [tip, a, b] in geometry.heads {
        let mut pb = PathBuilder::new();
        pb.move_to(tip.x, tip.y);
        pb.line_to(a.x, a.y);
        pb.line_to(b.x, b.y);
        pb.close();
        if let Some(path) = pb.finish() {
            target.fill_path(&path, &color, FillRule::Winding, transform, None);
        }
    }
}

fn draw_freehand(
    target: &mut Pixmap,
    points: &[Point],
    style: &FreehandStyle,
    transform: Transform,
) {
    let Some(geometry) = freehand_geometry(points, style) else {
        return;
    };
    let mut pb = PathBuilder::new();
    pb.move_to(geometry.start.x, geometry.start.y);
    for segment in &geometry.segments {
        match *segment {
            Segment::Line(p) => pb.line_to(p.x, p.y),
            Segment::Quad(c, p) => pb.quad_to(c.x, c.y, p.x, p.y),
        }
    }
    if let Some(path) = pb.finish() {
        let stroke = tiny_skia::Stroke {
            width: style.stroke.width,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            dash: geometry.dash.and_then(|d| StrokeDash::new(d.to_vec(), 0.0)),
            ..Default::default()
        };
        target.stroke_path(&path, &paint(style.stroke.color), &stroke, transform, None);
    }
}

fn local_area(rect: &Rect, offset: Point, target: &Pixmap) -> Option<PixelRect> {
    let bounds = Rect::new(0.0, 0.0, target.width() as f32, target.height() as f32);
    PixelRect::enclosing(&rect.translate(offset).intersection(&bounds)?)
}

fn read_area(target: &Pixmap, area: PixelRect) -> Vec<[u8; 4]> {
    let tw = target.width() as usize;
    let data = target.data();
    let mut out = Vec::with_capacity((area.width * area.height) as usize);
    for y in area.y as usize..(area.y as usize + area.height as usize) {
        let row = (y * tw + area.x as usize) * 4;
        out.extend_from_slice(data[row..row + area.width as usize * 4].as_chunks::<4>().0);
    }
    out
}

fn write_area(target: &mut Pixmap, area: PixelRect, px: &[[u8; 4]]) {
    let tw = target.width() as usize;
    let w = area.width as usize;
    let data = target.data_mut();
    for (row_i, row) in px.chunks_exact(w).enumerate() {
        let start = ((area.y as usize + row_i) * tw + area.x as usize) * 4;
        for (dst, src) in data[start..start + w * 4]
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(row)
        {
            *dst = *src;
        }
    }
}

fn pixmap_from(px: &[[u8; 4]], w: usize, h: usize) -> Option<Pixmap> {
    let mut out = Pixmap::new(w as u32, h as u32)?;
    out.data_mut().copy_from_slice(px.as_flattened());
    Some(out)
}

/// A blur computed at reduced resolution: blurred content has no fine detail, so the GPU
/// can scale it back up with little visible difference.
fn draft_blur_factor(radius: f32) -> usize {
    ((radius / 2.0).floor() as usize).clamp(1, 8)
}

fn draft_blur(full: Pixmap, tile: PixelRect, radius: f32) -> Option<(Rect, Pixmap)> {
    let k = draft_blur_factor(radius);
    let (mut px, w, h) = downsample(&full, k);
    let mut scratch = vec![[0u8; 4]; px.len()];
    let r = (radius / k as f32).round().max(1.0) as usize;
    for _ in 0..3 {
        box_blur(&mut px, &mut scratch, w, h, r);
    }
    let bounds = Rect::new(tile.x as f32, tile.y as f32, (w * k) as f32, (h * k) as f32);
    Some((bounds, pixmap_from(&px, w, h)?))
}

/// Box-averages `k`×`k` blocks; returns the pixels with their width and height.
fn downsample(src: &Pixmap, k: usize) -> (Vec<[u8; 4]>, usize, usize) {
    let (sw, sh) = (src.width() as usize, src.height() as usize);
    let (w, h) = (sw.div_ceil(k), sh.div_ceil(k));
    let data = src.data().as_chunks::<4>().0;
    let mut out = vec![[0u8; 4]; w * h];
    let mut sums = vec![[0u32; 4]; w];
    for (oy, out_row) in out.chunks_exact_mut(w).enumerate() {
        sums.fill([0; 4]);
        let rows = (oy * k)..((oy + 1) * k).min(sh);
        for y in rows.clone() {
            for (sum, block) in sums.iter_mut().zip(data[y * sw..(y + 1) * sw].chunks(k)) {
                for p in block {
                    for c in 0..4 {
                        sum[c] += p[c] as u32;
                    }
                }
            }
        }
        for (ox, (out, sum)) in out_row.iter_mut().zip(&sums).enumerate() {
            let n = (rows.len() * (((ox + 1) * k).min(sw) - ox * k)) as u32;
            *out = sum.map(|v| ((v + n / 2) / n) as u8);
        }
    }
    (out, w, h)
}

fn average(sum: [u32; 4], inv: u32) -> [u8; 4] {
    sum.map(|s| ((s * inv + (1 << 23)) >> 24) as u8)
}

/// One horizontal and one vertical box pass with edge clamping, using `scratch` (same
/// length as `px`) as the intermediate. Operating on premultiplied pixels keeps every
/// channel ≤ alpha, so the result stays valid. Large images are split into row bands across
/// threads; the result is identical either way.
fn box_blur(px: &mut [[u8; 4]], scratch: &mut [[u8; 4]], w: usize, h: usize, radius: usize) {
    if radius == 0 || w == 0 || h == 0 {
        return;
    }
    // Fixed-point reciprocal: sums are at most 255·d, so the product fits in a u32.
    let inv = (1u32 << 24) / (2 * radius as u32 + 1);
    let threads = if w * h < 200_000 {
        1
    } else {
        std::thread::available_parallelism().map_or(1, |n| n.get().min(8))
    };
    let band = h.div_ceil(threads) * w;

    std::thread::scope(|scope| {
        let mut jobs = px.chunks(band).zip(scratch.chunks_mut(band));
        let first = jobs.next();
        for (src, dst) in jobs {
            scope.spawn(move || blur_rows(src, dst, w, radius, inv));
        }
        if let Some((src, dst)) = first {
            blur_rows(src, dst, w, radius, inv);
        }
    });

    let scratch = &*scratch;
    std::thread::scope(|scope| {
        let mut jobs = px.chunks_mut(band).enumerate();
        let first = jobs.next();
        for (i, dst) in jobs {
            scope.spawn(move || blur_columns(scratch, dst, i * band / w, w, h, radius, inv));
        }
        if let Some((_, dst)) = first {
            blur_columns(scratch, dst, 0, w, h, radius, inv);
        }
    });
}

fn blur_rows(src: &[[u8; 4]], dst: &mut [[u8; 4]], w: usize, radius: usize, inv: u32) {
    let r = radius as isize;
    for (src, dst) in src.chunks_exact(w).zip(dst.chunks_exact_mut(w)) {
        let at = |i: isize| src[i.clamp(0, w as isize - 1) as usize];
        let mut sum = [0u32; 4];
        for k in -r..=r {
            let p = at(k);
            for c in 0..4 {
                sum[c] += p[c] as u32;
            }
        }
        for (i, out) in dst.iter_mut().enumerate() {
            *out = average(sum, inv);
            let (add, sub) = (at(i as isize + r + 1), at(i as isize - r));
            for c in 0..4 {
                sum[c] = sum[c] + add[c] as u32 - sub[c] as u32;
            }
        }
    }
}

/// Writes rows `y0..` of the vertical pass into `dst`. One running sum per column, walking
/// whole rows so memory access stays linear.
fn blur_columns(
    src: &[[u8; 4]],
    dst: &mut [[u8; 4]],
    y0: usize,
    w: usize,
    h: usize,
    radius: usize,
    inv: u32,
) {
    let r = radius as isize;
    let row = |y: isize| {
        let y = y.clamp(0, h as isize - 1) as usize;
        &src[y * w..(y + 1) * w]
    };
    let mut sums = vec![[0u32; 4]; w];
    for k in -r..=r {
        for (sum, p) in sums.iter_mut().zip(row(y0 as isize + k)) {
            for c in 0..4 {
                sum[c] += p[c] as u32;
            }
        }
    }
    for (dy, dst) in dst.chunks_exact_mut(w).enumerate() {
        let y = (y0 + dy) as isize;
        let (add, sub) = (row(y + r + 1), row(y - r));
        for (((out, sum), a), s) in dst.iter_mut().zip(&mut sums).zip(add).zip(sub) {
            *out = average(*sum, inv);
            for c in 0..4 {
                sum[c] = sum[c] + a[c] as u32 - s[c] as u32;
            }
        }
    }
}

/// How far the softening blur reaches, as a fraction of the block size. Enough to melt the
/// blocks into each other so no grid shows.
const OBFUSCATE_SOFTEN: f32 = 0.5;
const OBFUSCATE_SOFTEN_PASSES: usize = 2;

/// The obfuscation mosaic for `area` of a target. Each block's colour is a seeded random mix
/// of the average colours of nearby blocks: every colour comes from the content, as with a
/// blur, but which neighbours went into which block can't be recovered, so the content
/// can't be either. The grid is anchored at `grid` (the shape's origin), so results don't
/// depend on which region is being rendered.
struct Mosaic {
    colors: Vec<[u8; 4]>,
    columns: Vec<usize>,
    rows: Vec<usize>,
    /// Grid coordinates of the first block, and the number of blocks per axis.
    first: (i64, i64),
    count: (usize, usize),
}

impl Mosaic {
    fn new(px: &[[u8; 4]], area: PixelRect, grid: Point, b: f32, seed: u64) -> Self {
        let (w, h) = (area.width as usize, area.height as usize);
        let block = |pos: i32, origin: f32| ((pos as f32 + 0.5 - origin) / b).floor() as i64;
        let (gx0, gy0) = (block(area.x, grid.x), block(area.y, grid.y));
        let columns: Vec<usize> = (0..w)
            .map(|x| (block(area.x + x as i32, grid.x) - gx0) as usize)
            .collect();
        let rows: Vec<usize> = (0..h)
            .map(|y| (block(area.y + y as i32, grid.y) - gy0) as usize)
            .collect();
        let (nx, ny) = (columns[w - 1] + 1, rows[h - 1] + 1);

        let mut sums = vec![([0u32; 4], 0u32); nx * ny];
        for (row, &gy) in px.chunks_exact(w).zip(&rows) {
            let cells = &mut sums[gy * nx..(gy + 1) * nx];
            for (p, &gx) in row.iter().zip(&columns) {
                let cell = &mut cells[gx];
                for c in 0..4 {
                    cell.0[c] += p[c] as u32;
                }
                cell.1 += 1;
            }
        }
        let averages: Vec<[u32; 4]> = sums
            .iter()
            .map(|(sum, n)| sum.map(|s| s / (*n).max(1)))
            .collect();
        let colors = (0..nx * ny)
            .map(|i| {
                let (x, y) = ((i % nx) as i64, (i / nx) as i64);
                let block = splitmix64(
                    seed ^ ((gx0 + x) as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)
                        ^ ((gy0 + y) as u64).wrapping_mul(0xc2b2_ae3d_27d4_eb4f),
                );
                let (mut mix, mut total) = ([0u32; 4], 0u32);
                for tap in 0..3 {
                    let n = splitmix64(block.wrapping_add(tap));
                    let sx = (x + (n % 5) as i64 - 2).clamp(0, nx as i64 - 1) as usize;
                    let sy = (y + ((n >> 8) % 5) as i64 - 2).clamp(0, ny as i64 - 1) as usize;
                    let weight = ((n >> 16) % 4) as u32 + 1;
                    for (m, a) in mix.iter_mut().zip(averages[sy * nx + sx]) {
                        *m += a * weight;
                    }
                    total += weight;
                }
                mix.map(|m| ((m + total / 2) / total) as u8)
            })
            .collect();
        Self {
            colors,
            columns,
            rows,
            first: (gx0, gy0),
            count: (nx, ny),
        }
    }
}

fn obfuscate(target: &mut Pixmap, rect: &Rect, offset: Point, block_size: f32, seed: u64) {
    let Some(area) = local_area(rect, offset, target) else {
        return;
    };
    let b = block_size.max(2.0);
    let (w, h) = (area.width as usize, area.height as usize);
    let mut px = read_area(target, area);
    let mosaic = Mosaic::new(&px, area, rect.origin + offset, b, seed);
    let nx = mosaic.count.0;
    for (row, &gy) in px.chunks_exact_mut(w).zip(&mosaic.rows) {
        let cells = &mosaic.colors[gy * nx..(gy + 1) * nx];
        for (p, &gx) in row.iter_mut().zip(&mosaic.columns) {
            *p = cells[gx];
        }
    }
    let mut scratch = vec![[0u8; 4]; px.len()];
    let radius = (b * OBFUSCATE_SOFTEN).round() as usize;
    for _ in 0..OBFUSCATE_SOFTEN_PASSES {
        box_blur(&mut px, &mut scratch, w, h, radius);
    }
    write_area(target, area, &px);
}

/// The same mosaic at four pixels per block instead of full resolution. `target` holds
/// everything beneath the effect; returns the canvas bounds the small image maps onto.
fn draft_obfuscate(
    target: &Pixmap,
    rect: &Rect,
    offset: Point,
    block_size: f32,
    seed: u64,
) -> Option<(Rect, Pixmap)> {
    const PER_BLOCK: usize = 4;
    let b = block_size.max(2.0);
    if b < 2.0 * PER_BLOCK as f32 {
        return None;
    }
    let area = local_area(rect, offset, target)?;
    let grid = rect.origin + offset;
    let mosaic = Mosaic::new(&read_area(target, area), area, grid, b, seed);
    let (nx, ny) = mosaic.count;
    let (w, h) = (nx * PER_BLOCK, ny * PER_BLOCK);
    let mut px = vec![[0u8; 4]; w * h];
    for (y, row) in px.chunks_exact_mut(w).enumerate() {
        let cells = &mosaic.colors[(y / PER_BLOCK) * nx..(y / PER_BLOCK + 1) * nx];
        for (out, cell) in row.as_chunks_mut::<PER_BLOCK>().0.iter_mut().zip(cells) {
            out.fill(*cell);
        }
    }
    let mut scratch = vec![[0u8; 4]; px.len()];
    let radius = (PER_BLOCK as f32 * OBFUSCATE_SOFTEN).round() as usize;
    for _ in 0..OBFUSCATE_SOFTEN_PASSES {
        box_blur(&mut px, &mut scratch, w, h, radius);
    }
    let bounds = Rect::new(
        rect.left() + mosaic.first.0 as f32 * b,
        rect.top() + mosaic.first.1 as f32 * b,
        nx as f32 * b,
        ny as f32 * b,
    );
    Some((bounds, pixmap_from(&px, w, h)?))
}

fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::{LineStyle, Outline, Stroke};
    use std::sync::{Mutex, OnceLock};

    const RED: Color = Color::rgb(0xef4444);
    const WHITE: Color = Color::rgb(0xffffff);

    fn renderer() -> std::sync::MutexGuard<'static, Renderer> {
        static RENDERER: OnceLock<Mutex<Renderer>> = OnceLock::new();
        RENDERER
            .get_or_init(|| Mutex::new(Renderer::new()))
            .lock()
            .unwrap()
    }

    fn solid_tile(bounds: Rect, w: u32, h: u32, rgba: [u8; 4]) -> Tile {
        Tile::from_rgba(bounds, w, h, rgba.repeat((w * h) as usize)).unwrap()
    }

    fn pixel(p: &Pixmap, x: u32, y: u32) -> [u8; 4] {
        let c = p.pixel(x, y).unwrap();
        [c.red(), c.green(), c.blue(), c.alpha()]
    }

    fn doc_with_selection(rect: Rect) -> Document {
        let mut d = Document::new();
        d.set_selection(Some(rect));
        d
    }

    fn checkerboard() -> Backdrop {
        let (w, h) = (64u32, 64u32);
        let rgba = (0..w * h)
            .flat_map(|i| {
                let v = if (i % w + i / w) % 2 == 0 { 255 } else { 0 };
                [v, v, v, 255]
            })
            .collect();
        Backdrop::new(vec![
            Tile::from_rgba(Rect::new(0.0, 0.0, 64.0, 64.0), w, h, rgba).unwrap(),
        ])
    }

    fn noise_backdrop(w: u32, h: u32) -> Backdrop {
        let rgba = (0..w * h)
            .flat_map(|i| {
                let n = splitmix64(i as u64);
                [n as u8, (n >> 8) as u8, (n >> 16) as u8, 255]
            })
            .collect();
        Backdrop::new(vec![
            Tile::from_rgba(Rect::new(0.0, 0.0, w as f32, h as f32), w, h, rgba).unwrap(),
        ])
    }

    /// Asserts the tile equals the same pixels of the full export.
    fn assert_tile_matches_export(doc: &Document, backdrop: &Backdrop, id: ShapeId) {
        let mut r = renderer();
        let export = r.render(doc, backdrop).unwrap();
        let origin = PixelRect::enclosing(&doc.selection().unwrap()).unwrap();
        let plan = effect_plan(doc, id).unwrap();
        let tile = r
            .render_effect(doc, backdrop, &plan, Quality::Exact)
            .unwrap();
        assert!(tile.exact);
        assert_eq!(tile.bounds, plan.tile.to_rect());
        assert_eq!(
            (tile.pixmap.width(), tile.pixmap.height()),
            (plan.tile.width, plan.tile.height)
        );
        for y in 0..plan.tile.height {
            for x in 0..plan.tile.width {
                let ex = (plan.tile.x - origin.x) as u32 + x;
                let ey = (plan.tile.y - origin.y) as u32 + y;
                assert_eq!(
                    pixel(&tile.pixmap, x, y),
                    pixel(&export, ex, ey),
                    "at tile {x},{y}"
                );
            }
        }
    }

    #[test]
    fn effect_tile_is_identical_to_the_export() {
        let backdrop = noise_backdrop(96, 96);
        let mut doc = doc_with_selection(Rect::new(8.0, 8.0, 80.0, 80.0));
        doc.add(ShapeKind::Rect {
            rect: Rect::new(20.0, 20.0, 40.0, 40.0),
            outline: Outline {
                stroke: Some(Stroke {
                    color: RED,
                    width: 3.0,
                }),
                fill: None,
            },
        });
        let blur = doc.add(ShapeKind::Blur {
            rect: Rect::new(30.5, 28.0, 30.0, 25.25),
            radius: 4.0,
        });
        // Drawn above the blur, so it must not appear in the tile.
        doc.add(ShapeKind::Rect {
            rect: Rect::new(32.0, 30.0, 10.0, 10.0),
            outline: Outline {
                stroke: None,
                fill: Some(RED),
            },
        });
        let plan = effect_plan(&doc, blur).unwrap();
        assert_eq!(plan.shapes.len(), 2);
        let tile = renderer()
            .render_effect(&doc, &backdrop, &plan, Quality::Exact)
            .unwrap();
        assert_ne!(pixel(&tile.pixmap, 5, 5), [0xef, 0x44, 0x44, 255]);

        doc.remove(doc.shapes()[2].id);
        assert_tile_matches_export(&doc, &backdrop, blur);
    }

    #[test]
    fn stacked_effects_and_selection_edges_stay_exact() {
        let backdrop = noise_backdrop(96, 96);
        let mut doc = doc_with_selection(Rect::new(10.0, 10.0, 60.0, 60.0));
        // Lower effect reaching outside the selection and only partly under the upper one.
        let lower = doc.add(ShapeKind::Obfuscate {
            rect: Rect::new(0.0, 20.0, 45.0, 30.0),
            block_size: 6.0,
            seed: 3,
        });
        let upper = doc.add(ShapeKind::Blur {
            rect: Rect::new(40.0, 30.0, 50.0, 30.0),
            radius: 5.0,
        });
        let plan = effect_plan(&doc, upper).unwrap();
        assert_eq!(plan.shapes, vec![lower, upper]);
        assert!(
            plan.render.width > plan.tile.width,
            "must grow to cover the lower effect"
        );
        assert_tile_matches_export(&doc, &backdrop, upper);
        // A tile holds its effect over what lies beneath, so compare without the blur above.
        doc.remove(upper);
        assert_tile_matches_export(&doc, &backdrop, lower);
    }

    #[test]
    fn effects_outside_the_selection_have_no_plan() {
        let mut doc = doc_with_selection(Rect::new(0.0, 0.0, 20.0, 20.0));
        let id = doc.add(ShapeKind::Blur {
            rect: Rect::new(40.0, 40.0, 10.0, 10.0),
            radius: 4.0,
        });
        assert_eq!(effect_plan(&doc, id), None);
    }

    #[test]
    fn draft_blur_is_smaller_and_close_to_exact() {
        let backdrop = checkerboard();
        let mut doc = doc_with_selection(Rect::new(0.0, 0.0, 64.0, 64.0));
        let id = doc.add(ShapeKind::Blur {
            rect: Rect::new(0.0, 0.0, 64.0, 64.0),
            radius: 9.0,
        });
        let plan = effect_plan(&doc, id).unwrap();
        let mut r = renderer();
        let exact = r
            .render_effect(&doc, &backdrop, &plan, Quality::Exact)
            .unwrap();
        let draft = r
            .render_effect(&doc, &backdrop, &plan, Quality::Draft)
            .unwrap();
        assert!(!draft.exact);
        assert_eq!(draft.pixmap.width(), 16);
        assert_eq!(draft.bounds, Rect::new(0.0, 0.0, 64.0, 64.0));
        let (mut total, mut n) = (0u32, 0u32);
        for y in 0..draft.pixmap.height() {
            for x in 0..draft.pixmap.width() {
                let e = pixel(&exact.pixmap, x * 4 + 2, y * 4 + 2);
                let d = pixel(&draft.pixmap, x, y);
                total += e[0].abs_diff(d[0]) as u32;
                n += 1;
            }
        }
        assert!(total / n < 6, "mean difference {}", total / n);
    }

    #[test]
    fn draft_obfuscate_is_close_to_exact() {
        let backdrop = noise_backdrop(96, 96);
        let mut doc = doc_with_selection(Rect::new(0.0, 0.0, 96.0, 96.0));
        let id = doc.add(ShapeKind::Obfuscate {
            rect: Rect::new(8.0, 8.0, 80.0, 64.0),
            block_size: 16.0,
            seed: 9,
        });
        let plan = effect_plan(&doc, id).unwrap();
        let mut r = renderer();
        let exact = r
            .render_effect(&doc, &backdrop, &plan, Quality::Exact)
            .unwrap();
        let draft = r
            .render_effect(&doc, &backdrop, &plan, Quality::Draft)
            .unwrap();
        assert!(!draft.exact);
        assert_eq!((draft.pixmap.width(), draft.pixmap.height()), (20, 16));
        assert_eq!(draft.bounds, Rect::new(8.0, 8.0, 80.0, 64.0));
        let (mut total, mut n) = (0u32, 0u32);
        for by in 0..4 {
            for bx in 0..5 {
                let e = pixel(&exact.pixmap, bx * 16 + 8, by * 16 + 8);
                let d = pixel(&draft.pixmap, bx * 4 + 2, by * 4 + 2);
                total += (0..3).map(|c| e[c].abs_diff(d[c]) as u32).sum::<u32>();
                n += 3;
            }
        }
        assert!(
            total / n < 8,
            "mean difference at block centres: {}",
            total / n
        );
    }

    #[test]
    fn threaded_blur_equals_single_threaded() {
        let (w, h) = (640usize, 400usize);
        let source: Vec<[u8; 4]> = (0..w * h)
            .map(|i| {
                let n = splitmix64(i as u64);
                [n as u8, (n >> 8) as u8, (n >> 16) as u8, 255]
            })
            .collect();
        let mut threaded = source.clone();
        let mut scratch = vec![[0u8; 4]; w * h];
        box_blur(&mut threaded, &mut scratch, w, h, 5);

        let inv = (1u32 << 24) / 11;
        let mut single = source;
        blur_rows(&single, &mut scratch, w, 5, inv);
        blur_columns(&scratch, &mut single, 0, w, h, 5, inv);
        assert!(threaded == single);
    }

    #[test]
    fn line_geometry_shortens_the_shaft_only_under_arrowheads() {
        let style = LineStyle {
            stroke: Stroke {
                color: RED,
                width: 4.0,
            },
            dashed: true,
            arrow_start: false,
            arrow_end: true,
        };
        let g = line_geometry(Point::new(0.0, 0.0), Point::new(100.0, 0.0), &style).unwrap();
        assert_eq!(g.shaft.0, Point::new(0.0, 0.0));
        assert!(g.shaft.1.x < 100.0);
        assert_eq!(g.heads.len(), 1);
        assert_eq!(g.heads[0][0], Point::new(100.0, 0.0));
        assert_eq!(g.dash, Some([12.0, 8.0]));
        assert!(!g.round_caps);
        assert_eq!(
            line_geometry(Point::new(1.0, 1.0), Point::new(1.2, 1.0), &style),
            None
        );
    }

    #[test]
    fn backdrop_stitches_tiles_pixel_exactly() {
        let backdrop = Backdrop::new(vec![
            solid_tile(Rect::new(0.0, 0.0, 10.0, 10.0), 10, 10, [255, 0, 0, 255]),
            solid_tile(Rect::new(10.0, 0.0, 10.0, 10.0), 10, 10, [0, 0, 255, 255]),
        ]);
        let out = backdrop.render(PixelRect {
            x: 5,
            y: 2,
            width: 10,
            height: 4,
        });
        assert_eq!(pixel(&out, 4, 0), [255, 0, 0, 255]);
        assert_eq!(pixel(&out, 5, 3), [0, 0, 255, 255]);
    }

    #[test]
    fn lower_dpi_tile_is_scaled_to_its_canvas_bounds() {
        let backdrop = Backdrop::new(vec![solid_tile(
            Rect::new(0.0, 0.0, 20.0, 20.0),
            10,
            10,
            [0, 255, 0, 255],
        )]);
        let out = backdrop.render(PixelRect::enclosing(&Rect::new(0.0, 0.0, 20.0, 20.0)).unwrap());
        assert_eq!(pixel(&out, 10, 10), [0, 255, 0, 255]);
        assert_eq!(pixel(&out, 18, 18)[1], 255);
    }

    #[test]
    fn stroked_rect_paints_only_its_outline() {
        let backdrop = Backdrop::new(vec![solid_tile(
            Rect::new(0.0, 0.0, 100.0, 100.0),
            100,
            100,
            [0, 0, 0, 255],
        )]);
        let mut doc = doc_with_selection(Rect::new(0.0, 0.0, 100.0, 100.0));
        doc.add(ShapeKind::Rect {
            rect: Rect::new(20.0, 20.0, 60.0, 60.0),
            outline: Outline {
                stroke: Some(Stroke {
                    color: RED,
                    width: 4.0,
                }),
                fill: None,
            },
        });
        let out = renderer().render(&doc, &backdrop).unwrap();
        assert_eq!(pixel(&out, 20, 50), [0xef, 0x44, 0x44, 255]);
        assert_eq!(pixel(&out, 50, 50), [0, 0, 0, 255]);
        assert_eq!(pixel(&out, 5, 5), [0, 0, 0, 255]);
    }

    fn freehand_doc(
        points: Vec<Point>,
        color: Color,
        pattern: StrokePattern,
    ) -> (Document, Backdrop) {
        let backdrop = Backdrop::new(vec![solid_tile(
            Rect::new(0.0, 0.0, 100.0, 100.0),
            100,
            100,
            [0, 0, 0, 255],
        )]);
        let mut doc = doc_with_selection(Rect::new(0.0, 0.0, 100.0, 100.0));
        doc.add(ShapeKind::Freehand {
            points,
            style: FreehandStyle {
                stroke: Stroke { color, width: 6.0 },
                pattern,
                highlighter: false,
            },
        });
        (doc, backdrop)
    }

    #[test]
    fn translucent_freehand_does_not_darken_where_it_crosses_itself() {
        let loop_points = [(10.0, 50.0), (90.0, 50.0), (60.0, 20.0), (50.0, 90.0)]
            .map(|(x, y)| Point::new(x, y))
            .to_vec();
        let (doc, backdrop) = freehand_doc(
            loop_points,
            Color::rgb(0xffffff).with_alpha(0x80),
            StrokePattern::Solid,
        );
        let out = renderer().render(&doc, &backdrop).unwrap();
        let single = pixel(&out, 20, 50);
        assert!(single[0] > 100, "{single:?}");
        let crossing = (40..60)
            .flat_map(|x| (40..60).map(move |y| (x, y)))
            .map(|(x, y)| pixel(&out, x, y)[0])
            .max()
            .unwrap();
        assert!(crossing <= single[0] + 1, "{crossing} vs {single:?}");
    }

    #[test]
    fn dotted_freehand_draws_separate_round_dots() {
        let (doc, backdrop) = freehand_doc(
            vec![Point::new(10.0, 50.0), Point::new(90.0, 50.0)],
            WHITE,
            StrokePattern::Dotted,
        );
        let out = renderer().render(&doc, &backdrop).unwrap();
        // Dots every 12 px from x = 10, each 6 px across.
        assert_eq!(pixel(&out, 10, 50), [255, 255, 255, 255]);
        assert_eq!(pixel(&out, 22, 50), [255, 255, 255, 255]);
        assert_eq!(pixel(&out, 16, 50), [0, 0, 0, 255]);
        assert_eq!(pixel(&out, 10, 46), [0, 0, 0, 255]);
    }

    #[test]
    fn dashed_freehand_shows_dashes_of_three_widths_and_gaps_of_two() {
        let (doc, backdrop) = freehand_doc(
            vec![Point::new(10.0, 50.0), Point::new(90.0, 50.0)],
            WHITE,
            StrokePattern::Dashed,
        );
        let out = renderer().render(&doc, &backdrop).unwrap();
        // With caps the first dash covers x 7..25, the gap 25..37, the next dash 37..55.
        for x in [8, 16, 23, 38, 53] {
            assert_eq!(pixel(&out, x, 50), [255, 255, 255, 255], "x = {x}");
        }
        for x in [27, 30, 34] {
            assert_eq!(pixel(&out, x, 50), [0, 0, 0, 255], "x = {x}");
        }
    }

    #[test]
    fn a_freehand_click_draws_a_dot() {
        let (doc, backdrop) =
            freehand_doc(vec![Point::new(50.0, 50.0)], WHITE, StrokePattern::Solid);
        let out = renderer().render(&doc, &backdrop).unwrap();
        assert_eq!(pixel(&out, 50, 50), [255, 255, 255, 255]);
        assert_eq!(pixel(&out, 50, 56), [0, 0, 0, 255]);
    }

    #[test]
    fn export_is_cropped_to_the_selection() {
        let doc = doc_with_selection(Rect::new(10.0, 20.0, 30.0, 15.0));
        let out = renderer().render(&doc, &checkerboard()).unwrap();
        assert_eq!((out.width(), out.height()), (30, 15));
        // Canvas (10,20) is a white square of the checkerboard.
        assert_eq!(pixel(&out, 0, 0), [255, 255, 255, 255]);
    }

    #[test]
    fn blur_smooths_inside_and_leaves_outside_untouched() {
        let backdrop = checkerboard();
        let mut doc = doc_with_selection(Rect::new(0.0, 0.0, 64.0, 64.0));
        doc.add(ShapeKind::Blur {
            rect: Rect::new(16.0, 16.0, 32.0, 32.0),
            radius: 3.0,
        });
        let out = renderer().render(&doc, &backdrop).unwrap();
        let inside = pixel(&out, 32, 32)[0];
        assert!(
            (100..=155).contains(&inside),
            "blurred checkerboard should be grey, got {inside}"
        );
        assert_eq!(pixel(&out, 2, 2), [255, 255, 255, 255]);
        assert_eq!(pixel(&out, 3, 2), [0, 0, 0, 255]);
    }

    fn obfuscated(backdrop: &Backdrop, size: f32, block_size: f32, seed: u64) -> Pixmap {
        let area = Rect::new(0.0, 0.0, size, size);
        let mut doc = doc_with_selection(area);
        doc.add(ShapeKind::Obfuscate {
            rect: area,
            block_size,
            seed,
        });
        renderer().render(&doc, backdrop).unwrap()
    }

    #[test]
    fn obfuscate_is_deterministic_per_seed() {
        let backdrop = noise_backdrop(64, 64);
        let (a, b, c) = (
            obfuscated(&backdrop, 64.0, 8.0, 1),
            obfuscated(&backdrop, 64.0, 8.0, 1),
            obfuscated(&backdrop, 64.0, 8.0, 2),
        );
        assert_eq!(a.data(), b.data());
        assert_ne!(a.data(), c.data());
    }

    #[test]
    fn obfuscate_removes_fine_detail() {
        let out = obfuscated(&checkerboard(), 64.0, 8.0, 1);
        let (p, q) = (pixel(&out, 10, 10), pixel(&out, 11, 10));
        assert!(
            p[0].abs_diff(q[0]) < 8,
            "1px detail must be gone: {p:?} vs {q:?}"
        );
    }

    #[test]
    fn obfuscate_only_uses_colors_from_the_content() {
        // Every pixel is some red between 200 and 255, with no green or blue.
        let (w, h) = (96u32, 96u32);
        let rgba = (0..w * h)
            .flat_map(|i| [200 + (splitmix64(i as u64) % 56) as u8, 0, 0, 255])
            .collect();
        let reds = Backdrop::new(vec![
            Tile::from_rgba(Rect::new(0.0, 0.0, 96.0, 96.0), w, h, rgba).unwrap(),
        ]);
        let out = obfuscated(&reds, 96.0, 8.0, 5);
        for p in out.pixels() {
            assert!(p.red() >= 200 && p.green() == 0 && p.blue() == 0, "{p:?}");
        }
    }

    #[test]
    fn obfuscate_follows_the_content_at_large_scale() {
        // Black left half, white right half: scrambled near the boundary, but each side
        // keeps its own colour away from it.
        let (w, h) = (192u32, 64u32);
        let rgba = (0..w * h)
            .flat_map(|i| {
                let v = if i % w < w / 2 { 0 } else { 255 };
                [v, v, v, 255]
            })
            .collect();
        let halves = Backdrop::new(vec![
            Tile::from_rgba(Rect::new(0.0, 0.0, 192.0, 64.0), w, h, rgba).unwrap(),
        ]);
        let mut doc = doc_with_selection(Rect::new(0.0, 0.0, 192.0, 64.0));
        doc.add(ShapeKind::Obfuscate {
            rect: Rect::new(0.0, 0.0, 192.0, 64.0),
            block_size: 8.0,
            seed: 11,
        });
        let out = renderer().render(&doc, &halves).unwrap();
        assert!(pixel(&out, 8, 32)[0] < 16);
        assert!(pixel(&out, 183, 32)[0] > 239);
    }

    #[test]
    fn steps_render_their_derived_number() {
        let backdrop = Backdrop::new(vec![solid_tile(
            Rect::new(0.0, 0.0, 80.0, 80.0),
            80,
            80,
            [0, 0, 0, 255],
        )]);
        let mut doc = doc_with_selection(Rect::new(0.0, 0.0, 80.0, 80.0));
        doc.add(ShapeKind::Step {
            center: Point::new(40.0, 40.0),
            style: StepStyle {
                diameter: 48.0,
                fill: RED,
                text: WHITE,
                shape: StepShape::Circle,
            },
        });
        let out = renderer().render(&doc, &backdrop).unwrap();
        let disc = (20..60)
            .flat_map(|y| (20..60).map(move |x| (x, y)))
            .map(|(x, y)| pixel(&out, x, y));
        let (mut fill, mut text) = (0, 0);
        for p in disc {
            if p == [0xef, 0x44, 0x44, 255] {
                fill += 1;
            } else if p[0] > 240 && p[1] > 240 && p[2] > 240 {
                text += 1;
            }
        }
        assert!(fill > 600 && text > 20, "fill {fill}, text {text}");
    }

    #[test]
    fn text_is_measured_and_stays_within_its_extent() {
        let style = TextStyle {
            color: WHITE,
            font_size: 20.0,
            background: Some(RED),
        };
        let mut r = renderer();
        let extent = r.measure_text("Hello", &style);
        assert!(extent.width > 30.0 && extent.height > 20.0, "{extent:?}");

        let backdrop = Backdrop::new(vec![solid_tile(
            Rect::new(0.0, 0.0, 200.0, 100.0),
            200,
            100,
            [0, 0, 0, 255],
        )]);
        let mut doc = doc_with_selection(Rect::new(0.0, 0.0, 200.0, 100.0));
        let origin = Point::new(10.0, 10.0);
        doc.add(ShapeKind::Text {
            origin,
            extent,
            content: "Hello".into(),
            style,
        });
        let out = r.render(&doc, &backdrop).unwrap();
        let bounds = Rect::from_origin_size(origin, extent).inflate(1.0);
        let mut white_inside = 0;
        for y in 0..100 {
            for x in 0..200 {
                let p = pixel(&out, x, y);
                let inside = bounds.contains(Point::new(x as f32, y as f32));
                if !inside {
                    assert_eq!(p, [0, 0, 0, 255], "paint outside text extent at {x},{y}");
                } else if p[0] > 240 && p[1] > 240 {
                    white_inside += 1;
                }
            }
        }
        assert!(white_inside > 20);
    }
}
