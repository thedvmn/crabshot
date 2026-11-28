//! Developer diagnostics, run with `CRABSHOT_SELFTEST=<mode> crabshot capture`. They drive
//! the session through the same entry points as real input, in a throwaway instance that
//! leaves a running daemon alone and quits when done.
//!
//! - `scene` draws one of every annotation on the first monitor, writes the export to
//!   `target/selftest-export.png`, and keeps the overlay up for a few seconds so the
//!   on-screen preview can be compared against that file.
//! - `bench` simulates drags one frame at a time and logs the frame intervals.

use std::time::{Duration, Instant};

use crabshot_core::{
    export,
    geometry::{Point, Rect},
};
use crabshot_ui::{Overlay, Session, Tool};
use gpui::{AnyWindowHandle, App, AsyncApp, Entity};

static REPEATS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(4);

/// In `latency` mode, whether the daemon should capture once more after a close.
pub fn capture_again() -> bool {
    use std::sync::atomic::Ordering;
    std::env::var("CRABSHOT_SELFTEST").as_deref() == Ok("latency")
        && REPEATS
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_sub(1))
            .is_ok()
}

/// `CRABSHOT_SELFTEST_BACKDROP` (hex) replaces what was captured with one solid colour, so
/// screenshots of a self-test show nothing of the user's screen. `readme` mode also turns
/// off the dimming: rendering it over black and over white lets the screenshots be turned
/// into an image with true transparency.
pub fn staged_backdrop(mut set: crabshot_capture::CaptureSet) -> crabshot_capture::CaptureSet {
    let readme = std::env::var("CRABSHOT_SELFTEST").as_deref() == Ok("readme");
    let backdrop = std::env::var("CRABSHOT_SELFTEST_BACKDROP").ok();
    if !enabled() || (!readme && backdrop.is_none()) {
        return set;
    }
    let color = backdrop
        .and_then(|hex| crabshot_core::document::Color::from_hex(&hex))
        .unwrap_or(crabshot_core::document::Color::rgb(0));
    if readme {
        crabshot_ui::set_screen_dim(false);
    }
    for capture in &mut set.captures {
        capture.rgba = [color.r, color.g, color.b, 255].repeat(capture.rgba.len() / 4);
    }
    set
}

/// A wide region showing every tool and several of their options, with both bars, for the
/// README. Over a transparent backdrop, so labels use colours that read on light and dark
/// pages alike.
async fn readme(session: &Entity<Session>, cx: &AsyncApp) {
    use crabshot_core::document::{Color, StepShape, StrokePattern};
    use crabshot_ui::{ColorSlot, Toggle};
    const RED: Color = Color::rgb(0xef4444);
    const BLUE: Color = Color::rgb(0x3b82f6);
    const GREEN: Color = Color::rgb(0x22c55e);
    const ORANGE: Color = Color::rgb(0xf97316);
    const WHITE: Color = Color::rgb(0xffffff);
    const SHADE: Color = Color::rgb(0x0c0a09).with_alpha(0xd9);

    let monitor = first_monitor(session, cx);
    let at = |x: f32, y: f32| monitor.origin + Point::new(200.0 + x, 200.0 + y);
    let tool = |tool: Tool| with(session, cx, |s, cx| s.set_tool(tool, cx));
    let color = |c: Color| with(session, cx, |s, cx| s.set_color(ColorSlot::Primary, c, cx));
    let settings = |f: &dyn Fn(&mut crabshot_ui::ToolSettings)| {
        with(session, cx, |s, cx| s.update_settings(cx, |st| f(st)))
    };
    let click = |p: Point| {
        with(session, cx, |s, cx| {
            s.pointer_down(p, 1, false, cx);
            s.pointer_up(cx);
        })
    };
    let stroke = |points: Vec<Point>, shift: bool| {
        with(session, cx, |s, cx| {
            s.pointer_down(points[0], 1, false, cx);
            for p in &points[1..] {
                s.pointer_move(*p, shift, cx);
            }
            s.pointer_up(cx);
        })
    };
    // Types `content` at `p` and returns the text's bounds.
    let text = |p: Point, content: &str| -> Rect {
        cx.update(|cx| {
            session.update(cx, |s, cx| {
                s.pointer_down(p, 1, false, cx);
                s.pointer_up(cx);
                s.type_text(content, cx);
                s.finish_text(cx);
                s.selected = None;
                let bounds = s.doc().shapes().last().map(|shape| shape.kind.bounds());
                bounds.unwrap_or_default()
            })
        })
    };
    // Covers the part of `bounds` right of `from` (0–1 of its width) with the current tool.
    // The drag starts just outside the text, so it doesn't grab the text instead.
    let cover = |bounds: Rect, from: f32| {
        let left = bounds.left() + bounds.size.width * from;
        drag(
            session,
            cx,
            Point::new(left, bounds.top() - 8.0),
            Point::new(bounds.right() + 6.0, bounds.bottom() + 6.0),
        );
        with(session, cx, |s, _| s.selected = None);
    };

    drag(session, cx, at(0.0, 0.0), at(783.0, 379.0));

    // Left: a numbered list of the shape tools.
    tool(Tool::Rect);
    drag(session, cx, at(84.0, 30.0), at(244.0, 82.0));
    tool(Tool::Ellipse);
    color(BLUE);
    drag(session, cx, at(84.0, 112.0), at(244.0, 168.0));
    tool(Tool::Highlighter);
    settings(&|st| st.set_size(Tool::Highlighter, 30.0));
    stroke(vec![at(98.0, 224.0), at(230.0, 225.0)], true);
    tool(Tool::Pen);
    color(GREEN);
    stroke(
        (0..=160)
            .map(|i| {
                let t = i as f32;
                at(88.0 + t, 308.0 + (t / 13.0).sin() * 14.0)
            })
            .collect(),
        false,
    );
    tool(Tool::Step);
    color(RED);
    for y in [56.0, 140.0, 224.0] {
        click(at(44.0, y));
    }
    settings(&|st| st.step_shape = StepShape::Square);
    color(ORANGE);
    click(at(44.0, 308.0));
    settings(&|st| st.step_shape = StepShape::Circle);

    // Middle: a filled box, a labelled arrow and a dashed measurement.
    tool(Tool::Rect);
    settings(&|st| {
        st.set_toggle(Toggle::Fill, true);
        st.fill_color = ORANGE.with_alpha(0x4d);
    });
    drag(session, cx, at(296.0, 30.0), at(500.0, 120.0));
    settings(&|st| st.set_toggle(Toggle::Fill, false));
    tool(Tool::Text);
    settings(&|st| {
        st.text_background = true;
        st.background_color = RED;
        st.primary = WHITE;
        st.set_size(Tool::Text, 32.0);
    });
    let label = text(at(330.0, 240.0), "Crabshot");
    tool(Tool::Line);
    color(RED);
    let x = label.center().x;
    drag(
        session,
        cx,
        Point::new(x, label.top() - 10.0),
        Point::new(x, at(0.0, 128.0).y),
    );
    with(session, cx, |s, _| s.selected = None);
    color(BLUE);
    settings(&|st| {
        st.dashed = true;
        st.arrow_start = true;
    });
    drag(session, cx, at(300.0, 318.0), at(496.0, 318.0));
    settings(&|st| {
        st.dashed = false;
        st.arrow_start = false;
    });
    tool(Tool::Text);
    settings(&|st| {
        st.text_background = false;
        st.primary = BLUE;
        st.set_size(Tool::Text, 18.0);
    });
    text(at(364.0, 330.0), "196 px");

    // Right: secrets hidden with blur and pixelation, and a hand-drawn check.
    settings(&|st| {
        st.text_background = true;
        st.background_color = SHADE;
        st.primary = WHITE;
        st.set_size(Tool::Text, 20.0);
    });
    let key = text(at(548.0, 40.0), "Token: sk_51Hc9Qx");
    let email = text(at(548.0, 124.0), "Email: jane@acme.io");
    tool(Tool::Blur);
    settings(&|st| st.set_size(Tool::Blur, 8.0));
    cover(key, 0.38);
    tool(Tool::Obfuscate);
    settings(&|st| st.set_size(Tool::Obfuscate, 8.0));
    cover(email, 0.31);
    tool(Tool::Pen);
    color(GREEN);
    settings(&|st| {
        st.set_size(Tool::Pen, 8.0);
        st.pen_pattern = StrokePattern::Solid;
    });
    stroke(
        vec![at(574.0, 268.0), at(604.0, 300.0), at(664.0, 222.0)],
        false,
    );
    color(ORANGE);
    settings(&|st| {
        st.set_size(Tool::Pen, 4.0);
        st.pen_pattern = StrokePattern::Dotted;
    });
    stroke(
        (0..=120)
            .map(|i| {
                let t = i as f32 / 120.0 * std::f32::consts::TAU;
                at(620.0 + 100.0 * t.cos(), 262.0 + 66.0 * t.sin())
            })
            .collect(),
        false,
    );

    with(session, cx, |s, cx| {
        s.selected = None;
        s.set_tool(Tool::Line, cx);
    });
    log::info!("selftest: readme scene ready");
    hold(cx).await;
    with(session, cx, |s, cx| s.close(cx));
}

/// Pen strokes (plain, dotted, one crossing itself) and highlighter marks, then the pen's
/// options panel.
async fn freehand(session: &Entity<Session>, cx: &AsyncApp) {
    use crabshot_core::document::Color;
    let monitor = first_monitor(session, cx);
    let at = |x: f32, y: f32| monitor.origin + Point::new(x, y);
    drag(session, cx, at(300.0, 200.0), at(1000.0, 650.0));

    let stroke = |points: Vec<Point>, shift: bool| {
        with(session, cx, |s, cx| {
            s.pointer_down(points[0], 1, false, cx);
            for p in &points[1..] {
                s.pointer_move(*p, shift, cx);
            }
            s.pointer_up(cx);
        });
    };
    let wave = |y0: f32, amplitude: f32| -> Vec<Point> {
        (0..=240)
            .map(|i| {
                let t = i as f32;
                at(340.0 + t * 2.0, y0 + (t / 12.0).sin() * amplitude)
            })
            .collect()
    };

    with(session, cx, |s, cx| s.set_tool(Tool::Highlighter, cx));
    stroke(vec![at(350.0, 260.0), at(700.0, 260.0)], true);
    with(session, cx, |s, cx| {
        s.update_settings(cx, |st| {
            st.set_color(
                crabshot_ui::ColorSlot::Highlight,
                crabshot_ui::HIGHLIGHT_COLORS[2],
            );
            st.set_size(Tool::Highlighter, 30.0);
        })
    });
    stroke(wave(330.0, 25.0), false);

    with(session, cx, |s, cx| s.set_tool(Tool::Pen, cx));
    stroke(wave(300.0, 40.0), false);
    with(session, cx, |s, cx| {
        s.set_color(crabshot_ui::ColorSlot::Primary, Color::rgb(0x3b82f6), cx);
        s.update_settings(cx, |st| {
            st.pen_pattern = crabshot_core::document::StrokePattern::Dotted;
            st.set_size(Tool::Pen, 6.0);
        });
    });
    stroke(wave(450.0, 30.0), false);
    // Slow hand-drawn input: one sample per pixel, snapped to whole pixels.
    with(session, cx, |s, cx| {
        s.set_color(crabshot_ui::ColorSlot::Primary, Color::rgb(0xef4444), cx);
        s.update_settings(cx, |st| {
            st.pen_pattern = crabshot_core::document::StrokePattern::Solid;
            st.set_size(Tool::Pen, 3.0);
        });
    });
    let snapped: Vec<Point> = (0..=360)
        .map(|i| {
            let t = i as f32;
            let p = at(340.0 + t, 560.0 + (t / 40.0).sin() * 30.0 + t * 0.1);
            Point::new(p.x.round(), p.y.round())
        })
        .collect();
    stroke(snapped, false);
    with(session, cx, |s, cx| {
        s.set_color(crabshot_ui::ColorSlot::Primary, Color::rgb(0x22c55e), cx);
        s.set_alpha(crabshot_ui::ColorSlot::Primary, 0x80, cx);
        s.update_settings(cx, |st| {
            st.pen_pattern = crabshot_core::document::StrokePattern::Dashed;
            st.set_size(Tool::Pen, 10.0);
        });
    });
    let knot: Vec<Point> = (0..=200)
        .map(|i| {
            let t = i as f32 / 200.0 * std::f32::consts::TAU;
            at(820.0 + 90.0 * t.cos(), 540.0 + 60.0 * (2.0 * t).sin())
        })
        .collect();
    stroke(knot, false);

    let shapes = cx.update(|cx| {
        session
            .read(cx)
            .doc()
            .shapes()
            .iter()
            .map(|s| match &s.kind {
                crabshot_core::document::ShapeKind::Freehand { points, .. } => points.len(),
                _ => 0,
            })
            .collect::<Vec<_>>()
    });
    log::info!("selftest: freehand point counts after simplification {shapes:?}");
    let pixmap = cx.update(|cx| session.update(cx, |s, cx| s.export(cx)));
    if let Some(png) = pixmap.and_then(|p| export::encode_png(&p).ok()) {
        std::fs::write("target/selftest-freehand.png", png).ok();
    }
    let panel = match std::env::var("CRABSHOT_SELFTEST_PANEL").as_deref() {
        Ok("highlighter") => Tool::Highlighter,
        Ok("text") => Tool::Text,
        _ => Tool::Pen,
    };
    with(session, cx, |s, cx| {
        s.selected = None;
        s.set_tool(panel, cx);
        if panel != Tool::Pen {
            s.set_tool(panel, cx);
        }
    });
    hold(cx).await;
    with(session, cx, |s, cx| s.close(cx));
}

pub fn enabled() -> bool {
    std::env::var_os("CRABSHOT_SELFTEST").is_some()
}

/// Self-tests never read or write the user's settings; only the theme can be overridden,
/// with `CRABSHOT_SELFTEST_THEME=light|dark`.
pub fn config() -> crabshot_ui::Config {
    crabshot_ui::Config {
        theme: match std::env::var("CRABSHOT_SELFTEST_THEME").as_deref() {
            Ok("light") => crabshot_ui::ThemeChoice::Light,
            _ => crabshot_ui::ThemeChoice::Dark,
        },
        ..Default::default()
    }
}

/// `CRABSHOT_SELFTEST=settings crabshot settings` shows the settings window briefly.
pub fn hold_settings(cx: &mut App) {
    if !enabled() {
        return;
    }
    cx.spawn(async move |cx| {
        hold(cx).await;
        cx.update(|cx| cx.quit());
    })
    .detach();
}

pub fn maybe_run(overlay: &Overlay, cx: &mut App) {
    let Ok(mode) = std::env::var("CRABSHOT_SELFTEST") else {
        return;
    };
    let session = overlay.session.clone();
    let Some(window) = overlay.windows().first().copied() else {
        return;
    };
    cx.spawn(async move |cx| {
        pause(cx, 400).await;
        match mode.as_str() {
            "scene" => scene(&session, cx).await,
            "ui" => ui(&session, cx).await,
            "colors" => colors(&session, cx).await,
            "readme" => readme(&session, cx).await,
            "freehand" => freehand(&session, cx).await,
            "latency" => {
                // Leave the overlay up briefly, then close it; the daemon captures again
                // while repeats remain, and only the last round quits.
                pause(cx, 600).await;
                with(&session, cx, |s, cx| s.close(cx));
                if REPEATS.load(std::sync::atomic::Ordering::Relaxed) > 0 {
                    return;
                }
            }
            "bench" => bench(&session, window, cx).await,
            other => log::error!("unknown CRABSHOT_SELFTEST mode {other:?}"),
        }
        pause(cx, 300).await;
        cx.update(|cx| cx.quit());
    })
    .detach();
}

/// Keeps the overlay up for inspection: `CRABSHOT_SELFTEST_HOLD` milliseconds, default 4000.
async fn hold(cx: &AsyncApp) {
    let ms = std::env::var("CRABSHOT_SELFTEST_HOLD")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(4000);
    pause(cx, ms).await;
}

async fn pause(cx: &AsyncApp, ms: u64) {
    cx.background_executor()
        .timer(Duration::from_millis(ms))
        .await;
}

fn with(
    session: &Entity<Session>,
    cx: &AsyncApp,
    f: impl FnOnce(&mut Session, &mut gpui::Context<Session>),
) {
    cx.update(|cx| session.update(cx, f));
}

fn drag(session: &Entity<Session>, cx: &AsyncApp, from: Point, to: Point) {
    with(session, cx, |s, cx| {
        s.pointer_down(from, 1, false, cx);
        s.pointer_move(to, false, cx);
        s.pointer_up(cx);
    });
}

fn first_monitor(session: &Entity<Session>, cx: &AsyncApp) -> Rect {
    cx.update(|cx| {
        let s = session.read(cx);
        s.monitors[0].monitor.logical.scale(s.scale)
    })
}

async fn scene(session: &Entity<Session>, cx: &AsyncApp) {
    let monitor = first_monitor(session, cx);
    let at = |x: f32, y: f32| monitor.origin + Point::new(x, y);
    with(session, cx, |s, cx| {
        s.pointer_down(monitor.center(), 2, false, cx)
    });

    with(session, cx, |s, cx| s.set_tool(Tool::Rect, cx));
    drag(session, cx, at(200.0, 200.0), at(520.0, 330.0));
    with(session, cx, |s, cx| {
        s.update_settings(cx, |st| st.set_toggle(crabshot_ui::Toggle::Fill, true))
    });
    drag(session, cx, at(560.0, 200.0), at(760.0, 330.0));
    with(session, cx, |s, cx| {
        s.update_settings(cx, |st| st.set_toggle(crabshot_ui::Toggle::Fill, false))
    });

    with(session, cx, |s, cx| s.set_tool(Tool::Ellipse, cx));
    drag(session, cx, at(800.0, 200.0), at(1100.0, 330.0));

    with(session, cx, |s, cx| s.set_tool(Tool::Line, cx));
    drag(session, cx, at(200.0, 400.0), at(520.0, 520.0));
    with(session, cx, |s, cx| {
        s.update_settings(cx, |st| {
            st.dashed = true;
            st.arrow_start = true;
        })
    });
    drag(session, cx, at(560.0, 480.0), at(900.0, 400.0));
    with(session, cx, |s, cx| {
        s.update_settings(cx, |st| {
            st.dashed = false;
            st.arrow_start = false;
        })
    });

    with(session, cx, |s, cx| {
        s.set_tool(Tool::Text, cx);
        s.pointer_down(at(200.0, 600.0), 1, false, cx);
        s.pointer_up(cx);
        s.type_text("Hello GPU preview", cx);
        s.finish_text(cx);
        s.update_settings(cx, |st| st.text_background = true);
        s.pointer_down(at(200.0, 680.0), 1, false, cx);
        s.pointer_up(cx);
        s.type_text("With background", cx);
        s.finish_text(cx);
        s.update_settings(cx, |st| st.text_background = false);
    });

    with(session, cx, |s, cx| s.set_tool(Tool::Step, cx));
    for x in [960.0, 1010.0, 1060.0] {
        with(session, cx, |s, cx| {
            s.pointer_down(at(x, 450.0), 1, false, cx);
            s.pointer_up(cx);
        });
    }

    with(session, cx, |s, cx| s.set_tool(Tool::Blur, cx));
    drag(session, cx, at(1150.0, 150.0), at(1500.0, 500.0));
    with(session, cx, |s, cx| s.set_tool(Tool::Obfuscate, cx));
    drag(session, cx, at(1150.0, 550.0), at(1500.0, 850.0));
    with(session, cx, |s, cx| s.escape(cx));

    let pixmap = cx.update(|cx| session.update(cx, |s, cx| s.export(cx)));
    if let Some(pixmap) = pixmap {
        let path = std::path::Path::new("target/selftest-export.png");
        match export::encode_png(&pixmap).map(|png| std::fs::write(path, png)) {
            Ok(Ok(())) => log::info!("selftest: wrote {}", path.display()),
            other => log::error!("selftest: export failed: {other:?}"),
        }
    }
    hold(cx).await;
    with(session, cx, |s, cx| s.close(cx));
}

/// Checks corner-to-corner selection, then shows the bars and options panel around the
/// selection given by `CRABSHOT_SELFTEST_RECT=x0,y0,x1,y1` (monitor-relative).
async fn ui(session: &Entity<Session>, cx: &AsyncApp) {
    let monitor = first_monitor(session, cx);
    let at = |x: f32, y: f32| monitor.origin + Point::new(x, y);
    let (w, h) = (monitor.size.width, monitor.size.height);
    drag(session, cx, at(0.0, 0.0), at(w - 1.0, h - 1.0));
    let size = cx.update(|cx| session.read(cx).selection().map(|r| r.size));
    log::info!("selftest: corner-to-corner drag on a {w}×{h} monitor selected {size:?}");

    with(session, cx, |s, cx| {
        s.reselect(cx);
        s.pointer_down(at(300.0, 200.0), 1, false, cx);
        s.pointer_move(at(800.0, 350.0), true, cx);
        s.pointer_up(cx);
    });
    let size = cx.update(|cx| session.read(cx).selection().map(|r| r.size));
    log::info!("selftest: shift-drag 501×151 selected {size:?}");

    let rect: Vec<f32> = std::env::var("CRABSHOT_SELFTEST_RECT")
        .ok()
        .map(|v| v.split(',').filter_map(|n| n.trim().parse().ok()).collect())
        .filter(|v: &Vec<f32>| v.len() == 4)
        .unwrap_or_else(|| vec![400.0, 250.0, 1100.0, 700.0]);
    with(session, cx, |s, cx| s.reselect(cx));
    drag(session, cx, at(rect[0], rect[1]), at(rect[2], rect[3]));
    with(session, cx, |s, cx| {
        s.set_tool(Tool::Line, cx);
        // Choosing the active tool again reveals its options.
        if std::env::var("CRABSHOT_SELFTEST_HIDE_OPTIONS").is_err() {
            s.set_tool(Tool::Line, cx);
        }
    });
    let layout = cx.update(|cx| {
        let s = session.read(cx);
        s.toolbar_layout()
            .map(|l| (s.selection(), l.tools, l.actions, l.options.map(|o| o.1)))
    });
    log::info!("selftest: (selection, tools, actions, options) = {layout:?}");
    hold(cx).await;
    with(session, cx, |s, cx| s.close(cx));
}

/// Exercises separate stroke/fill colours, the picker's text field and translucency, then
/// leaves the picker open so the panel can be inspected.
async fn colors(session: &Entity<Session>, cx: &AsyncApp) {
    use crabshot_core::document::Color;
    use crabshot_ui::{ColorSlot, Control, Toggle};

    let monitor = first_monitor(session, cx);
    let at = |x: f32, y: f32| monitor.origin + Point::new(x, y);
    drag(session, cx, at(400.0, 250.0), at(1100.0, 700.0));

    with(session, cx, |s, cx| {
        s.options_visible = true;
        s.set_tool(Tool::Rect, cx);
        s.update_settings(cx, |st| st.set_toggle(Toggle::Fill, true));
        s.toggle_color_input(ColorSlot::Fill, cx);
        for _ in 0..12 {
            s.backspace(cx);
        }
        s.type_text("#3b82f6", cx);
        s.escape(cx);
        s.set_alpha(ColorSlot::Fill, 0x80, cx);
        s.set_color(ColorSlot::Primary, Color::rgb(0x22c55e), cx);
    });
    drag(session, cx, at(450.0, 300.0), at(700.0, 450.0));

    with(session, cx, |s, cx| {
        s.set_tool(Tool::Line, cx);
        s.set_color(ColorSlot::Primary, Color::rgb(0xef4444), cx);
        s.set_alpha(ColorSlot::Primary, 0x80, cx);
        s.update_settings(cx, |st| st.arrow_start = true);
    });
    drag(session, cx, at(480.0, 520.0), at(800.0, 620.0));
    with(session, cx, |s, cx| {
        s.update_settings(cx, |st| st.arrow_start = false)
    });

    with(session, cx, |s, cx| {
        s.set_tool(Tool::Text, cx);
        s.set_alpha(ColorSlot::Primary, 0xff, cx);
        s.set_color(ColorSlot::Primary, Color::rgb(0xfafaf9), cx);
        s.pick_color(
            ColorSlot::Background,
            Some(Toggle::TextBackground),
            Color::rgb(0x0c0a09).with_alpha(0xb3),
            cx,
        );
        s.pointer_down(at(760.0, 330.0), 1, false, cx);
        s.pointer_up(cx);
        s.type_text("Label on 70% black", cx);
        s.finish_text(cx);
    });

    let pixmap = cx.update(|cx| session.update(cx, |s, cx| s.export(cx)));
    if let Some(pixmap) = pixmap {
        let path = std::path::Path::new("target/selftest-export.png");
        match export::encode_png(&pixmap).map(|png| std::fs::write(path, png)) {
            Ok(Ok(())) => log::info!("selftest: wrote {}", path.display()),
            other => log::error!("selftest: export failed: {other:?}"),
        }
    }

    with(session, cx, |s, cx| {
        s.set_tool(Tool::Rect, cx);
        s.toggle_color_input(ColorSlot::Fill, cx);

        // Drive the picker through the same entry points as real drags.
        let slot = ColorSlot::Fill;
        let wheel = Rect::new(0.0, 0.0, 82.0, 82.0);
        let angle = 120f32.to_radians();
        let green = wheel.center() + Point::new(angle.cos(), angle.sin()).scale(41.0);
        s.begin_control_drag(Control::Wheel(slot), wheel, green, cx);
        s.pointer_up(cx);
        let after_wheel = s.settings.color(slot).to_hex();
        let track = Rect::new(0.0, 0.0, 112.0, 16.0);
        s.begin_control_drag(Control::Brightness(slot), track, Point::new(56.0, 8.0), cx);
        s.pointer_up(cx);
        let after_brightness = s.settings.color(slot).to_hex();
        s.begin_control_drag(Control::Opacity(slot), track, Point::new(31.0, 8.0), cx);
        s.pointer_up(cx);
        log::info!(
            "selftest: wheel at 120° → {after_wheel}; brightness 50% → {after_brightness}; \
             opacity 25% → alpha {}",
            s.settings.color(slot).a
        );
    });

    let tool = match std::env::var("CRABSHOT_SELFTEST_TOOL").as_deref() {
        Ok("ellipse") => Tool::Ellipse,
        Ok("line") => Tool::Line,
        Ok("text") => Tool::Text,
        Ok("step") => Tool::Step,
        Ok("blur") => Tool::Blur,
        _ => Tool::Rect,
    };
    with(session, cx, |s, cx| {
        if tool != Tool::Rect {
            s.set_tool(tool, cx);
        }
        if std::env::var("CRABSHOT_SELFTEST_CLOSE_PICKER").is_ok() && s.color_input.is_some() {
            s.escape(cx);
        }
    });
    let layout = cx.update(|cx| {
        let s = session.read(cx);
        s.toolbar_layout()
            .map(|l| (l.tools.top(), l.options.map(|o| o.1)))
    });
    log::info!("selftest: (tools bar top, options panel) = {layout:?}");
    hold(cx).await;
    with(session, cx, |s, cx| s.close(cx));
}

async fn next_frame(window: AnyWindowHandle, cx: &AsyncApp) {
    let (tx, rx) = async_channel::bounded(1);
    cx.update(|cx| {
        window
            .update(cx, |_, window, _| {
                window.on_next_frame(move |_, _| {
                    tx.try_send(()).ok();
                })
            })
            .ok()
    });
    rx.recv().await.ok();
}

/// Drags from `from` to `to` in `steps` pointer moves, one per frame.
async fn timed_drag(
    label: &str,
    session: &Entity<Session>,
    window: AnyWindowHandle,
    cx: &AsyncApp,
    from: Point,
    to: Point,
    steps: usize,
) {
    with(session, cx, |s, cx| s.pointer_down(from, 1, false, cx));
    next_frame(window, cx).await;
    let mut intervals = Vec::with_capacity(steps);
    for i in 1..=steps {
        let t = i as f32 / steps as f32;
        let p = from + (to - from).scale(t);
        let started = Instant::now();
        with(session, cx, |s, cx| s.pointer_move(p, false, cx));
        next_frame(window, cx).await;
        intervals.push(started.elapsed().as_secs_f64() * 1000.0);
    }
    let released = Instant::now();
    with(session, cx, |s, cx| s.pointer_up(cx));
    next_frame(window, cx).await;
    let release_ms = released.elapsed().as_secs_f64() * 1000.0;

    intervals.sort_by(f64::total_cmp);
    let mean = intervals.iter().sum::<f64>() / intervals.len() as f64;
    let p95 = intervals[(intervals.len() * 95 / 100).min(intervals.len() - 1)];
    log::info!(
        "bench {label:<34} mean {mean:5.2} ms  p95 {p95:5.2} ms  max {:5.2} ms  release {release_ms:5.2} ms",
        intervals.last().copied().unwrap_or(0.0),
    );
}

async fn bench(session: &Entity<Session>, window: AnyWindowHandle, cx: &AsyncApp) {
    let monitor = first_monitor(session, cx);
    let at = |x: f32, y: f32| monitor.origin + Point::new(x, y);
    let (w, h) = (monitor.size.width, monitor.size.height);
    with(session, cx, |s, cx| {
        s.pointer_down(monitor.center(), 2, true, cx)
    });
    next_frame(window, cx).await;

    with(session, cx, |s, cx| s.set_tool(Tool::Line, cx));
    for i in 0..12 {
        let y = 60.0 + i as f32 * 20.0;
        drag(session, cx, at(60.0, y), at(w - 60.0, h - 300.0 + y));
    }

    with(session, cx, |s, cx| s.set_tool(Tool::Rect, cx));
    timed_drag(
        "rectangle across the monitor",
        session,
        window,
        cx,
        at(40.0, 40.0),
        at(w - 40.0, h - 40.0),
        120,
    )
    .await;

    with(session, cx, |s, cx| s.set_tool(Tool::Ellipse, cx));
    timed_drag(
        "ellipse across the monitor",
        session,
        window,
        cx,
        at(50.0, 50.0),
        at(w - 50.0, h - 50.0),
        120,
    )
    .await;

    with(session, cx, |s, cx| s.set_tool(Tool::Blur, cx));
    timed_drag(
        "blur growing to 600×400",
        session,
        window,
        cx,
        at(300.0, 300.0),
        at(900.0, 700.0),
        120,
    )
    .await;
    timed_drag(
        "blur growing to full monitor",
        session,
        window,
        cx,
        at(20.0, 20.0),
        at(w - 20.0, h - 20.0),
        120,
    )
    .await;

    with(session, cx, |s, cx| s.set_tool(Tool::Obfuscate, cx));
    timed_drag(
        "obfuscate growing to full monitor",
        session,
        window,
        cx,
        at(30.0, 30.0),
        at(w - 30.0, h - 30.0),
        120,
    )
    .await;

    log::info!("bench done");
    with(session, cx, |s, cx| s.close(cx));
}
