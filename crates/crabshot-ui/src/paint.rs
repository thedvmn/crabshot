//! Draws annotations with GPUI primitives for the live preview. Geometry comes from the same
//! core functions the export renderer uses, so the two agree; only antialiasing can differ.

use std::sync::Arc;

use crabshot_core::{
    document::{Outline, ShapeKind, StepShape},
    geometry::{Point, Rect},
    render::{
        STEP_LABEL_SCALE, STEP_LINE_HEIGHT, Segment, TEXT_LINE_HEIGHT, freehand_geometry,
        line_geometry, text_padding,
    },
};
use gpui::{
    App, BorderStyle, Bounds, Corners, Font, Hsla, LineCap, LineJoin, PathBuilder, PathStyle,
    Pixels, RenderImage, SharedString, StrokeOptions, TextAlign, TextRun, Window, fill, font,
    point, px, quad, size, transparent_black,
};

use crate::theme::color;

/// Maps canvas pixels to window coordinates.
#[derive(Clone, Copy)]
pub struct View {
    /// Canvas pixels per logical pixel.
    pub scale: f32,
    /// The window's top-left in global logical pixels.
    pub origin: Point,
}

impl View {
    pub fn point(&self, p: Point) -> gpui::Point<Pixels> {
        let l = p.scale(1.0 / self.scale) - self.origin;
        point(px(l.x), px(l.y))
    }

    pub fn rect(&self, r: Rect) -> Bounds<Pixels> {
        Bounds::new(
            self.point(r.origin),
            size(self.len(r.size.width), self.len(r.size.height)),
        )
    }

    pub fn len(&self, v: f32) -> Pixels {
        px(v / self.scale)
    }
}

pub enum Item {
    Shape {
        kind: ShapeKind,
        step: Option<u32>,
    },
    /// A CPU-rendered blur/obfuscate tile: `image` stretched over `bounds`, clipped to `clip`.
    Effect {
        image: Arc<RenderImage>,
        bounds: Rect,
        clip: Rect,
    },
}

pub fn paint_item(
    item: &Item,
    view: &View,
    family: &SharedString,
    window: &mut Window,
    cx: &mut App,
) {
    match item {
        Item::Effect {
            image,
            bounds,
            clip,
        } => {
            window
                .paint_image(
                    view.rect(*clip),
                    view.rect(*bounds),
                    Corners::default(),
                    image.clone(),
                    0,
                    false,
                )
                .ok();
        }
        Item::Shape { kind, step } => match kind {
            ShapeKind::Rect { rect, outline } => {
                if let Some(c) = outline.fill {
                    window.paint_quad(fill(view.rect(*rect), color(c)));
                }
                if let Some(stroke) = outline.stroke {
                    window.paint_quad(quad(
                        view.rect(rect.inflate(stroke.width / 2.0)),
                        px(0.0),
                        transparent_black(),
                        view.len(stroke.width),
                        color(stroke.color),
                        BorderStyle::Solid,
                    ));
                }
            }
            ShapeKind::Ellipse { rect, outline } => {
                paint_ellipse(view.rect(*rect), outline, view, window)
            }
            ShapeKind::Line { from, to, style } => {
                let Some(geometry) = line_geometry(*from, *to, style) else {
                    return;
                };
                let paint = color(style.stroke.color);
                let width = view.len(style.stroke.width);
                let mut shaft =
                    PathBuilder::stroke(width).with_style(PathStyle::Stroke(StrokeOptions {
                        line_width: f32::from(width),
                        line_cap: if geometry.round_caps {
                            LineCap::Round
                        } else {
                            LineCap::Butt
                        },
                        ..Default::default()
                    }));
                if let Some([dash, gap]) = geometry.dash {
                    shaft = shaft.dash_array(&[view.len(dash), view.len(gap)]);
                }
                shaft.move_to(view.point(geometry.shaft.0));
                shaft.line_to(view.point(geometry.shaft.1));
                if let Ok(path) = shaft.build() {
                    window.paint_path(path, paint);
                }
                for head in &geometry.heads {
                    let mut builder = PathBuilder::fill();
                    builder.add_polygon(&head.map(|p| view.point(p)), true);
                    if let Ok(path) = builder.build() {
                        window.paint_path(path, paint);
                    }
                }
            }
            ShapeKind::Freehand { points, style } => {
                let Some(geometry) = freehand_geometry(points, style) else {
                    return;
                };
                let width = view.len(style.stroke.width);
                let mut builder =
                    PathBuilder::stroke(width).with_style(PathStyle::Stroke(StrokeOptions {
                        line_width: f32::from(width),
                        line_cap: LineCap::Round,
                        line_join: LineJoin::Round,
                        ..Default::default()
                    }));
                if let Some([dash, gap]) = geometry.dash {
                    builder = builder.dash_array(&[view.len(dash), view.len(gap)]);
                }
                builder.move_to(view.point(geometry.start));
                for segment in &geometry.segments {
                    match *segment {
                        Segment::Line(p) => builder.line_to(view.point(p)),
                        Segment::Quad(c, p) => builder.curve_to(view.point(p), view.point(c)),
                    }
                }
                if let Ok(path) = builder.build() {
                    window.paint_path(path, color(style.stroke.color));
                }
            }
            ShapeKind::Text {
                origin,
                extent,
                content,
                style,
            } => {
                if let Some(bg) = style.background {
                    window.paint_quad(fill(
                        view.rect(Rect::from_origin_size(*origin, *extent)),
                        color(bg),
                    ));
                }
                let pad = text_padding(style);
                let font_size = view.len(style.font_size);
                let line_height = font_size * TEXT_LINE_HEIGHT;
                let top_left = view.point(*origin + Point::new(pad, pad));
                for (i, line) in content.split('\n').enumerate() {
                    if line.is_empty() {
                        continue;
                    }
                    let at = top_left + point(px(0.0), line_height * i as f32);
                    paint_text(
                        line,
                        font(family.clone()),
                        font_size,
                        line_height,
                        color(style.color),
                        window,
                        cx,
                        |_| at,
                    );
                }
            }
            ShapeKind::Step { center, style } => {
                let bounds = view.rect(kind.bounds());
                let radius = match style.shape {
                    StepShape::Circle => bounds.size.width / 2.0,
                    StepShape::Square => px(0.0),
                };
                window.paint_quad(quad(
                    bounds,
                    radius,
                    color(style.fill),
                    px(0.0),
                    transparent_black(),
                    BorderStyle::Solid,
                ));
                let font_size = view.len(style.diameter * STEP_LABEL_SCALE);
                let line_height = font_size * STEP_LINE_HEIGHT;
                let middle = view.point(*center);
                let label = step.unwrap_or(0).to_string();
                paint_text(
                    &label,
                    font(family.clone()).bold(),
                    font_size,
                    line_height,
                    color(style.text),
                    window,
                    cx,
                    |width| point(middle.x - width / 2.0, middle.y - line_height / 2.0),
                );
            }
            // Effects reach the preview as `Item::Effect` tiles.
            ShapeKind::Blur { .. } | ShapeKind::Obfuscate { .. } => {}
        },
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_text(
    text: &str,
    font: Font,
    font_size: Pixels,
    line_height: Pixels,
    color: Hsla,
    window: &mut Window,
    cx: &mut App,
    origin: impl FnOnce(Pixels) -> gpui::Point<Pixels>,
) {
    let text: SharedString = text.to_owned().into();
    let run = TextRun {
        len: text.len(),
        font,
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let shaped = window
        .text_system()
        .shape_line(text, font_size, &[run], None);
    let at = origin(shaped.width());
    shaped
        .paint(at, line_height, TextAlign::Left, None, window, cx)
        .ok();
}

fn paint_ellipse(bounds: Bounds<Pixels>, outline: &Outline, view: &View, window: &mut Window) {
    if bounds.size.width < px(0.5) || bounds.size.height < px(0.5) {
        return;
    }
    let trace = |builder: &mut PathBuilder| {
        let radii = point(bounds.size.width / 2.0, bounds.size.height / 2.0);
        let middle = bounds.center().y;
        let (left, right) = (point(bounds.left(), middle), point(bounds.right(), middle));
        builder.move_to(left);
        builder.arc_to(radii, px(0.0), false, true, right);
        builder.arc_to(radii, px(0.0), false, true, left);
        builder.close();
    };
    if let Some(c) = outline.fill {
        let mut builder = PathBuilder::fill();
        trace(&mut builder);
        if let Ok(path) = builder.build() {
            window.paint_path(path, color(c));
        }
    }
    if let Some(stroke) = outline.stroke {
        let mut builder = PathBuilder::stroke(view.len(stroke.width));
        trace(&mut builder);
        if let Ok(path) = builder.build() {
            window.paint_path(path, color(stroke.color));
        }
    }
}
