use std::{cell::RefCell, collections::HashMap, rc::Rc, sync::Arc, time::Duration};

use crabshot_capture::{CaptureSet, Monitor};
use crabshot_core::{
    document::{
        Color, Document, Handle, Hit, HitPart, ShapeId, ShapeKind, simplify, smooth_stroke,
    },
    geometry::{Point, Rect},
    history::History,
    placement::{Toolbar, ToolbarLayout, monitor_for, place_panel, place_toolbars},
    render::{Backdrop, EffectPlan, Quality, Renderer, effect_plan},
    selection,
};
use gpui::{App, Context, CursorStyle, EventEmitter, Global, RenderImage, SharedString, Task};
use image::{Frame, RgbaImage};
use tiny_skia::Pixmap;

use crate::{
    picker::SLIDER_KNOB,
    toolbar::{ACTIONS_BAR_SIZE, TOOLS_BAR_SIZE, options_panel_size, tool_button_offset},
    tools::{ColorSlot, Toggle, Tool, ToolSettings},
};

/// How far along a freehand stroke, in logical px, each sample is averaged with its
/// neighbours.
const STROKE_SMOOTHING: f32 = 3.5;

/// The annotation renderer is expensive to create (it loads system fonts), so one instance
/// is shared by every session.
pub struct SharedRenderer(pub Rc<RefCell<Renderer>>);

impl Global for SharedRenderer {}

pub struct MonitorView {
    pub monitor: Monitor,
    pub image: Arc<RenderImage>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bar {
    Tools,
    Actions,
}

pub enum SessionEvent {
    Copy(Arc<Pixmap>),
    Save(Arc<Pixmap>),
    Close,
}

/// Toolbar rectangles in global logical pixels, on the monitor at `monitor`.
pub struct ToolbarLayoutInfo {
    pub monitor: usize,
    pub tools: Rect,
    pub actions: Rect,
    pub options: Option<(Tool, Rect)>,
}

struct CachedEffect {
    plan: EffectPlan,
    /// The shapes the tile was rendered from, with step numbers, to detect changes.
    deps: Vec<(ShapeKind, Option<u32>)>,
    exact: bool,
    image: Arc<RenderImage>,
    bounds: Rect,
    clip: Rect,
}

/// The colour picker's text field: which colour it edits and what has been typed.
pub struct ColorInput {
    pub slot: ColorSlot,
    /// The hex field's contents, which may be mid-edit and not yet a valid colour.
    pub text: String,
    /// Hue (degrees), saturation and brightness. Kept alongside the colour because RGB
    /// forgets the hue of greys and the saturation of black.
    pub hsv: (f32, f32, f32),
}

impl ColorInput {
    pub fn is_valid(&self) -> bool {
        Color::from_hex(&self.text).is_some()
    }

    fn show(&mut self, color: Color) {
        self.text = color.to_hex();
        let (h, s, v) = color.to_hsv();
        self.hsv = match (s == 0.0, v == 0.0) {
            (_, true) => (self.hsv.0, self.hsv.1, 0.0),
            (true, false) => (self.hsv.0, 0.0, v),
            _ => (h, s, v),
        };
    }
}

/// A draggable control in the options panel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Control {
    /// The size slider of the tool whose options are shown.
    Size,
    Opacity(ColorSlot),
    Brightness(ColorSlot),
    Wheel(ColorSlot),
}

enum Drag {
    None,
    Selecting {
        anchor: Point,
    },
    MoveSelection {
        start: Point,
        original: Rect,
    },
    ResizeSelection {
        handle: Handle,
        original: Rect,
    },
    Drawing {
        id: ShapeId,
        start: Point,
    },
    /// A pen or highlighter stroke; the shape holds the smoothed `raw` samples.
    Stroke {
        id: ShapeId,
        start: Point,
        raw: Vec<Point>,
    },
    MoveShape {
        id: ShapeId,
        start: Point,
        original: ShapeKind,
    },
    ResizeShape {
        id: ShapeId,
        handle: Handle,
        original: ShapeKind,
    },
    Toolbar {
        bar: Bar,
        grab: Point,
    },
    /// `bounds` is the control's rectangle in global logical pixels.
    Control {
        control: Control,
        bounds: Rect,
    },
}

pub struct Session {
    pub monitors: Vec<MonitorView>,
    /// Canvas pixels per logical pixel.
    pub scale: f32,
    desktop: Rect,
    backdrop: Backdrop,
    history: History,
    /// The in-progress edit; committed to `history` when the gesture ends.
    draft: Option<Document>,
    generation: u64,
    effects: HashMap<ShapeId, CachedEffect>,
    effects_state: Option<(u64, bool)>,
    stale_images: Vec<Arc<RenderImage>>,
    drag: Drag,
    pub tool: Option<Tool>,
    pub settings: ToolSettings,
    pub selected: Option<ShapeId>,
    pub editing_text: Option<ShapeId>,
    /// Whether the tool-options panel is shown. Off until the user asks for it, so it never
    /// covers the canvas uninvited.
    pub options_visible: bool,
    pub color_input: Option<ColorInput>,
    /// A slider or the wheel is being dragged: restyle the draft, commit once on release.
    adjusting: bool,
    pub cursor: CursorStyle,
    bar_positions: [Option<Point>; 2],
    pub toast: Option<SharedString>,
    toast_task: Option<Task<()>>,
    next_seed: u64,
}

impl EventEmitter<SessionEvent> for Session {}

impl Session {
    pub fn new(capture: &CaptureSet) -> Self {
        let backdrop = capture.backdrop();
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos() as u64);
        Self {
            monitors: capture
                .captures
                .iter()
                .map(|c| MonitorView {
                    monitor: c.monitor.clone(),
                    image: bgra_image(c.width, c.height, c.rgba.clone()),
                })
                .collect(),
            scale: capture.canvas_scale(),
            desktop: backdrop.bounds().unwrap_or_default(),
            backdrop,
            history: History::new(Document::new()),
            draft: None,
            generation: 0,
            effects: HashMap::new(),
            effects_state: None,
            stale_images: Vec::new(),
            drag: Drag::None,
            tool: None,
            settings: ToolSettings::default(),
            selected: None,
            editing_text: None,
            options_visible: false,
            color_input: None,
            adjusting: false,
            cursor: CursorStyle::Crosshair,
            bar_positions: [None, None],
            toast: None,
            toast_task: None,
            next_seed: seed,
        }
    }

    pub fn doc(&self) -> &Document {
        self.draft
            .as_ref()
            .unwrap_or_else(|| self.history.current())
    }

    pub fn selection(&self) -> Option<Rect> {
        self.doc().selection()
    }

    pub fn is_selecting(&self) -> bool {
        matches!(self.drag, Drag::Selecting { .. })
    }

    pub fn can_undo(&self) -> bool {
        self.draft.is_some() || self.history.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.history.can_redo()
    }

    fn tolerance(&self) -> f32 {
        5.0 * self.scale
    }

    fn handle_radius(&self) -> f32 {
        8.0 * self.scale
    }

    fn renderer(cx: &App) -> Rc<RefCell<Renderer>> {
        cx.global::<SharedRenderer>().0.clone()
    }

    fn changed(&mut self) {
        self.generation += 1;
    }

    fn draft_mut(&mut self) -> &mut Document {
        self.generation += 1;
        self.draft
            .get_or_insert_with(|| (**self.history.current()).clone())
    }

    fn commit_draft(&mut self) {
        if let Some(draft) = self.draft.take() {
            self.history.commit(draft);
            self.changed();
        }
    }

    fn edit(&mut self, f: impl FnOnce(&mut Document)) {
        self.commit_draft();
        if self.history.edit(f) {
            self.changed();
        }
    }

    fn monitor_rect_at(&self, p: Point) -> Option<Rect> {
        self.monitors
            .iter()
            .map(|m| m.monitor.logical.scale(self.scale))
            .find(|r| r.contains(p))
    }

    /// The handle a press at `p` grabs to resize the selection: one of the drawn handles,
    /// or else an edge (or two, near a corner) within `tolerance` of the pointer.
    fn selection_handle_at(&self, p: Point) -> Option<Handle> {
        let sel = self.selection()?;
        let radius = self.handle_radius();
        rect_handles(sel)
            .into_iter()
            .find(|(_, at)| at.distance(p) <= radius)
            .map(|(h, _)| h)
            .or_else(|| edge_handle(sel, p, self.tolerance()))
    }

    // --- pointer input, in canvas pixels -------------------------------------------------

    pub fn pointer_down(&mut self, p: Point, clicks: usize, shift: bool, cx: &mut Context<Self>) {
        self.color_input = None;
        if let Some(id) = self.editing_text {
            let inside = self
                .doc()
                .shape(id)
                .is_some_and(|s| s.kind.bounds().inflate(self.tolerance()).contains(p));
            if inside {
                return;
            }
            self.finish_text(cx);
        }

        let Some(selection) = self.selection() else {
            if clicks >= 2 {
                self.drag = Drag::None;
                self.draft = None;
                let target = if shift {
                    Some(self.desktop)
                } else {
                    self.monitor_rect_at(p)
                };
                if let Some(target) = target {
                    self.bar_positions = [None, None];
                    self.edit(|d| d.set_selection(Some(target)));
                }
            } else {
                self.drag = Drag::Selecting {
                    anchor: self.desktop.clamp_point(p),
                };
            }
            cx.notify();
            return;
        };

        let hit = self.hit_at(p);
        if let Some(
            hit @ Hit {
                part: HitPart::Handle(handle),
                ..
            },
        ) = hit
        {
            let original = self.doc().shape(hit.id).map(|s| s.kind.clone());
            if let Some(original) = original {
                self.drag = Drag::ResizeShape {
                    id: hit.id,
                    handle,
                    original,
                };
            }
        } else if let Some(handle) = self.selection_handle_at(p) {
            self.drag = Drag::ResizeSelection {
                handle,
                original: selection,
            };
        } else if let Some(hit) = hit {
            self.selected = Some(hit.id);
            let kind = self.doc().shape(hit.id).map(|s| s.kind.clone());
            if let Some(kind) = &kind {
                self.settings.adopt(kind, self.scale);
            }
            match kind {
                Some(ShapeKind::Text { .. }) if clicks >= 2 => self.begin_text_edit(hit.id),
                Some(original) => {
                    self.drag = Drag::MoveShape {
                        id: hit.id,
                        start: p,
                        original,
                    }
                }
                None => {}
            }
        } else if selection.contains(p) {
            self.selected = None;
            match self.tool {
                Some(Tool::Step) => {
                    let style = self.settings.step_style(self.scale);
                    self.edit(|d| {
                        d.add(ShapeKind::Step { center: p, style });
                    });
                }
                Some(Tool::Text) => self.begin_new_text(p, cx),
                Some(tool) => {
                    let seed = self.take_seed();
                    if let Some(kind) = self.settings.dragged_shape(tool, p, p, self.scale, seed) {
                        let id = self.draft_mut().add(kind);
                        self.drag = if tool.draws_over_shapes() {
                            Drag::Stroke {
                                id,
                                start: p,
                                raw: vec![p],
                            }
                        } else {
                            Drag::Drawing { id, start: p }
                        };
                    }
                }
                None => {
                    self.drag = Drag::MoveSelection {
                        start: p,
                        original: selection,
                    }
                }
            }
        } else {
            self.selected = None;
            self.drag = Drag::Selecting {
                anchor: self.desktop.clamp_point(p),
            };
        }
        self.update_cursor(p);
        cx.notify();
    }

    pub fn pointer_move(&mut self, p: Point, shift: bool, cx: &mut Context<Self>) {
        let mut drag = std::mem::replace(&mut self.drag, Drag::None);
        match &mut drag {
            Drag::None => {
                let before = self.cursor;
                self.update_cursor(p);
                if before != self.cursor {
                    cx.notify();
                }
            }
            Drag::Selecting { anchor } => {
                let rect = if shift {
                    Some(selection::drag_out_square(*anchor, p, &self.desktop))
                } else {
                    selection::drag_out(*anchor, self.desktop.clamp_point(p))
                        .intersection(&self.desktop)
                };
                self.draft_mut().set_selection(rect);
            }
            Drag::MoveSelection { start, original } => {
                let delta = p - *start;
                let delta = Point::new(delta.x.round(), delta.y.round());
                let moved = original.translate(delta).moved_within(&self.desktop);
                self.draft_mut().set_selection(Some(moved));
            }
            Drag::ResizeSelection { handle, original } => {
                let resized = selection::resize(original, *handle, self.desktop.clamp_point(p));
                let resized = resized.intersection(&self.desktop);
                self.draft_mut().set_selection(resized);
            }
            Drag::Stroke { id, start, raw } => {
                let scale = self.scale;
                if shift {
                    *raw = vec![*start, snap_angle(*start, p)];
                } else if raw
                    .last()
                    .is_none_or(|last| last.distance(p) >= 0.5 * scale)
                {
                    raw.push(p);
                }
                let smoothed = smooth_stroke(raw, STROKE_SMOOTHING * scale);
                self.draft_mut().update(*id, |k| {
                    if let ShapeKind::Freehand { points, .. } = k {
                        *points = smoothed;
                    }
                });
            }
            Drag::Drawing { id, start } => {
                let end = if shift {
                    constrain(*start, p, self.doc().shape(*id))
                } else {
                    p
                };
                let start = *start;
                self.draft_mut().update(*id, |k| reshape(k, start, end));
            }
            Drag::MoveShape {
                id,
                start,
                original,
            } => {
                let mut kind = original.clone();
                kind.translate(p - *start);
                self.draft_mut().update(*id, |k| *k = kind);
            }
            Drag::ResizeShape {
                id,
                handle,
                original,
            } => {
                let mut kind = original.clone();
                kind.drag_handle(*handle, p);
                self.draft_mut().update(*id, |k| *k = kind);
            }
            Drag::Toolbar { bar, grab } => {
                let index = *bar as usize;
                self.bar_positions[index] = Some(p.scale(1.0 / self.scale) - *grab);
            }
            Drag::Control { control, bounds } => {
                self.apply_control(*control, bounds, p.scale(1.0 / self.scale), cx);
            }
        }
        if !matches!(drag, Drag::None) {
            cx.notify();
        }
        self.drag = drag;
    }

    pub fn pointer_up(&mut self, cx: &mut Context<Self>) {
        match std::mem::replace(&mut self.drag, Drag::None) {
            Drag::Selecting { .. } => {
                if self.draft.as_ref().is_some_and(|d| d.selection().is_some()) {
                    self.bar_positions = [None, None];
                    self.commit_draft();
                } else {
                    self.discard_draft();
                }
            }
            Drag::MoveSelection { .. } | Drag::ResizeSelection { .. } => self.commit_draft(),
            Drag::Stroke { id, .. } => {
                let tolerance = 0.35 * self.scale;
                self.draft_mut().update(id, |k| {
                    if let ShapeKind::Freehand { points, .. } = k {
                        *points = simplify(points, tolerance);
                    }
                });
                self.finish_drawing(id);
            }
            Drag::Drawing { id, .. } => self.finish_drawing(id),
            Drag::MoveShape { .. } | Drag::ResizeShape { .. } => self.commit_draft(),
            Drag::Control { .. } => {
                self.adjusting = false;
                self.commit_draft();
            }
            Drag::Toolbar { .. } | Drag::None => {}
        }
        cx.notify();
    }

    /// Keeps a newly drawn shape unless it is too small to have been meant.
    fn finish_drawing(&mut self, id: ShapeId) {
        {
            let tiny = self.doc().shape(id).is_none_or(|s| {
                let b = s.kind.bounds();
                b.size.width.max(b.size.height) < 3.0 * self.scale
            });
            if tiny {
                self.discard_draft();
            } else {
                self.commit_draft();
            }
        }
    }

    /// `bounds` and `pointer` in global logical pixels.
    pub fn begin_control_drag(
        &mut self,
        control: Control,
        bounds: Rect,
        pointer: Point,
        cx: &mut Context<Self>,
    ) {
        self.finish_text(cx);
        self.adjusting = true;
        self.drag = Drag::Control { control, bounds };
        if let Control::Opacity(slot) = control
            && let Some(toggle) = self.toggle_for(slot)
        {
            self.settings.set_toggle(toggle, true);
        }
        self.apply_control(control, &bounds, pointer, cx);
        cx.notify();
    }

    fn toggle_for(&self, slot: ColorSlot) -> Option<Toggle> {
        self.options_tool()?
            .color_rows()
            .iter()
            .find(|row| row.slot == slot)
            .and_then(|row| row.toggle)
    }

    fn apply_control(&mut self, control: Control, bounds: &Rect, p: Point, cx: &mut Context<Self>) {
        let along = |inset: f32| {
            ((p.x - bounds.left() - inset) / (bounds.size.width - 2.0 * inset)).clamp(0.0, 1.0)
        };
        match control {
            Control::Size => {
                let Some(tool) = self.options_tool() else {
                    return;
                };
                let (min, max) = tool.size_range();
                let size = min + along(SLIDER_KNOB) * (max - min);
                self.update_settings(cx, |s| s.set_size(tool, size));
            }
            Control::Opacity(slot) => {
                let alpha = (along(SLIDER_KNOB) * 255.0).round() as u8;
                let color = self.settings.color(slot).with_alpha(alpha);
                self.update_settings(cx, |s| s.set_color(slot, color));
            }
            Control::Brightness(slot) => {
                let value = along(SLIDER_KNOB);
                self.set_hsv(slot, cx, |hsv| hsv.2 = value);
            }
            Control::Wheel(slot) => {
                let radius = bounds.size.width / 2.0;
                let d = p - bounds.center();
                let hue = d.y.atan2(d.x).to_degrees().rem_euclid(360.0);
                let saturation = (d.length() / radius).min(1.0);
                self.set_hsv(slot, cx, |hsv| (hsv.0, hsv.1) = (hue, saturation));
            }
        }
    }

    fn set_hsv(
        &mut self,
        slot: ColorSlot,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut (f32, f32, f32)),
    ) {
        let Some(input) = self.color_input.as_mut().filter(|i| i.slot == slot) else {
            return;
        };
        f(&mut input.hsv);
        let (h, s, v) = input.hsv;
        let color = Color::from_hsv(h, s, v);
        input.text = color.to_hex();
        let color = color.with_alpha(self.settings.color(slot).a);
        self.update_settings(cx, |s| s.set_color(slot, color));
    }

    /// `pointer` and `bar_origin` in global logical pixels.
    pub fn begin_bar_drag(&mut self, bar: Bar, pointer: Point, bar_origin: Point) {
        self.drag = Drag::Toolbar {
            bar,
            grab: pointer - bar_origin,
        };
    }

    fn discard_draft(&mut self) {
        if self.draft.take().is_some() {
            self.changed();
        }
    }

    fn take_seed(&mut self) -> u64 {
        self.next_seed = self.next_seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
        self.next_seed
    }

    /// What a press at `p` grabs. With a freehand tool only the selected shape's handles
    /// can be grabbed, so strokes can start on top of other annotations.
    fn hit_at(&self, p: Point) -> Option<Hit> {
        let hit = self
            .doc()
            .hit_test(p, self.tolerance(), self.handle_radius(), self.selected)?;
        let drawing = self.tool.is_some_and(Tool::draws_over_shapes);
        (!drawing || hit.part != HitPart::Body).then_some(hit)
    }

    fn update_cursor(&mut self, p: Point) {
        self.cursor = self.cursor_at(p);
    }

    fn cursor_at(&self, p: Point) -> CursorStyle {
        let Some(selection) = self.selection() else {
            return CursorStyle::Crosshair;
        };
        if self.editing_text.is_some() {
            return CursorStyle::IBeam;
        }
        // Same precedence as `pointer_down`.
        let hit = self.hit_at(p);
        if let Some(Hit {
            part: HitPart::Handle(h),
            ..
        }) = hit
        {
            handle_cursor(h)
        } else if let Some(h) = self.selection_handle_at(p) {
            handle_cursor(h)
        } else if hit.is_some() {
            CursorStyle::OpenHand
        } else if !selection.contains(p) {
            CursorStyle::Crosshair
        } else {
            match self.tool {
                None => CursorStyle::OpenHand,
                Some(Tool::Text) => CursorStyle::IBeam,
                Some(_) => CursorStyle::Crosshair,
            }
        }
    }

    // --- text ---------------------------------------------------------------------------

    fn begin_new_text(&mut self, p: Point, cx: &mut Context<Self>) {
        let style = self.settings.text_style(self.scale);
        let extent = Self::renderer(cx).borrow_mut().measure_text("", &style);
        let origin = Point::new(p.x, p.y - extent.height / 2.0);
        let id = self.draft_mut().add(ShapeKind::Text {
            origin,
            extent,
            content: String::new(),
            style,
        });
        self.selected = Some(id);
        self.editing_text = Some(id);
    }

    fn begin_text_edit(&mut self, id: ShapeId) {
        self.draft_mut();
        self.selected = Some(id);
        self.editing_text = Some(id);
    }

    fn edit_text(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut String)) {
        let Some(id) = self.editing_text else { return };
        let renderer = Self::renderer(cx);
        self.draft_mut().update(id, |k| {
            if let ShapeKind::Text {
                content,
                extent,
                style,
                ..
            } = k
            {
                f(content);
                *extent = renderer.borrow_mut().measure_text(content, style);
            }
        });
        cx.notify();
    }

    /// Typed or pasted text goes to the colour field if it is open, else to the text
    /// annotation being edited.
    pub fn type_text(&mut self, text: &str, cx: &mut Context<Self>) {
        if self.color_input.is_some() {
            let text: String = text
                .chars()
                .filter(|c| c.is_ascii_hexdigit() || *c == '#')
                .collect();
            self.edit_color_input(cx, |t| t.push_str(&text));
        } else {
            self.edit_text(cx, |c| c.push_str(text));
        }
    }

    pub fn backspace(&mut self, cx: &mut Context<Self>) {
        if self.color_input.is_some() {
            self.edit_color_input(cx, |t| {
                t.pop();
            });
        } else {
            self.edit_text(cx, |c| {
                c.pop();
            });
        }
    }

    pub fn paste(&mut self, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            self.type_text(&text, cx);
        }
    }

    // --- colours ------------------------------------------------------------------------

    /// Sets the colour's RGB, keeping the slot's opacity.
    pub fn set_color(&mut self, slot: ColorSlot, color: Color, cx: &mut Context<Self>) {
        let color = color.with_alpha(self.settings.color(slot).a);
        if let Some(input) = self.color_input.as_mut().filter(|i| i.slot == slot) {
            input.show(color);
        }
        self.update_settings(cx, |s| s.set_color(slot, color));
    }

    /// Picking a colour for a switched-off row switches it on.
    pub fn pick_color(
        &mut self,
        slot: ColorSlot,
        toggle: Option<Toggle>,
        color: Color,
        cx: &mut Context<Self>,
    ) {
        if let Some(toggle) = toggle {
            self.settings.set_toggle(toggle, true);
        }
        self.set_color(slot, color, cx);
    }

    pub fn set_alpha(&mut self, slot: ColorSlot, alpha: u8, cx: &mut Context<Self>) {
        let color = self.settings.color(slot).with_alpha(alpha);
        self.update_settings(cx, |s| s.set_color(slot, color));
    }

    pub fn toggle_color_input(&mut self, slot: ColorSlot, cx: &mut Context<Self>) {
        self.finish_text(cx);
        self.color_input = match &self.color_input {
            Some(input) if input.slot == slot => None,
            _ => {
                let color = self.settings.color(slot);
                Some(ColorInput {
                    slot,
                    text: color.to_hex(),
                    hsv: color.to_hsv(),
                })
            }
        };
        cx.notify();
    }

    fn edit_color_input(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut String)) {
        let Some(input) = &mut self.color_input else {
            return;
        };
        f(&mut input.text);
        input.text.truncate(7);
        let slot = input.slot;
        if let Some(color) = Color::from_hex(&input.text) {
            let typed = std::mem::take(&mut input.text);
            input.show(color);
            input.text = typed;
            let color = color.with_alpha(self.settings.color(slot).a);
            self.update_settings(cx, |s| s.set_color(slot, color));
        }
        cx.notify();
    }

    pub fn finish_text(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.editing_text.take() else {
            return;
        };
        let empty = matches!(
            self.doc().shape(id).map(|s| &s.kind),
            Some(ShapeKind::Text { content, .. }) if content.trim().is_empty()
        );
        if empty {
            self.draft_mut().remove(id);
            self.selected = None;
        }
        self.commit_draft();
        cx.notify();
    }

    // --- commands -----------------------------------------------------------------------

    /// Selects `tool`. Choosing the tool that is already active shows or hides its options
    /// instead; Esc is what deselects a tool.
    pub fn set_tool(&mut self, tool: Tool, cx: &mut Context<Self>) {
        self.finish_text(cx);
        if self.tool == Some(tool) && self.selected.is_none() {
            self.toggle_options(cx);
            return;
        }
        self.color_input = None;
        self.tool = Some(tool);
        self.selected = None;
        cx.notify();
    }

    pub fn toggle_options(&mut self, cx: &mut Context<Self>) {
        self.options_visible = !self.options_visible;
        if !self.options_visible {
            self.color_input = None;
        }
        cx.notify();
    }

    /// The tool whose options the panel shows: the selected shape's, else the active tool.
    pub fn options_tool(&self) -> Option<Tool> {
        self.selected
            .and_then(|id| self.doc().shape(id))
            .map(|s| Tool::for_shape(&s.kind))
            .or(self.tool)
    }

    pub fn update_settings(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut ToolSettings)) {
        f(&mut self.settings);
        if let Some(id) = self.selected {
            let settings = self.settings.clone();
            let scale = self.scale;
            let renderer = Self::renderer(cx);
            let restyle = move |d: &mut Document| {
                d.update(id, |k| {
                    settings.restyle(k, scale);
                    if let ShapeKind::Text {
                        content,
                        extent,
                        style,
                        ..
                    } = k
                    {
                        *extent = renderer.borrow_mut().measure_text(content, style);
                    }
                });
            };
            if self.editing_text.is_some() || self.adjusting {
                restyle(self.draft_mut());
            } else {
                self.edit(restyle);
            }
        }
        cx.notify();
    }

    pub fn undo(&mut self, cx: &mut Context<Self>) {
        self.finish_text(cx);
        self.drag = Drag::None;
        if self.draft.take().is_none() {
            self.history.undo();
        }
        self.after_history_jump(cx);
    }

    pub fn redo(&mut self, cx: &mut Context<Self>) {
        self.finish_text(cx);
        self.drag = Drag::None;
        self.draft = None;
        self.history.redo();
        self.after_history_jump(cx);
    }

    fn after_history_jump(&mut self, cx: &mut Context<Self>) {
        if self
            .selected
            .is_some_and(|id| self.doc().shape(id).is_none())
        {
            self.selected = None;
        }
        self.changed();
        cx.notify();
    }

    pub fn delete_selected(&mut self, cx: &mut Context<Self>) {
        if self.editing_text.is_some() {
            return;
        }
        if let Some(id) = self.selected.take() {
            self.edit(|d| {
                d.remove(id);
            });
            cx.notify();
        }
    }

    pub fn escape(&mut self, cx: &mut Context<Self>) {
        if self.color_input.take().is_some() {
            cx.notify();
        } else if self.editing_text.is_some() {
            self.finish_text(cx);
        } else if !matches!(self.drag, Drag::None) {
            self.drag = Drag::None;
            self.discard_draft();
            cx.notify();
        } else if self.selected.take().is_some() || self.tool.take().is_some() {
            cx.notify();
        } else {
            cx.emit(SessionEvent::Close);
        }
    }

    pub fn reselect(&mut self, cx: &mut Context<Self>) {
        self.finish_text(cx);
        self.selected = None;
        self.bar_positions = [None, None];
        self.edit(|d| d.set_selection(None));
        cx.notify();
    }

    /// Commits any in-progress edit and renders the selection exactly as copy/save do.
    pub fn export(&mut self, cx: &mut Context<Self>) -> Option<Arc<Pixmap>> {
        self.finish_text(cx);
        self.drag = Drag::None;
        self.commit_draft();
        let renderer = Self::renderer(cx);
        let pixmap = renderer.borrow_mut().render(self.doc(), &self.backdrop);
        pixmap.map(Arc::new)
    }

    pub fn copy(&mut self, cx: &mut Context<Self>) {
        if let Some(pixmap) = self.export(cx) {
            cx.emit(SessionEvent::Copy(pixmap));
            cx.emit(SessionEvent::Close);
        }
    }

    pub fn save(&mut self, cx: &mut Context<Self>) {
        if let Some(pixmap) = self.export(cx) {
            cx.emit(SessionEvent::Save(pixmap));
        }
    }

    pub fn upload(&mut self, cx: &mut Context<Self>) {
        self.show_toast("No upload provider configured", cx);
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        cx.emit(SessionEvent::Close);
    }

    pub fn show_toast(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.toast = Some(text.into());
        self.toast_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(1600))
                .await;
            this.update(cx, |s, cx| {
                s.toast = None;
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    // --- presentation -------------------------------------------------------------------

    /// Brings the blur/obfuscate tiles up to date with the document. Vector shapes are drawn
    /// by the GPU each frame; only these effects are rendered on the CPU, one tile per shape,
    /// and only when the shape or something beneath it changed.
    pub fn refresh_effects(&mut self, cx: &mut Context<Self>) {
        let gesture = !matches!(self.drag, Drag::None);
        if self.effects_state == Some((self.generation, gesture)) {
            return;
        }
        self.effects_state = Some((self.generation, gesture));
        let quality = if gesture {
            Quality::Draft
        } else {
            Quality::Exact
        };

        let mut cache = std::mem::take(&mut self.effects);
        let mut stale = Vec::new();
        let doc = self.doc();
        let mut live = Vec::new();
        for shape in doc.visible_shapes() {
            let Some(plan) = effect_plan(doc, shape.id) else {
                continue;
            };
            live.push(shape.id);
            let deps: Vec<_> = plan
                .shapes
                .iter()
                .filter_map(|id| doc.shape(*id))
                .map(|s| (s.kind.clone(), doc.step_number(s.id)))
                .collect();
            let fresh = cache.get(&shape.id).is_some_and(|c| {
                c.plan == plan && c.deps == deps && (c.exact || quality == Quality::Draft)
            });
            if fresh {
                continue;
            }
            let started = std::time::Instant::now();
            let renderer = Self::renderer(cx);
            let tile = renderer
                .borrow_mut()
                .render_effect(doc, &self.backdrop, &plan, quality);
            let Some(tile) = tile else { continue };
            let (w, h) = (tile.pixmap.width(), tile.pixmap.height());
            log::trace!(
                "effect tile {w}×{h} ({}) in {:?}",
                if tile.exact { "exact" } else { "draft" },
                started.elapsed()
            );
            let cached = CachedEffect {
                bounds: tile.bounds,
                clip: tile.region.to_rect(),
                image: bgra_image(w, h, tile.pixmap.take()),
                exact: tile.exact,
                plan,
                deps,
            };
            if let Some(old) = cache.insert(shape.id, cached) {
                stale.push(old.image);
            }
        }
        cache.retain(|id, c| {
            let keep = live.contains(id);
            if !keep {
                stale.push(c.image.clone());
            }
            keep
        });
        self.effects = cache;
        self.stale_images.extend(stale);
    }

    /// The tile for an effect shape: (image, canvas rect to stretch it over, canvas clip).
    pub fn effect_tile(&self, id: ShapeId) -> Option<(Arc<RenderImage>, Rect, Rect)> {
        self.effects
            .get(&id)
            .map(|c| (c.image.clone(), c.bounds, c.clip))
    }

    pub fn take_stale_images(&mut self) -> Vec<Arc<RenderImage>> {
        std::mem::take(&mut self.stale_images)
    }

    /// Every GPU image this session created, for releasing when its windows close.
    pub fn all_images(&mut self) -> Vec<Arc<RenderImage>> {
        let mut images = self.take_stale_images();
        images.extend(self.monitors.iter().map(|m| m.image.clone()));
        images.extend(self.effects.drain().map(|(_, c)| c.image));
        images
    }

    pub fn toolbar_layout(&self) -> Option<ToolbarLayoutInfo> {
        if self.is_selecting() {
            return None;
        }
        let selection = self.selection()?.scale(1.0 / self.scale);
        let monitors: Vec<Rect> = self.monitors.iter().map(|m| m.monitor.logical).collect();
        let monitor_rect = monitor_for(&selection, &monitors)?;
        let monitor = monitors.iter().position(|m| *m == monitor_rect)?;
        let layout = ToolbarLayout::default();
        let placement = place_toolbars(
            &selection,
            &monitor_rect,
            Toolbar {
                size: TOOLS_BAR_SIZE,
                dragged_to: self.bar_positions[Bar::Tools as usize],
            },
            Toolbar {
                size: ACTIONS_BAR_SIZE,
                dragged_to: self.bar_positions[Bar::Actions as usize],
            },
            layout,
        );
        let options = self
            .options_tool()
            .filter(|_| self.options_visible)
            .map(|tool| {
                let size = options_panel_size(tool, self.color_input.as_ref().map(|i| i.slot));
                let anchor = placement.tools.top() + tool_button_offset(tool);
                let rect = place_panel(&selection, &monitor_rect, &placement, size, anchor, layout);
                (tool, rect)
            });
        Some(ToolbarLayoutInfo {
            monitor,
            tools: placement.tools,
            actions: placement.actions,
            options,
        })
    }
}

pub fn rect_handles(rect: Rect) -> Vec<(Handle, Point)> {
    ShapeKind::Blur { rect, radius: 0.0 }.handles()
}

/// The handle for the edges of `rect` within `tolerance` of `p`: the left or right edge
/// resizes horizontally, the top or bottom vertically, and two at once (near a corner)
/// both ways. On a selection thinner than the band, the nearer edge wins.
fn edge_handle(rect: Rect, p: Point, tolerance: f32) -> Option<Handle> {
    let within = |a: f32, lo: f32, hi: f32| a >= lo - tolerance && a <= hi + tolerance;
    if !within(p.x, rect.left(), rect.right()) || !within(p.y, rect.top(), rect.bottom()) {
        return None;
    }
    let nearer = |a: f32, start: f32, end: f32| {
        let (to_start, to_end) = ((a - start).abs(), (a - end).abs());
        match (to_start <= tolerance, to_end <= tolerance) {
            (false, false) => None,
            (true, false) => Some(false),
            (false, true) => Some(true),
            (true, true) => Some(to_end < to_start),
        }
    };
    let x = nearer(p.x, rect.left(), rect.right());
    let y = nearer(p.y, rect.top(), rect.bottom());
    Some(match (x, y) {
        (None, None) => return None,
        (Some(false), None) => Handle::Left,
        (Some(true), None) => Handle::Right,
        (None, Some(false)) => Handle::Top,
        (None, Some(true)) => Handle::Bottom,
        (Some(false), Some(false)) => Handle::TopLeft,
        (Some(true), Some(false)) => Handle::TopRight,
        (Some(false), Some(true)) => Handle::BottomLeft,
        (Some(true), Some(true)) => Handle::BottomRight,
    })
}

fn reshape(kind: &mut ShapeKind, start: Point, end: Point) {
    match kind {
        ShapeKind::Rect { rect, .. }
        | ShapeKind::Ellipse { rect, .. }
        | ShapeKind::Blur { rect, .. }
        | ShapeKind::Obfuscate { rect, .. } => *rect = Rect::from_points(start, end),
        ShapeKind::Line { from, to, .. } => {
            *from = start;
            *to = end;
        }
        ShapeKind::Freehand { .. } | ShapeKind::Text { .. } | ShapeKind::Step { .. } => {}
    }
}

/// The point on the nearest 45° direction from `start` closest to `end`.
fn snap_angle(start: Point, end: Point) -> Point {
    let d = end - start;
    let step = std::f32::consts::FRAC_PI_4;
    let angle = (d.y.atan2(d.x) / step).round() * step;
    let direction = Point::new(angle.cos(), angle.sin());
    start + direction.scale(d.x * direction.x + d.y * direction.y)
}

/// Shift-drag: squares for boxes, 45° steps for lines. The cursor can't follow a constrained
/// shape exactly, so each stays as attached to it as possible: a box's side follows the
/// larger axis, which keeps the cursor on one of its edges, and a line ends at the point on
/// the snapped direction nearest the cursor instead of overshooting it.
fn constrain(start: Point, end: Point, shape: Option<&crabshot_core::document::Shape>) -> Point {
    let d = end - start;
    if matches!(shape.map(|s| &s.kind), Some(ShapeKind::Line { .. })) {
        snap_angle(start, end)
    } else {
        let side = d.x.abs().max(d.y.abs());
        start + Point::new(side.copysign(d.x), side.copysign(d.y))
    }
}

fn handle_cursor(handle: Handle) -> CursorStyle {
    match handle {
        Handle::TopLeft | Handle::BottomRight => CursorStyle::ResizeUpLeftDownRight,
        Handle::TopRight | Handle::BottomLeft => CursorStyle::ResizeUpRightDownLeft,
        Handle::Top | Handle::Bottom => CursorStyle::ResizeUpDown,
        Handle::Left | Handle::Right => CursorStyle::ResizeLeftRight,
        Handle::LineStart | Handle::LineEnd => CursorStyle::Crosshair,
    }
}

/// GPUI images are BGRA; the input is RGBA (straight or premultiplied, both opaque here).
fn bgra_image(width: u32, height: u32, mut rgba: Vec<u8>) -> Arc<RenderImage> {
    for px in rgba.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }
    let buffer = RgbaImage::from_raw(width, height, rgba).expect("buffer matches dimensions");
    Arc::new(RenderImage::new(vec![Frame::new(buffer)]))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEL: Rect = Rect {
        origin: Point::new(100.0, 100.0),
        size: crabshot_core::geometry::Size::new(200.0, 100.0),
    };

    #[test]
    fn edges_resize_along_their_own_axis() {
        let at = |x, y| edge_handle(SEL, Point::new(x, y), 5.0);
        assert_eq!(at(300.0, 130.0), Some(Handle::Right));
        assert_eq!(at(303.0, 170.0), Some(Handle::Right));
        assert_eq!(at(97.0, 150.0), Some(Handle::Left));
        assert_eq!(at(140.0, 102.0), Some(Handle::Top));
        assert_eq!(at(250.0, 199.0), Some(Handle::Bottom));
    }

    #[test]
    fn near_two_edges_is_a_corner() {
        let at = |x, y| edge_handle(SEL, Point::new(x, y), 5.0);
        assert_eq!(at(103.0, 96.0), Some(Handle::TopLeft));
        assert_eq!(at(298.0, 203.0), Some(Handle::BottomRight));
    }

    #[test]
    fn away_from_the_edges_is_nothing() {
        let at = |x, y| edge_handle(SEL, Point::new(x, y), 5.0);
        assert_eq!(at(200.0, 150.0), None);
        assert_eq!(at(310.0, 150.0), None);
        // In line with the right edge, but beyond its end.
        assert_eq!(at(300.0, 220.0), None);
    }

    #[test]
    fn on_a_thin_selection_the_nearer_edge_wins() {
        let thin = Rect::new(100.0, 100.0, 4.0, 100.0);
        assert_eq!(
            edge_handle(thin, Point::new(100.5, 150.0), 5.0),
            Some(Handle::Left)
        );
        assert_eq!(
            edge_handle(thin, Point::new(103.9, 150.0), 5.0),
            Some(Handle::Right)
        );
    }
}
