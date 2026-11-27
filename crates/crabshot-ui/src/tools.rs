use crabshot_core::{
    document::{
        Color, FreehandStyle, LineStyle, Outline, ShapeKind, StepShape, StepStyle, Stroke,
        StrokePattern, TextStyle,
    },
    geometry::{Point, Rect},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Rect,
    Ellipse,
    Line,
    Pen,
    Highlighter,
    Text,
    Blur,
    Obfuscate,
    Step,
}

impl Tool {
    pub const ALL: [Tool; 9] = [
        Tool::Rect,
        Tool::Ellipse,
        Tool::Line,
        Tool::Pen,
        Tool::Highlighter,
        Tool::Text,
        Tool::Blur,
        Tool::Obfuscate,
        Tool::Step,
    ];

    pub fn icon(self) -> &'static str {
        match self {
            Tool::Rect => "icons/square.svg",
            Tool::Ellipse => "icons/circle.svg",
            Tool::Line => "icons/arrow-up-right.svg",
            Tool::Pen => "icons/pencil.svg",
            Tool::Highlighter => "icons/highlighter.svg",
            Tool::Text => "icons/type.svg",
            Tool::Blur => "icons/droplets.svg",
            Tool::Obfuscate => "icons/grid-3x3.svg",
            Tool::Step => "icons/list-ordered.svg",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Tool::Rect => "tool-rect",
            Tool::Ellipse => "tool-ellipse",
            Tool::Line => "tool-line",
            Tool::Pen => "tool-pen",
            Tool::Highlighter => "tool-highlighter",
            Tool::Text => "tool-text",
            Tool::Blur => "tool-blur",
            Tool::Obfuscate => "tool-obfuscate",
            Tool::Step => "tool-step",
        }
    }

    pub fn for_shape(kind: &ShapeKind) -> Tool {
        match kind {
            ShapeKind::Rect { .. } => Tool::Rect,
            ShapeKind::Ellipse { .. } => Tool::Ellipse,
            ShapeKind::Line { .. } => Tool::Line,
            ShapeKind::Freehand { style, .. } if style.highlighter => Tool::Highlighter,
            ShapeKind::Freehand { .. } => Tool::Pen,
            ShapeKind::Text { .. } => Tool::Text,
            ShapeKind::Blur { .. } => Tool::Blur,
            ShapeKind::Obfuscate { .. } => Tool::Obfuscate,
            ShapeKind::Step { .. } => Tool::Step,
        }
    }

    /// The range the options panel's size slider covers, in logical pixels.
    pub fn size_range(self) -> (f32, f32) {
        match self {
            Tool::Rect | Tool::Ellipse | Tool::Line | Tool::Pen => (1.0, 20.0),
            Tool::Highlighter => (6.0, 40.0),
            Tool::Text => (10.0, 72.0),
            Tool::Blur => (1.0, 24.0),
            Tool::Obfuscate => (4.0, 32.0),
            Tool::Step => (16.0, 64.0),
        }
    }

    pub fn size_label(self) -> &'static str {
        match self {
            Tool::Rect | Tool::Ellipse | Tool::Line | Tool::Pen => "Width",
            Tool::Highlighter | Tool::Text | Tool::Step => "Size",
            Tool::Blur => "Strength",
            Tool::Obfuscate => "Block",
        }
    }

    /// Freehand tools always draw: pressing on an annotation starts a stroke over it rather
    /// than grabbing it.
    pub fn draws_over_shapes(self) -> bool {
        matches!(self, Tool::Pen | Tool::Highlighter)
    }

    /// The colour rows the options panel shows for this tool, top to bottom.
    pub fn color_rows(self) -> &'static [ColorRow] {
        const fn row(slot: ColorSlot, label: &'static str, toggle: Option<Toggle>) -> ColorRow {
            ColorRow {
                slot,
                label,
                toggle,
            }
        }
        const SHAPE: &[ColorRow] = &[
            row(ColorSlot::Primary, "Stroke", Some(Toggle::Stroke)),
            row(ColorSlot::Fill, "Fill", Some(Toggle::Fill)),
        ];
        const SINGLE: &[ColorRow] = &[row(ColorSlot::Primary, "Color", None)];
        const HIGHLIGHT: &[ColorRow] = &[row(ColorSlot::Highlight, "Color", None)];
        const TEXT: &[ColorRow] = &[
            row(ColorSlot::Primary, "Text", None),
            row(
                ColorSlot::Background,
                "Background",
                Some(Toggle::TextBackground),
            ),
        ];
        match self {
            Tool::Rect | Tool::Ellipse => SHAPE,
            Tool::Line | Tool::Pen | Tool::Step => SINGLE,
            Tool::Highlighter => HIGHLIGHT,
            Tool::Text => TEXT,
            Tool::Blur | Tool::Obfuscate => &[],
        }
    }
}

/// `Primary` is the main colour of every tool (stroke, line, pen, text, step) and carries
/// over when switching tools. Shape fill, text background and the highlighter each keep
/// their own colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorSlot {
    Primary,
    Fill,
    Background,
    Highlight,
}

impl ColorSlot {
    pub fn presets(self) -> &'static [Color] {
        match self {
            ColorSlot::Highlight => &HIGHLIGHT_COLORS,
            _ => &STANDARD_COLORS,
        }
    }

    /// Whether any colour and opacity can be chosen, or only the presets.
    pub fn is_custom(self) -> bool {
        self != ColorSlot::Highlight
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Toggle {
    Stroke,
    Fill,
    TextBackground,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ColorRow {
    pub slot: ColorSlot,
    pub label: &'static str,
    /// Rows without a toggle are always on.
    pub toggle: Option<Toggle>,
}

pub const STANDARD_COLORS: [Color; 5] = [
    Color::rgb(0xef4444),
    Color::rgb(0xeab308),
    Color::rgb(0xf97316),
    Color::rgb(0x3b82f6),
    Color::rgb(0x22c55e),
];

/// Translucent, so what is highlighted stays readable.
pub const HIGHLIGHT_COLORS: [Color; 5] = [
    Color::rgb(0xfacc15).with_alpha(0x66),
    Color::rgb(0x4ade80).with_alpha(0x66),
    Color::rgb(0xf472b6).with_alpha(0x66),
    Color::rgb(0x60a5fa).with_alpha(0x66),
    Color::rgb(0xfb923c).with_alpha(0x66),
];

/// Sizes are in logical pixels; shapes are stored in canvas pixels, hence `scale`.
#[derive(Clone, Debug, PartialEq)]
pub struct ToolSettings {
    pub primary: Color,
    pub fill_color: Color,
    pub background_color: Color,
    pub highlight_color: Color,
    pub stroke: bool,
    pub fill: bool,
    pub stroke_width: f32,
    pub arrow_start: bool,
    pub arrow_end: bool,
    pub dashed: bool,
    pub pen_pattern: StrokePattern,
    pub highlighter_size: f32,
    pub text_size: f32,
    pub text_background: bool,
    pub blur: f32,
    pub obfuscate: f32,
    pub step_size: f32,
    pub step_shape: StepShape,
}

impl Default for ToolSettings {
    fn default() -> Self {
        Self {
            primary: STANDARD_COLORS[0],
            // Translucent yellow: a filled rectangle works as a highlighter out of the box.
            fill_color: STANDARD_COLORS[1].with_alpha(0x59),
            background_color: Color::rgb(0x0c0a09).with_alpha(0xb3),
            highlight_color: HIGHLIGHT_COLORS[0],
            stroke: true,
            fill: false,
            stroke_width: 4.0,
            arrow_start: false,
            arrow_end: true,
            dashed: false,
            pen_pattern: StrokePattern::Solid,
            highlighter_size: 18.0,
            text_size: 24.0,
            text_background: false,
            blur: 6.0,
            obfuscate: 10.0,
            step_size: 32.0,
            step_shape: StepShape::Circle,
        }
    }
}

fn readable_on(background: Color) -> Color {
    let light = background.r as u32 + background.g as u32 + background.b as u32 > 3 * 160;
    if light {
        Color::rgb(0x0c0a09)
    } else {
        Color::rgb(0xfafaf9)
    }
}

impl ToolSettings {
    pub fn color(&self, slot: ColorSlot) -> Color {
        match slot {
            ColorSlot::Primary => self.primary,
            ColorSlot::Fill => self.fill_color,
            ColorSlot::Background => self.background_color,
            ColorSlot::Highlight => self.highlight_color,
        }
    }

    pub fn set_color(&mut self, slot: ColorSlot, color: Color) {
        match slot {
            ColorSlot::Primary => self.primary = color,
            ColorSlot::Fill => self.fill_color = color,
            ColorSlot::Background => self.background_color = color,
            ColorSlot::Highlight => self.highlight_color = color,
        }
    }

    pub fn is_on(&self, toggle: Toggle) -> bool {
        match toggle {
            Toggle::Stroke => self.stroke,
            Toggle::Fill => self.fill,
            Toggle::TextBackground => self.text_background,
        }
    }

    /// Stroke and fill can't both be off, or shapes would be invisible: switching the last
    /// one off switches the other on.
    pub fn set_toggle(&mut self, toggle: Toggle, on: bool) {
        match toggle {
            Toggle::Stroke => {
                self.stroke = on;
                self.fill |= !on;
            }
            Toggle::Fill => {
                self.fill = on;
                self.stroke |= !on;
            }
            Toggle::TextBackground => self.text_background = on,
        }
    }

    pub fn size(&self, tool: Tool) -> f32 {
        match tool {
            Tool::Rect | Tool::Ellipse | Tool::Line | Tool::Pen => self.stroke_width,
            Tool::Highlighter => self.highlighter_size,
            Tool::Text => self.text_size,
            Tool::Blur => self.blur,
            Tool::Obfuscate => self.obfuscate,
            Tool::Step => self.step_size,
        }
    }

    /// Clamped to the tool's range and rounded to whole logical pixels.
    pub fn set_size(&mut self, tool: Tool, size: f32) {
        let (min, max) = tool.size_range();
        let size = size.round().clamp(min, max);
        match tool {
            Tool::Rect | Tool::Ellipse | Tool::Line | Tool::Pen => self.stroke_width = size,
            Tool::Highlighter => self.highlighter_size = size,
            Tool::Text => self.text_size = size,
            Tool::Blur => self.blur = size,
            Tool::Obfuscate => self.obfuscate = size,
            Tool::Step => self.step_size = size,
        }
    }

    fn line_stroke(&self, scale: f32) -> Stroke {
        Stroke {
            color: self.primary,
            width: self.stroke_width * scale,
        }
    }

    pub fn freehand_style(&self, highlighter: bool, scale: f32) -> FreehandStyle {
        FreehandStyle {
            stroke: if highlighter {
                Stroke {
                    color: self.highlight_color,
                    width: self.highlighter_size * scale,
                }
            } else {
                self.line_stroke(scale)
            },
            pattern: if highlighter {
                StrokePattern::Solid
            } else {
                self.pen_pattern
            },
            highlighter,
        }
    }

    pub fn outline(&self, scale: f32) -> Outline {
        Outline {
            stroke: (self.stroke || !self.fill).then(|| self.line_stroke(scale)),
            fill: self.fill.then_some(self.fill_color),
        }
    }

    pub fn line_style(&self, scale: f32) -> LineStyle {
        LineStyle {
            stroke: self.line_stroke(scale),
            dashed: self.dashed,
            arrow_start: self.arrow_start,
            arrow_end: self.arrow_end,
        }
    }

    pub fn text_style(&self, scale: f32) -> TextStyle {
        TextStyle {
            color: self.primary,
            font_size: self.text_size * scale,
            background: self.text_background.then_some(self.background_color),
        }
    }

    pub fn step_style(&self, scale: f32) -> StepStyle {
        StepStyle {
            diameter: self.step_size * scale,
            fill: self.primary,
            text: readable_on(self.primary),
            shape: self.step_shape,
        }
    }

    pub fn blur_radius(&self, scale: f32) -> f32 {
        self.blur * scale
    }

    pub fn obfuscate_block(&self, scale: f32) -> f32 {
        self.obfuscate * scale
    }

    /// The shape a drag from `start` to `end` creates with `tool`, if it is a drag tool.
    pub fn dragged_shape(
        &self,
        tool: Tool,
        start: Point,
        end: Point,
        scale: f32,
        seed: u64,
    ) -> Option<ShapeKind> {
        let rect = Rect::from_points(start, end);
        Some(match tool {
            Tool::Rect => ShapeKind::Rect {
                rect,
                outline: self.outline(scale),
            },
            Tool::Ellipse => ShapeKind::Ellipse {
                rect,
                outline: self.outline(scale),
            },
            Tool::Line => ShapeKind::Line {
                from: start,
                to: end,
                style: self.line_style(scale),
            },
            Tool::Pen | Tool::Highlighter => ShapeKind::Freehand {
                points: if start == end {
                    vec![start]
                } else {
                    vec![start, end]
                },
                style: self.freehand_style(tool == Tool::Highlighter, scale),
            },
            Tool::Blur => ShapeKind::Blur {
                rect,
                radius: self.blur_radius(scale),
            },
            Tool::Obfuscate => ShapeKind::Obfuscate {
                rect,
                block_size: self.obfuscate_block(scale),
                seed,
            },
            Tool::Text | Tool::Step => return None,
        })
    }

    /// Applies the settings that belong to `kind`'s tool, keeping its geometry.
    pub fn restyle(&self, kind: &mut ShapeKind, scale: f32) {
        match kind {
            ShapeKind::Rect { outline, .. } | ShapeKind::Ellipse { outline, .. } => {
                *outline = self.outline(scale)
            }
            ShapeKind::Line { style, .. } => *style = self.line_style(scale),
            ShapeKind::Freehand { style, .. } => {
                *style = self.freehand_style(style.highlighter, scale)
            }
            ShapeKind::Text { style, .. } => *style = self.text_style(scale),
            ShapeKind::Blur { radius, .. } => *radius = self.blur_radius(scale),
            ShapeKind::Obfuscate { block_size, .. } => *block_size = self.obfuscate_block(scale),
            ShapeKind::Step { style, .. } => *style = self.step_style(scale),
        }
    }

    /// Loads `kind`'s style into the settings, so the options panel shows the selected
    /// annotation's values and changing one option leaves its others alone.
    pub fn adopt(&mut self, kind: &ShapeKind, scale: f32) {
        match kind {
            ShapeKind::Rect { outline, .. } | ShapeKind::Ellipse { outline, .. } => {
                self.stroke = outline.stroke.is_some();
                self.fill = outline.fill.is_some();
                if let Some(stroke) = outline.stroke {
                    self.primary = stroke.color;
                    self.stroke_width = stroke.width / scale;
                }
                if let Some(fill) = outline.fill {
                    self.fill_color = fill;
                }
            }
            ShapeKind::Line { style, .. } => {
                self.primary = style.stroke.color;
                self.stroke_width = style.stroke.width / scale;
                self.dashed = style.dashed;
                self.arrow_start = style.arrow_start;
                self.arrow_end = style.arrow_end;
            }
            ShapeKind::Freehand { style, .. } if style.highlighter => {
                self.highlight_color = style.stroke.color;
                self.highlighter_size = style.stroke.width / scale;
            }
            ShapeKind::Freehand { style, .. } => {
                self.primary = style.stroke.color;
                self.stroke_width = style.stroke.width / scale;
                self.pen_pattern = style.pattern;
            }
            ShapeKind::Text { style, .. } => {
                self.primary = style.color;
                self.text_size = style.font_size / scale;
                self.text_background = style.background.is_some();
                if let Some(background) = style.background {
                    self.background_color = background;
                }
            }
            ShapeKind::Blur { radius, .. } => self.blur = radius / scale,
            ShapeKind::Obfuscate { block_size, .. } => self.obfuscate = block_size / scale,
            ShapeKind::Step { style, .. } => {
                self.primary = style.fill;
                self.step_size = style.diameter / scale;
                self.step_shape = style.shape;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stroke_and_fill_toggle_independently_but_never_both_off() {
        let mut s = ToolSettings::default();
        assert!(s.stroke && !s.fill);
        s.set_toggle(Toggle::Fill, true);
        assert!(s.stroke && s.fill);
        s.set_toggle(Toggle::Stroke, false);
        assert!(!s.stroke && s.fill);
        s.set_toggle(Toggle::Fill, false);
        assert!(
            s.stroke && !s.fill,
            "turning off the last one turns the other on"
        );
    }

    #[test]
    fn stroke_and_fill_use_their_own_colors() {
        let mut s = ToolSettings::default();
        s.set_toggle(Toggle::Fill, true);
        s.set_color(ColorSlot::Primary, STANDARD_COLORS[3]);
        s.set_color(ColorSlot::Fill, STANDARD_COLORS[4].with_alpha(0x80));
        s.set_color(ColorSlot::Background, STANDARD_COLORS[0]);
        let outline = s.outline(1.0);
        assert_eq!(outline.stroke.map(|st| st.color), Some(STANDARD_COLORS[3]));
        assert_eq!(outline.fill, Some(STANDARD_COLORS[4].with_alpha(0x80)));
    }

    #[test]
    fn adopting_a_shape_then_restyling_it_changes_nothing() {
        let mut original = ToolSettings::default();
        original.set_toggle(Toggle::Fill, true);
        original.set_toggle(Toggle::Stroke, false);
        original.fill_color = Color::rgb(0x123456).with_alpha(0x33);
        original.set_size(Tool::Rect, 13.0);
        original.pen_pattern = StrokePattern::Dashed;
        original.highlight_color = HIGHLIGHT_COLORS[2];
        original.set_size(Tool::Highlighter, 30.0);
        let (start, end) = (Point::new(0.0, 0.0), Point::new(10.0, 10.0));
        let shapes = [Tool::Rect, Tool::Pen, Tool::Highlighter]
            .map(|tool| original.dragged_shape(tool, start, end, 1.5, 0).unwrap());

        for shape in shapes {
            let mut settings = ToolSettings::default();
            settings.adopt(&shape, 1.5);
            let mut restyled = shape.clone();
            settings.restyle(&mut restyled, 1.5);
            assert_eq!(restyled, shape);
        }
    }

    #[test]
    fn sizes_are_whole_pixels_within_the_tools_range() {
        let mut s = ToolSettings::default();
        for tool in Tool::ALL {
            let (min, max) = tool.size_range();
            s.set_size(tool, min - 5.0);
            assert_eq!(s.size(tool), min);
            s.set_size(tool, max + 5.0);
            assert_eq!(s.size(tool), max);
            s.set_size(tool, (min + max) / 2.0 + 0.3);
            assert_eq!(s.size(tool), ((min + max) / 2.0 + 0.3).round());
        }
        let d = ToolSettings::default();
        for tool in Tool::ALL {
            let (min, max) = tool.size_range();
            assert!((min..=max).contains(&d.size(tool)), "{tool:?}");
        }
    }

    #[test]
    fn pen_and_highlighter_keep_separate_colors_and_sizes() {
        let mut s = ToolSettings::default();
        s.set_size(Tool::Pen, 3.0);
        s.set_size(Tool::Highlighter, 24.0);
        let pen = s.freehand_style(false, 2.0);
        let marker = s.freehand_style(true, 2.0);
        assert_eq!((pen.stroke.color, pen.stroke.width), (s.primary, 6.0));
        assert_eq!(
            (marker.stroke.color, marker.stroke.width),
            (HIGHLIGHT_COLORS[0], 48.0)
        );
        assert!(marker.stroke.color.a < 0xff);
    }
}
