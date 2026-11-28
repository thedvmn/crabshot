use crabshot_core::{
    document::ShapeKind,
    geometry::{Point, Rect},
};
use gpui::{
    Action, App, BorderStyle, Bounds, ContentMask, Context, Corners, DispatchPhase, Entity,
    FocusHandle, Hitbox, HitboxBehavior, InteractiveElement as _, IntoElement, KeyDownEvent,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement as _, Pixels, Render,
    SharedString, Stateful, Styled as _, Window, canvas, div, fill, outline, point,
    prelude::FluentBuilder as _, px, size,
};

use crate::{
    actions::*,
    paint::{Item, View, paint_item},
    session::{Session, rect_handles},
    theme,
    toolbar::{actions_bar, options_panel, tools_bar},
};

pub struct OverlayView {
    session: Entity<Session>,
    index: usize,
    focus: FocusHandle,
    font: SharedString,
    /// When the capture was requested; cleared once the first frame is logged.
    started: Option<std::time::Instant>,
}

impl OverlayView {
    pub fn new(
        session: Entity<Session>,
        index: usize,
        font: SharedString,
        started: std::time::Instant,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&session, |_, _, cx| cx.notify()).detach();
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        Self {
            session,
            index,
            focus,
            font,
            started: Some(started),
        }
    }
}

fn bounds(r: Rect) -> Bounds<Pixels> {
    Bounds::new(
        point(px(r.left()), px(r.top())),
        size(px(r.size.width), px(r.size.height)),
    )
}

fn handle_quad(at: gpui::Point<Pixels>, half: f32) -> Bounds<Pixels> {
    Bounds::new(
        point(at.x - px(half), at.y - px(half)),
        size(px(half * 2.0), px(half * 2.0)),
    )
}

fn bind<A: Action>(
    el: Stateful<gpui::Div>,
    session: &Entity<Session>,
    f: fn(&mut Session, &mut Context<Session>),
) -> Stateful<gpui::Div> {
    let session = session.clone();
    el.on_action(move |_: &A, _, cx| session.update(cx, f))
}

impl Render for OverlayView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(started) = self.started.take() {
            let index = self.index;
            window.on_next_frame(move |_, _| {
                log::debug!("overlay {index} first frame after {:?}", started.elapsed());
            });
        }
        let session = self.session.clone();
        session.update(cx, |s, cx| s.refresh_effects(cx));
        for image in session.update(cx, |s, _| s.take_stale_images()) {
            let _ = window.drop_image(image.clone());
            cx.drop_image(image, None);
        }

        let s = session.read(cx);
        let scale = s.scale;
        let monitor = &s.monitors[self.index];
        let origin = monitor.monitor.logical.origin;
        let backdrop = monitor.image.clone();
        // Canvas pixels → window-local logical pixels.
        let local = move |r: Rect| r.scale(1.0 / scale).translate(-origin);
        let local_point = move |p: Point| {
            let l = p.scale(1.0 / scale) - origin;
            point(px(l.x), px(l.y))
        };

        let selection = s.selection();
        let selection_local = selection.map(local);
        let show_selection_handles = selection.is_some() && !s.is_selecting();
        let selection_handles: Vec<_> = selection
            .filter(|_| show_selection_handles)
            .map(|sel| {
                rect_handles(sel)
                    .into_iter()
                    .map(|(_, p)| local_point(p))
                    .collect()
            })
            .unwrap_or_default();

        let doc = s.doc();
        let selected_shape = s.selected.and_then(|id| doc.shape(id));
        let selected_bounds =
            selected_shape.map(|shape| local(shape.kind.bounds().inflate(2.0 * scale)));
        let shape_handles: Vec<_> = selected_shape
            .filter(|_| s.editing_text.is_none())
            .map(|shape| {
                shape
                    .kind
                    .handles()
                    .into_iter()
                    .map(|(_, p)| local_point(p))
                    .collect()
            })
            .unwrap_or_default();
        let caret = s
            .editing_text
            .and_then(|id| doc.shape(id))
            .and_then(|shape| match &shape.kind {
                ShapeKind::Text {
                    origin,
                    extent,
                    style,
                    ..
                } => {
                    let pad = if style.background.is_some() {
                        (style.font_size * 0.25).round()
                    } else {
                        0.0
                    };
                    let height = (extent.height - 2.0 * pad).max(style.font_size * 1.25);
                    Some(local(Rect::new(
                        origin.x + extent.width - pad + 1.0 * scale,
                        origin.y + pad,
                        2.0 * scale,
                        height,
                    )))
                }
                _ => None,
            });
        let cursor = s.cursor;

        let readout = selection.filter(|_| s.selection().is_some()).map(|sel| {
            let l = local(sel);
            let text = format!(
                "{} × {}",
                sel.size.width.round() as i64,
                sel.size.height.round() as i64
            );
            let y = if l.top() >= 28.0 {
                l.top() - 26.0
            } else {
                l.top() + 6.0
            };
            div()
                .absolute()
                .left(px(l.left()))
                .top(px(y))
                .px_2()
                .py(px(2.0))
                .rounded_md()
                .bg(theme::readout_bg())
                .text_color(theme::readout_text())
                .text_xs()
                .child(text)
        });

        let layout = s.toolbar_layout().filter(|l| l.monitor == self.index);
        let bars = layout.map(|l| {
            let to_local = |r: Rect| r.translate(-origin);
            let mut children: Vec<gpui::AnyElement> = vec![
                tools_bar(s, &session, to_local(l.tools), origin).into_any_element(),
                actions_bar(s, &session, to_local(l.actions), origin).into_any_element(),
            ];
            if let Some((tool, rect)) = l.options {
                children.push(
                    options_panel(s, &session, tool, to_local(rect), origin).into_any_element(),
                );
            }
            if let Some(toast) = s.toast.clone() {
                let a = to_local(l.actions);
                let y = if a.top() >= 40.0 {
                    a.top() - 36.0
                } else {
                    a.bottom() + 8.0
                };
                children.push(
                    div()
                        .absolute()
                        .left(px(a.left()))
                        .top(px(y))
                        .px_3()
                        .py_1()
                        .rounded_md()
                        .bg(theme::readout_bg())
                        .text_color(theme::readout_text())
                        .text_sm()
                        .child(toast)
                        .into_any_element(),
                );
            }
            children
        });

        let items: Vec<Item> = doc
            .visible_shapes()
            .filter_map(|shape| match &shape.kind {
                ShapeKind::Blur { .. } | ShapeKind::Obfuscate { .. } => s
                    .effect_tile(shape.id)
                    .map(|(image, bounds, clip)| Item::Effect {
                        image,
                        bounds,
                        clip,
                    }),
                kind => Some(Item::Shape {
                    kind: kind.clone(),
                    step: doc.step_number(shape.id),
                }),
            })
            .collect();
        let family = self.font.clone();

        let key_context = if s.color_input.is_some() {
            "Crabshot CrabshotInput"
        } else if s.editing_text.is_some() {
            "Crabshot CrabshotText"
        } else {
            "Crabshot CrabshotOverlay"
        };
        let paint_session = session.clone();
        let scene = canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |bounds, hitbox: Hitbox, window, cx| {
                window
                    .paint_image(bounds, bounds, Corners::default(), backdrop, 0, false)
                    .ok();
                let dim = theme::dim_overlay();
                match selection_local {
                    Some(sel) => {
                        let sel_b = bounds_offset(sel, bounds);
                        let view = View {
                            scale,
                            origin: origin
                                - Point::new(
                                    f32::from(bounds.origin.x),
                                    f32::from(bounds.origin.y),
                                ),
                        };
                        window.with_content_mask(Some(ContentMask { bounds: sel_b }), |window| {
                            for item in &items {
                                paint_item(item, &view, &family, window, cx);
                            }
                        });
                        paint_dim_around(window, bounds, sel_b, dim);
                        paint_dashed_outline(window, sel_b, theme::selection_border());
                        for at in &selection_handles {
                            let at = *at + bounds.origin;
                            window.paint_quad(
                                fill(handle_quad(at, 4.5), theme::handle_fill())
                                    .border_widths(px(1.5))
                                    .border_color(theme::selection_border())
                                    .corner_radii(px(4.5)),
                            );
                        }
                    }
                    None => window.paint_quad(fill(bounds, dim)),
                }
                if let Some(b) = selected_bounds {
                    window.paint_quad(outline(
                        bounds_offset(b, bounds),
                        theme::accent(),
                        BorderStyle::Dashed,
                    ));
                }
                for at in &shape_handles {
                    let at = *at + bounds.origin;
                    window.paint_quad(
                        fill(handle_quad(at, 4.5), theme::handle_fill())
                            .border_widths(px(1.5))
                            .border_color(theme::accent())
                            .corner_radii(px(4.5)),
                    );
                }
                if let Some(c) = caret {
                    window.paint_quad(fill(bounds_offset(c, bounds), theme::accent_fg()));
                }
                window.set_cursor_style(cursor, &hitbox);
                register_pointer(
                    window,
                    paint_session,
                    hitbox,
                    origin - Point::new(f32::from(bounds.origin.x), f32::from(bounds.origin.y)),
                    scale,
                );
            },
        )
        .size_full();

        let typing_session = session.clone();
        let root = div()
            .id("crabshot-overlay")
            .relative()
            .size_full()
            .font_family(self.font.clone())
            .text_color(theme::text())
            .text_sm()
            .track_focus(&self.focus)
            .key_context(key_context)
            .on_key_down(move |e: &KeyDownEvent, _, cx| {
                let m = &e.keystroke.modifiers;
                if m.control || m.alt || m.platform {
                    return;
                }
                if let Some(text) = e.keystroke.key_char.clone() {
                    typing_session.update(cx, |s, cx| s.type_text(&text, cx));
                }
            });
        let root = bind::<CopyImage>(root, &session, Session::copy);
        let root = bind::<SaveImage>(root, &session, Session::save);
        let root = bind::<Upload>(root, &session, Session::upload);
        let root = bind::<Undo>(root, &session, Session::undo);
        let root = bind::<Redo>(root, &session, Session::redo);
        let root = bind::<DeleteSelected>(root, &session, Session::delete_selected);
        let root = bind::<Cancel>(root, &session, Session::escape);
        let root = bind::<Reselect>(root, &session, Session::reselect);
        let root = bind::<TextBackspace>(root, &session, Session::backspace);
        let root = bind::<Paste>(root, &session, Session::paste);
        let root = bind::<TextNewline>(root, &session, |s, cx| s.type_text("\n", cx));
        let root = bind::<ToolRect>(root, &session, |s, cx| s.set_tool(crate::Tool::Rect, cx));
        let root =
            bind::<ToolEllipse>(root, &session, |s, cx| s.set_tool(crate::Tool::Ellipse, cx));
        let root = bind::<ToolLine>(root, &session, |s, cx| s.set_tool(crate::Tool::Line, cx));
        let root = bind::<ToolPen>(root, &session, |s, cx| s.set_tool(crate::Tool::Pen, cx));
        let root = bind::<ToolHighlighter>(root, &session, |s, cx| {
            s.set_tool(crate::Tool::Highlighter, cx)
        });
        let root = bind::<ToolText>(root, &session, |s, cx| s.set_tool(crate::Tool::Text, cx));
        let root = bind::<ToolBlur>(root, &session, |s, cx| s.set_tool(crate::Tool::Blur, cx));
        let root = bind::<ToolObfuscate>(root, &session, |s, cx| {
            s.set_tool(crate::Tool::Obfuscate, cx)
        });
        let root = bind::<ToolStep>(root, &session, |s, cx| s.set_tool(crate::Tool::Step, cx));

        root.child(scene)
            .children(readout)
            .when_some(bars, |d, bars| d.children(bars))
    }
}

/// A 1px dashed line just inside `b`. GPUI's dashed borders make dashes twice the border's
/// width, which at 1px reads as dots; these are longer, and each edge starts with a dash at
/// its corner so the corners stay closed.
fn paint_dashed_outline(window: &mut Window, b: Bounds<Pixels>, color: gpui::Rgba) {
    const DASH: f32 = 6.0;
    const GAP: f32 = 4.0;
    const WIDTH: f32 = 1.0;
    let (left, top) = (f32::from(b.origin.x), f32::from(b.origin.y));
    let (width, height) = (f32::from(b.size.width), f32::from(b.size.height));
    // (x, y, length, horizontal) for top, bottom, left and right.
    let edges = [
        (left, top, width, true),
        (left, top + height - WIDTH, width, true),
        (left, top, height, false),
        (left + width - WIDTH, top, height, false),
    ];
    for (x, y, length, horizontal) in edges {
        let mut at = 0.0;
        while at < length {
            let dash = DASH.min(length - at);
            let (origin, extent) = if horizontal {
                (point(px(x + at), px(y)), size(px(dash), px(WIDTH)))
            } else {
                (point(px(x), px(y + at)), size(px(WIDTH), px(dash)))
            };
            window.paint_quad(fill(Bounds::new(origin, extent), color));
            at += DASH + GAP;
        }
    }
}

fn bounds_offset(r: Rect, window_bounds: Bounds<Pixels>) -> Bounds<Pixels> {
    let mut b = bounds(r);
    b.origin += window_bounds.origin;
    b
}

fn paint_dim_around(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    sel: Bounds<Pixels>,
    color: gpui::Rgba,
) {
    let Some(clip) =
        Some(sel.intersect(&bounds)).filter(|c| c.size.width > px(0.0) && c.size.height > px(0.0))
    else {
        window.paint_quad(fill(bounds, color));
        return;
    };
    let (l, t, r, b) = (bounds.left(), bounds.top(), bounds.right(), bounds.bottom());
    let (cl, ct, cr, cb) = (clip.left(), clip.top(), clip.right(), clip.bottom());
    for rect in [
        Bounds::new(point(l, t), size(r - l, ct - t)),
        Bounds::new(point(l, cb), size(r - l, b - cb)),
        Bounds::new(point(l, ct), size(cl - l, cb - ct)),
        Bounds::new(point(cr, ct), size(r - cr, cb - ct)),
    ] {
        if rect.size.width > px(0.0) && rect.size.height > px(0.0) {
            window.paint_quad(fill(rect, color));
        }
    }
}

/// `offset` maps window positions to global logical pixels; `scale` then maps to canvas.
/// Move and up events are handled even outside this window: during a drag Wayland keeps
/// sending pointer events to the surface where the press started.
fn register_pointer(
    window: &mut Window,
    session: Entity<Session>,
    hitbox: Hitbox,
    offset: Point,
    scale: f32,
) {
    let to_canvas = move |p: gpui::Point<Pixels>| {
        (Point::new(f32::from(p.x), f32::from(p.y)) + offset).scale(scale)
    };
    let s = session.clone();
    window.on_mouse_event(move |e: &MouseDownEvent, phase, window, cx: &mut App| {
        if phase == DispatchPhase::Bubble
            && e.button == MouseButton::Left
            && hitbox.is_hovered(window)
        {
            s.update(cx, |s, cx| {
                s.pointer_down(to_canvas(e.position), e.click_count, e.modifiers.shift, cx)
            });
        }
    });
    let s = session.clone();
    window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx: &mut App| {
        if phase == DispatchPhase::Bubble {
            s.update(cx, |s, cx| {
                s.pointer_move(to_canvas(e.position), e.modifiers.shift, cx)
            });
        }
    });
    window.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx: &mut App| {
        if phase == DispatchPhase::Bubble && e.button == MouseButton::Left {
            session.update(cx, |s, cx| s.pointer_up(cx));
        }
    });
}
