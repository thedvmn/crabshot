use crabshot_core::{
    document::{Color, StepShape, StrokePattern},
    geometry::{Point, Rect, Size},
};
use gpui::{
    App, CursorStyle, Div, Entity, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
    prelude::FluentBuilder as _, px, svg,
};

use crate::{
    picker::{slider, wheel},
    session::{Bar, Control, Session},
    theme,
    tools::{ColorRow, ColorSlot, STANDARD_COLORS, Toggle, Tool, ToolSettings},
};

const BUTTON: f32 = 26.0;
const ICON: f32 = 15.0;
const GAP: f32 = 1.0;
const PAD: f32 = 3.0;
const GRIP: f32 = 11.0;
const ACTION_COUNT: f32 = 6.0;
/// The tools plus the options-panel toggle.
const TOOL_BUTTONS: f32 = Tool::ALL.len() as f32 + 1.0;
const SEPARATOR: f32 = 1.0;

pub const TOOLS_BAR_SIZE: Size = Size::new(
    PAD * 2.0 + BUTTON,
    PAD * 2.0 + GRIP + TOOL_BUTTONS * (BUTTON + GAP) + SEPARATOR + GAP,
);
pub const ACTIONS_BAR_SIZE: Size = Size::new(
    PAD * 2.0 + GRIP + ACTION_COUNT * (BUTTON + GAP),
    PAD * 2.0 + BUTTON,
);

const PANEL_PAD: f32 = 6.0;
const ROW: f32 = 22.0;
const ROW_GAP: f32 = 5.0;
const LABEL_WIDTH: f32 = 92.0;
const COLUMN_GAP: f32 = 6.0;
const SWATCH: f32 = 16.0;
const SWATCH_GAP: f32 = 5.0;
/// The standard colours plus the picker button.
const SWATCHES: f32 = STANDARD_COLORS.len() as f32 + 1.0;
const CONTROLS_WIDTH: f32 = SWATCHES * (SWATCH + SWATCH_GAP) - SWATCH_GAP;

fn has_extra_row(tool: Tool) -> bool {
    matches!(tool, Tool::Line | Tool::Pen | Tool::Step)
}

/// The picker's wheel fills the label column.
const WHEEL: f32 = LABEL_WIDTH;

/// How far below the top of the tools bar `tool`'s button starts.
pub fn tool_button_offset(tool: Tool) -> f32 {
    let index = Tool::ALL.iter().position(|t| *t == tool).unwrap_or(0) as f32;
    PAD + GRIP + GAP + index * (BUTTON + GAP)
}

/// `picker` is the colour whose picker is open, which adds the wheel under its rows.
pub fn options_panel_size(tool: Tool, picker: Option<ColorSlot>) -> Size {
    let colors = tool.color_rows();
    let color_rows: usize = colors
        .iter()
        .map(|r| if r.slot.is_custom() { 2 } else { 1 })
        .sum();
    let rows = (1 + color_rows + usize::from(has_extra_row(tool))) as f32;
    let mut height = PANEL_PAD * 2.0 + rows * ROW + (rows - 1.0) * ROW_GAP;
    if picker.is_some_and(|slot| colors.iter().any(|r| r.slot == slot)) {
        height += WHEEL + ROW_GAP;
    }
    Size::new(
        PANEL_PAD * 2.0 + LABEL_WIDTH + COLUMN_GAP + CONTROLS_WIDTH,
        height,
    )
}

fn positioned(rect: Rect) -> Div {
    div()
        .absolute()
        .left(px(rect.left()))
        .top(px(rect.top()))
        .w(px(rect.size.width))
        .h(px(rect.size.height))
        .bg(theme::surface())
        .border_1()
        .border_color(theme::border())
        .rounded_lg()
        .shadow_md()
        .occlude()
}

fn grip(
    id: &'static str,
    icon: &'static str,
    bar: Bar,
    session: &Entity<Session>,
    origin: Point,
    monitor: Point,
) -> impl IntoElement {
    let session = session.clone();
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .flex_none()
        .cursor(CursorStyle::OpenHand)
        .when(bar == Bar::Tools, |d| d.w_full().h(px(GRIP)))
        .when(bar == Bar::Actions, |d| d.h_full().w(px(GRIP)))
        .child(
            svg()
                .path(icon)
                .size(px(14.0))
                .text_color(theme::text_muted()),
        )
        .on_mouse_down(MouseButton::Left, move |e, _, cx| {
            let pointer = Point::new(f32::from(e.position.x), f32::from(e.position.y)) + monitor;
            session.update(cx, |s, _| s.begin_bar_drag(bar, pointer, origin + monitor));
            cx.stop_propagation();
        })
}

fn icon_button(
    id: impl Into<SharedString>,
    icon: &'static str,
    active: bool,
    enabled: bool,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let fg = if !enabled {
        theme::border()
    } else if active {
        theme::accent_fg()
    } else {
        theme::text()
    };
    div()
        .id(id.into())
        .flex_none()
        .size(px(BUTTON))
        .rounded_md()
        .flex()
        .items_center()
        .justify_center()
        .when(active, |d| d.bg(theme::accent()))
        .when(enabled && !active, |d| {
            d.hover(|s| s.bg(theme::surface_hover()))
        })
        .when(enabled && active, |d| {
            d.hover(|s| s.bg(theme::accent_hover()))
        })
        .when(enabled, |d| d.cursor(CursorStyle::PointingHand))
        .child(svg().path(icon).size(px(ICON)).text_color(fg))
        .when(enabled, |d| {
            d.on_click(move |_, window, cx| on_click(window, cx))
        })
}

/// `rect` is window-local; `monitor` is the window's origin in global logical pixels.
pub fn tools_bar(
    s: &Session,
    session: &Entity<Session>,
    rect: Rect,
    monitor: Point,
) -> impl IntoElement {
    let highlighted = s.options_tool();
    positioned(rect)
        .flex()
        .flex_col()
        .items_center()
        .p(px(PAD))
        .gap(px(GAP))
        .child(grip(
            "tools-grip",
            "icons/grip-horizontal.svg",
            Bar::Tools,
            session,
            rect.origin,
            monitor,
        ))
        .children(Tool::ALL.map(|tool| {
            let session = session.clone();
            icon_button(
                tool.id(),
                tool.icon(),
                highlighted == Some(tool),
                true,
                move |_, cx| session.update(cx, |s, cx| s.set_tool(tool, cx)),
            )
        }))
        .child(
            div()
                .flex_none()
                .w(px(BUTTON - 8.0))
                .h(px(SEPARATOR))
                .bg(theme::border()),
        )
        .child({
            let session = session.clone();
            icon_button(
                "toggle-options",
                "icons/sliders-horizontal.svg",
                s.options_visible,
                true,
                move |_, cx| session.update(cx, |s, cx| s.toggle_options(cx)),
            )
        })
}

pub fn actions_bar(
    s: &Session,
    session: &Entity<Session>,
    rect: Rect,
    monitor: Point,
) -> impl IntoElement {
    let action = |f: fn(&mut Session, &mut gpui::Context<Session>)| {
        let session = session.clone();
        move |_: &mut Window, cx: &mut App| session.update(cx, f)
    };
    positioned(rect)
        .flex()
        .flex_row()
        .items_center()
        .p(px(PAD))
        .gap(px(GAP))
        .child(grip(
            "actions-grip",
            "icons/grip-vertical.svg",
            Bar::Actions,
            session,
            rect.origin,
            monitor,
        ))
        .child(icon_button(
            "undo",
            "icons/undo-2.svg",
            false,
            s.can_undo(),
            action(Session::undo),
        ))
        .child(icon_button(
            "redo",
            "icons/redo-2.svg",
            false,
            s.can_redo(),
            action(Session::redo),
        ))
        .child(icon_button(
            "save",
            "icons/save.svg",
            false,
            true,
            action(Session::save),
        ))
        .child(icon_button(
            "copy",
            "icons/copy.svg",
            false,
            true,
            action(Session::copy),
        ))
        .child(icon_button(
            "reselect",
            "icons/scan.svg",
            false,
            true,
            action(Session::reselect),
        ))
        .child(icon_button(
            "close",
            "icons/x.svg",
            false,
            true,
            action(Session::close),
        ))
}

type SessionAction = dyn Fn(&mut Session, &mut gpui::Context<Session>);

/// A text button; `active` gives it the accent fill.
fn button(
    id: impl Into<gpui::ElementId>,
    label: impl Into<SharedString>,
    active: bool,
    session: &Entity<Session>,
    action: impl Fn(&mut Session, &mut gpui::Context<Session>) + 'static,
) -> gpui::Stateful<Div> {
    let session = session.clone();
    let action: std::rc::Rc<SessionAction> = std::rc::Rc::new(action);
    div()
        .id(id)
        .flex_1()
        .h(px(ROW))
        .rounded_md()
        .flex()
        .items_center()
        .justify_center()
        .text_xs()
        .cursor(CursorStyle::PointingHand)
        .when(active, |d| {
            d.bg(theme::accent())
                .text_color(theme::accent_fg())
                .hover(|s| s.bg(theme::accent_hover()))
        })
        .when(!active, |d| {
            d.bg(theme::surface_raised())
                .text_color(theme::text())
                .hover(|s| s.bg(theme::surface_hover()))
        })
        .child(label.into())
        .on_click(move |_, _, cx| {
            let action = action.clone();
            session.update(cx, |s, cx| action(s, cx))
        })
}

fn label_cell(text: &'static str) -> Div {
    div()
        .flex_none()
        .w(px(LABEL_WIDTH))
        .h(px(ROW))
        .flex()
        .items_center()
        .text_xs()
        .text_color(theme::text_muted())
        .child(text)
}

fn row() -> Div {
    div().flex().items_center().gap(px(COLUMN_GAP)).h(px(ROW))
}

fn controls() -> Div {
    div()
        .flex_none()
        .w(px(CONTROLS_WIDTH))
        .flex()
        .items_center()
}

fn toggle_cell(
    id: &'static str,
    text: &'static str,
    on: bool,
    session: &Entity<Session>,
    toggle: Toggle,
) -> impl IntoElement {
    let session = session.clone();
    div()
        .id(id)
        .flex_none()
        .w(px(LABEL_WIDTH))
        .h(px(ROW))
        .px(px(5.0))
        .gap(px(5.0))
        .rounded_md()
        .flex()
        .items_center()
        .text_xs()
        .cursor(CursorStyle::PointingHand)
        .bg(theme::surface_raised())
        .hover(|s| s.bg(theme::surface_hover()))
        .text_color(if on {
            theme::text()
        } else {
            theme::text_muted()
        })
        .child(
            div()
                .flex_none()
                .size(px(10.0))
                .rounded_sm()
                .border_1()
                .border_color(if on {
                    theme::accent()
                } else {
                    theme::text_muted()
                })
                .when(on, |d| d.bg(theme::accent())),
        )
        .child(text)
        .on_click(move |_, _, cx| {
            session.update(cx, |s, cx| {
                s.update_settings(cx, |st| st.set_toggle(toggle, !st.is_on(toggle)))
            })
        })
}

fn swatch(
    id: impl Into<gpui::ElementId>,
    color: impl Into<gpui::Hsla>,
    selected: bool,
) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .flex_none()
        .size(px(SWATCH))
        .rounded_full()
        .bg(color.into())
        .border_2()
        .border_color(if selected {
            theme::accent()
        } else {
            theme::border()
        })
        .cursor(CursorStyle::PointingHand)
}

fn color_row(
    s: &Session,
    session: &Entity<Session>,
    index: usize,
    spec: &ColorRow,
) -> impl IntoElement {
    let ColorRow {
        slot,
        label,
        toggle,
    } = *spec;
    let on = toggle.is_none_or(|t| s.settings.is_on(t));
    let current = s.settings.color(slot);
    // Opacity is set separately for custom colours, so only their RGB has to match.
    let matches = |preset: Color| {
        if slot.is_custom() {
            current.with_alpha(0xff) == preset
        } else {
            current == preset
        }
    };
    let is_standard = slot.presets().iter().any(|&c| matches(c));
    let picking = s.color_input.as_ref().is_some_and(|i| i.slot == slot);

    let swatches = slot.presets().iter().enumerate().map(|(i, &color)| {
        let session = session.clone();
        // Translucent presets are shown opaque so they can be told apart.
        swatch(
            ("swatch", index * 16 + i),
            theme::color(color.with_alpha(0xff)),
            on && matches(color),
        )
        .on_click(move |_, _, cx| {
            session.update(cx, |s, cx| {
                if slot.is_custom() {
                    s.pick_color(slot, toggle, color, cx)
                } else {
                    s.update_settings(cx, |st| st.set_color(slot, color))
                }
            })
        })
    });
    let picker = slot.is_custom().then(|| {
        let session = session.clone();
        swatch(
            ("picker", index),
            if is_standard {
                theme::surface_raised().into()
            } else {
                theme::color(current)
            },
            picking || (on && !is_standard),
        )
        .flex()
        .items_center()
        .justify_center()
        .when(is_standard, |d| {
            d.child(
                svg()
                    .path("icons/pipette.svg")
                    .size(px(9.0))
                    .text_color(theme::text()),
            )
        })
        .on_click(move |_, _, cx| session.update(cx, |s, cx| s.toggle_color_input(slot, cx)))
    });

    row()
        .child(match toggle {
            Some(t) => toggle_cell(label, label, on, session, t).into_any_element(),
            None => label_cell(label).into_any_element(),
        })
        .child(
            controls()
                .gap(px(SWATCH_GAP))
                .when(!on, |d| d.opacity(0.45))
                .children(swatches)
                .children(picker),
        )
}

/// A labelled slider row; `value` is shown at the label's right.
fn slider_row(
    label: &'static str,
    value: String,
    control: Control,
    fraction: f32,
    session: &Entity<Session>,
    monitor: Point,
) -> Div {
    row()
        .child(
            div()
                .flex_none()
                .w(px(LABEL_WIDTH))
                .h(px(ROW))
                .flex()
                .items_center()
                .justify_between()
                .text_xs()
                .text_color(theme::text_muted())
                .child(label)
                .child(value),
        )
        .child(
            slider(control, fraction, theme::accent(), session, monitor)
                .flex_none()
                .w(px(CONTROLS_WIDTH))
                .h(px(ROW)),
        )
}

fn size_row(s: &Session, session: &Entity<Session>, tool: Tool, monitor: Point) -> Div {
    let size = s.settings.size(tool);
    let (min, max) = tool.size_range();
    slider_row(
        tool.size_label(),
        format!("{} px", size.round()),
        Control::Size,
        (size - min) / (max - min),
        session,
        monitor,
    )
}

fn opacity_row(
    s: &Session,
    session: &Entity<Session>,
    spec: &ColorRow,
    monitor: Point,
) -> impl IntoElement {
    let color = s.settings.color(spec.slot);
    let on = spec.toggle.is_none_or(|t| s.settings.is_on(t));
    let fraction = color.a as f32 / 255.0;
    slider_row(
        "Opacity",
        format!("{}%", (fraction * 100.0).round()),
        Control::Opacity(spec.slot),
        fraction,
        session,
        monitor,
    )
    .pl(px(5.0))
    .when(!on, |d| d.opacity(0.45))
}

/// The colour wheel with its brightness slider and hex field, shown under the rows of the
/// colour being picked.
fn picker_block(
    s: &Session,
    session: &Entity<Session>,
    slot: ColorSlot,
    monitor: Point,
) -> Option<impl IntoElement> {
    let input = s.color_input.as_ref()?;
    let field = div()
        .h(px(ROW))
        .px(px(6.0))
        .rounded_md()
        .bg(theme::surface_raised())
        .border_1()
        .border_color(if input.is_valid() {
            theme::accent()
        } else {
            theme::invalid()
        })
        .flex()
        .items_center()
        .text_xs()
        .when(input.text.is_empty(), |d| {
            d.child(div().text_color(theme::text_muted()).child("#RRGGBB"))
        })
        .when(!input.text.is_empty(), |d| d.child(input.text.clone()))
        .child(div().flex_none().w(px(1.0)).h(px(12.0)).bg(theme::text()));

    Some(
        div()
            .flex()
            .items_center()
            .gap(px(COLUMN_GAP))
            .h(px(WHEEL))
            .child(
                wheel(Control::Wheel(slot), input.hsv, session, monitor)
                    .flex_none()
                    .size(px(WHEEL)),
            )
            .child(
                div()
                    .flex_none()
                    .w(px(CONTROLS_WIDTH))
                    .flex()
                    .flex_col()
                    .gap(px(3.0))
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme::text_muted())
                            .child("Brightness"),
                    )
                    .child(
                        slider(
                            Control::Brightness(slot),
                            input.hsv.2,
                            theme::accent(),
                            session,
                            monitor,
                        )
                        .flex_none()
                        .w_full()
                        .h(px(16.0)),
                    )
                    .child(field),
            ),
    )
}

/// Turns `pattern` on, or back to solid if it already is.
fn toggled(current: StrokePattern, pattern: StrokePattern) -> StrokePattern {
    if current == pattern {
        StrokePattern::Solid
    } else {
        pattern
    }
}

pub fn options_panel(
    s: &Session,
    session: &Entity<Session>,
    tool: Tool,
    rect: Rect,
    monitor: Point,
) -> impl IntoElement {
    let settings = &s.settings;
    let mut rows: Vec<gpui::AnyElement> =
        vec![size_row(s, session, tool, monitor).into_any_element()];
    for (index, spec) in tool.color_rows().iter().enumerate() {
        rows.push(color_row(s, session, index, spec).into_any_element());
        if spec.slot.is_custom() {
            rows.push(opacity_row(s, session, spec, monitor).into_any_element());
        }
        if s.color_input.as_ref().is_some_and(|i| i.slot == spec.slot)
            && let Some(picker) = picker_block(s, session, spec.slot, monitor)
        {
            rows.push(picker.into_any_element());
        }
    }
    let setting =
        |id: &'static str, label: &'static str, active: bool, apply: fn(&mut ToolSettings)| {
            button(id, label, active, session, move |s, cx| {
                s.update_settings(cx, apply)
            })
        };
    match tool {
        Tool::Line => rows.push(
            div()
                .flex()
                .gap(px(3.0))
                .child(setting(
                    "arrow-start",
                    "← Arrow",
                    settings.arrow_start,
                    |st| st.arrow_start = !st.arrow_start,
                ))
                .child(setting("dashed", "Dashed", settings.dashed, |st| {
                    st.dashed = !st.dashed
                }))
                .child(setting("arrow-end", "Arrow →", settings.arrow_end, |st| {
                    st.arrow_end = !st.arrow_end
                }))
                .into_any_element(),
        ),
        Tool::Pen => rows.push(
            div()
                .flex()
                .gap(px(3.0))
                .child(setting(
                    "dashed",
                    "Dashed",
                    settings.pen_pattern == StrokePattern::Dashed,
                    |st| st.pen_pattern = toggled(st.pen_pattern, StrokePattern::Dashed),
                ))
                .child(setting(
                    "dotted",
                    "Dotted",
                    settings.pen_pattern == StrokePattern::Dotted,
                    |st| st.pen_pattern = toggled(st.pen_pattern, StrokePattern::Dotted),
                ))
                .into_any_element(),
        ),
        Tool::Step => rows.push(
            div()
                .flex()
                .gap(px(3.0))
                .child(setting(
                    "step-circle",
                    "Circle",
                    settings.step_shape == StepShape::Circle,
                    |st| st.step_shape = StepShape::Circle,
                ))
                .child(setting(
                    "step-square",
                    "Square",
                    settings.step_shape == StepShape::Square,
                    |st| st.step_shape = StepShape::Square,
                ))
                .into_any_element(),
        ),
        _ => {}
    }

    positioned(rect)
        .flex()
        .flex_col()
        .p(px(PANEL_PAD))
        .gap(px(ROW_GAP))
        .children(rows)
}
