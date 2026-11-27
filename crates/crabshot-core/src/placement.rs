use crate::geometry::{Point, Rect, Size};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToolbarLayout {
    /// Space between the selection and a bar, and between the two bars.
    pub gap: f32,
    /// Minimum distance between a bar and the monitor edge.
    pub margin: f32,
}

impl Default for ToolbarLayout {
    fn default() -> Self {
        Self {
            gap: 8.0,
            margin: 8.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Toolbar {
    pub size: Size,
    /// Where the user dragged the bar's top-left corner, if they did.
    pub dragged_to: Option<Point>,
}

impl Toolbar {
    pub fn new(size: Size) -> Self {
        Self {
            size,
            dragged_to: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    /// Vertical annotation-tools bar, right of the selection.
    pub tools: Rect,
    /// Horizontal actions bar, below the selection.
    pub actions: Rect,
}

/// The monitor that hosts the toolbars: the one containing the selection's bottom-right
/// corner, or the nearest one if that corner lies in a gap between monitors.
pub fn monitor_for(selection: &Rect, monitors: &[Rect]) -> Option<Rect> {
    // Nudge inward so a selection ending exactly on a shared edge picks the monitor it covers.
    let corner = selection.bottom_right() - Point::new(0.5, 0.5);
    monitors
        .iter()
        .find(|m| m.contains(corner))
        .or_else(|| {
            monitors.iter().min_by(|a, b| {
                let da = corner.distance(a.clamp_point(corner));
                let db = corner.distance(b.clamp_point(corner));
                da.total_cmp(&db)
            })
        })
        .copied()
}

pub fn place_toolbars(
    selection: &Rect,
    monitor: &Rect,
    tools: Toolbar,
    actions: Toolbar,
    layout: ToolbarLayout,
) -> Placement {
    let bounds = monitor.inflate(-layout.margin);
    let gap = layout.gap;

    let preferred_tools = Point::new(
        selection.right() + gap,
        selection.bottom() - tools.size.height,
    );
    let preferred_actions = Point::new(
        selection.right() - actions.size.width,
        selection.bottom() + gap,
    );
    let mut t = Rect::from_origin_size(tools.dragged_to.unwrap_or(preferred_tools), tools.size)
        .moved_within(&bounds);
    let mut a = Rect::from_origin_size(
        actions.dragged_to.unwrap_or(preferred_actions),
        actions.size,
    )
    .moved_within(&bounds);

    if t.intersects(&a) {
        let resolved = (actions.dragged_to.is_none())
            .then(|| step_aside(&a, &t, gap, &bounds))
            .flatten();
        match resolved {
            Some(moved) => a = moved,
            None if tools.dragged_to.is_none() => {
                if let Some(moved) = step_aside(&t, &a, gap, &bounds) {
                    t = moved;
                }
            }
            None => {}
        }
    }

    Placement {
        tools: t,
        actions: a,
    }
}

/// Where the tool-options panel goes: the first spot that is on screen, outside the
/// selection and clear of both bars. If the selection leaves no such spot (it fills the
/// monitor, say), the panel sits beside the tools bar instead.
///
/// `anchor_y` is the top of the tool button the panel belongs to; beside the tools bar the
/// panel lines up with it, shifting only as far as needed to stay on screen.
pub fn place_panel(
    selection: &Rect,
    monitor: &Rect,
    bars: &Placement,
    size: Size,
    anchor_y: f32,
    layout: ToolbarLayout,
) -> Rect {
    let bounds = monitor.inflate(-layout.margin);
    let gap = layout.gap;
    let (tools, actions) = (bars.tools, bars.actions);
    let at = |x: f32, y: f32| Rect::from_origin_size(Point::new(x, y), size);
    let (w, h) = (size.width, size.height);
    [
        at(tools.right() + gap, anchor_y),
        at(tools.left(), tools.top() - gap - h),
        at(actions.left() - gap - w, actions.top()),
        at(actions.right() - w, actions.bottom() + gap),
        at(selection.left(), selection.bottom() + gap),
        at(selection.left() - gap - w, selection.bottom() - h),
        at(selection.right() - w, selection.top() - gap - h),
    ]
    .into_iter()
    .map(|c| c.moved_within(&bounds))
    .find(|c| {
        bounds.contains_rect(c)
            && !c.intersects(selection)
            && !c.intersects(&tools)
            && !c.intersects(&actions)
    })
    .unwrap_or_else(|| {
        let beside = at(tools.left() - gap - w, anchor_y).moved_within(&bounds);
        step_aside(&beside, &actions, gap, &bounds)
            .filter(|_| beside.intersects(&actions))
            .unwrap_or(beside)
    })
}

/// Moves `bar` to the closest spot beside `fixed` (left, above, right or below) that stays
/// within `bounds` without overlapping it. `None` if no such spot exists.
fn step_aside(bar: &Rect, fixed: &Rect, gap: f32, bounds: &Rect) -> Option<Rect> {
    let Size { width, height } = bar.size;
    [
        Point::new(fixed.left() - gap - width, bar.top()),
        Point::new(bar.left(), fixed.top() - gap - height),
        Point::new(fixed.right() + gap, bar.top()),
        Point::new(bar.left(), fixed.bottom() + gap),
    ]
    .into_iter()
    .map(|origin| Rect::from_origin_size(origin, bar.size).moved_within(bounds))
    .filter(|candidate| !candidate.intersects(fixed))
    .min_by(|x, y| {
        let dx = x.origin.distance(bar.origin);
        let dy = y.origin.distance(bar.origin);
        dx.total_cmp(&dy)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const MONITOR: Rect = Rect {
        origin: Point::new(0.0, 0.0),
        size: Size::new(1920.0, 1080.0),
    };
    const TOOLS: Size = Size::new(44.0, 320.0);
    const ACTIONS: Size = Size::new(260.0, 44.0);

    fn place(selection: Rect) -> Placement {
        place_toolbars(
            &selection,
            &MONITOR,
            Toolbar::new(TOOLS),
            Toolbar::new(ACTIONS),
            ToolbarLayout::default(),
        )
    }

    fn assert_on_screen(p: &Placement) {
        let bounds = MONITOR.inflate(-ToolbarLayout::default().margin);
        assert!(
            bounds.contains_rect(&p.tools),
            "tools off screen: {:?}",
            p.tools
        );
        assert!(
            bounds.contains_rect(&p.actions),
            "actions off screen: {:?}",
            p.actions
        );
        assert!(!p.tools.intersects(&p.actions), "bars overlap: {p:?}");
    }

    #[test]
    fn default_spot_is_outside_the_bottom_right_corner() {
        let sel = Rect::new(400.0, 200.0, 800.0, 500.0);
        let p = place(sel);
        assert_eq!(p.tools, Rect::new(1208.0, 380.0, 44.0, 320.0));
        assert_eq!(p.actions, Rect::new(940.0, 708.0, 260.0, 44.0));
        assert_on_screen(&p);
    }

    #[test]
    fn selection_touching_the_right_edge_pushes_tools_inward() {
        let sel = Rect::new(1200.0, 200.0, 720.0, 500.0);
        let p = place(sel);
        assert_eq!(p.tools.right(), 1912.0);
        assert!(p.tools.left() < sel.right());
        assert_on_screen(&p);
    }

    #[test]
    fn selection_touching_the_bottom_edge_pushes_actions_inward() {
        let sel = Rect::new(400.0, 600.0, 800.0, 480.0);
        let p = place(sel);
        assert_eq!(p.actions.bottom(), 1072.0);
        assert!(p.actions.top() < sel.bottom());
        assert_on_screen(&p);
    }

    #[test]
    fn fullscreen_selection_keeps_both_bars_inside_and_apart() {
        let p = place(MONITOR);
        assert_on_screen(&p);
        assert_eq!(p.tools.bottom_right(), Point::new(1912.0, 1072.0));
        assert_eq!(p.actions.right(), p.tools.left() - 8.0);
    }

    #[test]
    fn dragged_bar_is_clamped_but_never_moved_aside() {
        let sel = Rect::new(400.0, 200.0, 800.0, 500.0);
        let p = place_toolbars(
            &sel,
            &MONITOR,
            Toolbar {
                size: TOOLS,
                dragged_to: Some(Point::new(5000.0, -40.0)),
            },
            Toolbar {
                size: ACTIONS,
                dragged_to: Some(Point::new(1600.0, 100.0)),
            },
            ToolbarLayout::default(),
        );
        assert_eq!(p.tools.origin, Point::new(1868.0, 8.0));
        assert_eq!(p.actions.origin, Point::new(1600.0, 100.0));
    }

    #[test]
    fn undragged_bar_steps_away_from_a_dragged_one() {
        let sel = Rect::new(400.0, 200.0, 800.0, 500.0);
        let default = place(sel);
        let p = place_toolbars(
            &sel,
            &MONITOR,
            Toolbar::new(TOOLS),
            Toolbar {
                size: ACTIONS,
                dragged_to: Some(default.tools.origin),
            },
            ToolbarLayout::default(),
        );
        assert_eq!(p.actions.origin, default.tools.origin);
        assert_on_screen(&p);
    }

    const PANEL: Size = Size::new(170.0, 96.0);
    /// Offset of the active tool's button below the top of the tools bar.
    const ANCHOR: f32 = 70.0;

    fn panel_for(selection: Rect) -> (Placement, Rect) {
        let bars = place(selection);
        let panel = place_panel(
            &selection,
            &MONITOR,
            &bars,
            PANEL,
            bars.tools.top() + ANCHOR,
            ToolbarLayout::default(),
        );
        (bars, panel)
    }

    fn assert_panel_clear(selection: &Rect, bars: &Placement, panel: &Rect) {
        let bounds = MONITOR.inflate(-ToolbarLayout::default().margin);
        assert!(bounds.contains_rect(panel), "panel off screen: {panel:?}");
        assert!(!panel.intersects(&bars.tools) && !panel.intersects(&bars.actions));
        assert!(
            !panel.intersects(selection),
            "panel covers the selection: {panel:?}"
        );
    }

    #[test]
    fn panel_opens_beside_the_tools_bar_level_with_the_tool() {
        let sel = Rect::new(400.0, 200.0, 800.0, 500.0);
        let (bars, panel) = panel_for(sel);
        assert_eq!(
            panel.origin,
            Point::new(bars.tools.right() + 8.0, bars.tools.top() + ANCHOR)
        );
        assert_panel_clear(&sel, &bars, &panel);
    }

    #[test]
    fn panel_shifts_up_only_as_far_as_the_screen_edge_requires() {
        let sel = Rect::new(400.0, 500.0, 800.0, 540.0);
        let bars = place(sel);
        let anchor = bars.tools.bottom() - 30.0;
        let panel = place_panel(
            &sel,
            &MONITOR,
            &bars,
            PANEL,
            anchor,
            ToolbarLayout::default(),
        );
        assert_eq!(panel.left(), bars.tools.right() + 8.0);
        assert_eq!(panel.bottom(), 1072.0);
        assert!(panel.top() < anchor);
    }

    #[test]
    fn panel_moves_below_when_the_selection_reaches_the_right_edge() {
        let sel = Rect::new(900.0, 200.0, 1020.0, 500.0);
        let (bars, panel) = panel_for(sel);
        assert!(panel.top() >= sel.bottom());
        assert_panel_clear(&sel, &bars, &panel);
    }

    #[test]
    fn panel_finds_room_above_or_beside_when_right_and_bottom_are_taken() {
        let sel = Rect::new(600.0, 300.0, 1320.0, 780.0);
        let (bars, panel) = panel_for(sel);
        assert_panel_clear(&sel, &bars, &panel);
    }

    #[test]
    fn panel_falls_back_inside_a_fullscreen_selection() {
        let (bars, panel) = panel_for(MONITOR);
        let bounds = MONITOR.inflate(-ToolbarLayout::default().margin);
        assert!(bounds.contains_rect(&panel));
        assert!(!panel.intersects(&bars.tools) && !panel.intersects(&bars.actions));
    }

    #[test]
    fn monitor_choice_follows_bottom_right_corner() {
        let left = Rect::new(0.0, 0.0, 1920.0, 1080.0);
        let right = Rect::new(1920.0, 0.0, 1920.0, 1080.0);
        let monitors = [left, right];
        let spanning = Rect::new(1500.0, 100.0, 1000.0, 400.0);
        assert_eq!(monitor_for(&spanning, &monitors), Some(right));
        assert_eq!(monitor_for(&left, &monitors), Some(left));
        let below_everything = Rect::new(100.0, 1200.0, 50.0, 50.0);
        assert_eq!(monitor_for(&below_everything, &monitors), Some(left));
    }
}
