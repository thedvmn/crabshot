use std::{path::PathBuf, rc::Rc};

use anyhow::{Context as _, Result};
use gpui::{
    AnyElement, AnyWindowHandle, App, AppContext as _, Bounds, Context, CursorStyle, Div,
    ElementId, Entity, EventEmitter, FocusHandle, FontWeight, InteractiveElement as _, IntoElement,
    KeyDownEvent, MouseButton, OperatingSystem, ParentElement as _, PathPromptOptions, Render,
    SharedString, Stateful, StatefulInteractiveElement as _, Styled as _, Window,
    WindowBackgroundAppearance, WindowBounds, WindowControlArea, WindowDecorations, WindowOptions,
    div, img, prelude::FluentBuilder as _, px, size, svg,
};

use crate::{
    UiFont,
    assets::APP_ICON_SIZES,
    config::{Config, SHORTCUTS, Shortcut, ThemeChoice, display_key},
    theme,
};

/// Windows draws the window's shadow, border and rounded corners itself, and can't make a
/// margin around the frame truly transparent, so there the frame fills the window.
const NATIVE_FRAME: bool = cfg!(windows);
/// Transparent margin around the frame, where its shadow is drawn.
const SHADOW: f32 = if NATIVE_FRAME { 0.0 } else { 12.0 };
/// The frame's own border, top and bottom (or left and right).
const FRAME_BORDERS: f32 = if NATIVE_FRAME { 0.0 } else { 2.0 };
const WIDTH: f32 = 400.0;
const TITLE_BAR: f32 = 26.0;
const PAD: f32 = 8.0;
const ROW: f32 = 22.0;
const ROW_GAP: f32 = 5.0;
/// The header's three text lines, and the icon beside them, which is exactly as tall.
const TITLE_LINE: f32 = 24.0;
const DETAIL_LINE: f32 = 18.0;
const LINE_GAP: f32 = 2.0;
const HEADER: f32 = TITLE_LINE + 2.0 * DETAIL_LINE + 2.0 * LINE_GAP;
const DIVIDER_MARGIN: f32 = 2.0;
const LABEL_WIDTH: f32 = 76.0;
const COLUMN_GAP: f32 = 12.0;
const KEY_WIDTH: f32 = 92.0;
/// Shortcuts before this index go in the left column (actions), the rest in the right (tools).
const LEFT_COLUMN: usize = 5;
const SETTING_ROWS: usize = 3;

fn frame_height() -> f32 {
    let shortcut_rows = LEFT_COLUMN.max(SHORTCUTS.len() - LEFT_COLUMN) as f32;
    // Column: header, divider, three settings, shortcuts heading, shortcut grid.
    let column = HEADER
        + 1.0
        + 2.0 * DIVIDER_MARGIN
        + (SETTING_ROWS as f32 + 1.0) * ROW
        + shortcut_rows * ROW
        + (shortcut_rows - 1.0) * ROW_GAP
        + 6.0 * ROW_GAP;
    TITLE_BAR + 1.0 + PAD * 2.0 + column + FRAME_BORDERS
}

#[derive(Clone, Copy, Debug)]
pub struct AppInfo {
    pub version: &'static str,
    pub build: &'static str,
    pub commit: Option<&'static str>,
}

/// The system-wide capture shortcut. On Wayland the desktop owns it: apps can't set it, and
/// "Change…" opens the desktop's editor. On Windows the app registers it (`editable`), so
/// the page records the new key itself, like the overlay shortcuts.
#[derive(Clone, Debug, Default)]
pub struct GlobalHotkey {
    pub trigger: Option<String>,
    pub error: Option<String>,
    pub editable: bool,
}

/// The `recording` id of the global capture shortcut.
const CAPTURE_KEY: &str = "capture-global";

pub enum SettingsEvent {
    Changed(Config),
    /// Open the desktop's editor for the global shortcut.
    ConfigureGlobalHotkey,
}

pub struct SettingsView {
    config: Config,
    info: AppInfo,
    default_save_dir: PathBuf,
    hotkey: Rc<dyn Fn() -> GlobalHotkey>,
    /// The shortcut waiting for its new key. Change it with `set_recording`.
    recording: Option<&'static str>,
    /// Listens for Print Screen and Pause while the capture shortcut is recorded.
    #[cfg(windows)]
    key_hook: Option<gpui::Task<()>>,
    focus: FocusHandle,
    font: SharedString,
}

impl EventEmitter<SettingsEvent> for SettingsView {}

/// Opens the settings window: a small fixed-size window that draws its own frame, title
/// bar and close button instead of the desktop's.
pub fn open_settings(
    cx: &mut App,
    config: Config,
    info: AppInfo,
    default_save_dir: PathBuf,
    hotkey: Rc<dyn Fn() -> GlobalHotkey>,
) -> Result<(AnyWindowHandle, Entity<SettingsView>)> {
    let font = cx.global::<UiFont>().0.clone();
    let window_size = size(px(WIDTH + 2.0 * SHADOW), px(frame_height() + 2.0 * SHADOW));
    let options = WindowOptions {
        titlebar: None,
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            window_size,
            cx,
        ))),
        window_min_size: Some(window_size),
        is_resizable: false,
        is_minimizable: false,
        app_id: Some("dev.crabshot.Crabshot".into()),
        window_background: if NATIVE_FRAME {
            WindowBackgroundAppearance::Opaque
        } else {
            WindowBackgroundAppearance::Transparent
        },
        window_decorations: Some(WindowDecorations::Client),
        ..Default::default()
    };
    let mut entity = None;
    let handle = cx.open_window(options, |window, cx| {
        let view = cx.new(|cx| {
            let focus = cx.focus_handle();
            window.focus(&focus, cx);
            SettingsView {
                config,
                info,
                default_save_dir,
                hotkey,
                recording: None,
                #[cfg(windows)]
                key_hook: None,
                focus,
                font,
            }
        });
        entity = Some(view.clone());
        view
    })?;
    Ok((
        handle.into(),
        entity.context("settings view was not created")?,
    ))
}

impl SettingsView {
    fn changed(&mut self, cx: &mut Context<Self>) {
        cx.emit(SettingsEvent::Changed(self.config.clone()));
        cx.notify();
    }

    fn choose_save_dir(&mut self, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Select folder".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(mut paths))) = chosen.await
                && let Some(path) = paths.pop()
            {
                this.update(cx, |this, cx| {
                    this.config.save_dir = Some(path);
                    this.changed(cx);
                })
                .ok();
            }
        })
        .detach();
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        let plain_escape = keystroke.key == "escape" && !keystroke.modifiers.modified();
        match self.recording {
            Some(id) => {
                if !plain_escape {
                    self.record(id, &keystroke.unparse(OperatingSystem::Linux), cx);
                }
                self.set_recording(None, window, cx);
            }
            None if plain_escape => window.remove_window(),
            None => return,
        }
        cx.stop_propagation();
    }

    fn record(&mut self, id: &'static str, key: &str, cx: &mut Context<Self>) {
        if id == CAPTURE_KEY {
            self.config.set_capture_key(key);
        } else {
            self.config.set_key(id, key);
        }
        self.changed(cx);
    }

    #[cfg_attr(not(windows), allow(unused_variables))]
    fn set_recording(
        &mut self,
        id: Option<&'static str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.recording = id;
        #[cfg(windows)]
        self.hook_unnamed_keys(window, cx);
        cx.notify();
    }

    /// The capture shortcut can be Print Screen or Pause, which GPUI never reports on
    /// Windows, so a keyboard hook listens for them while it is recorded. The overlay
    /// shortcuts don't need it: GPUI handles every key in the overlay.
    #[cfg(windows)]
    fn hook_unnamed_keys(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.recording != Some(CAPTURE_KEY) {
            self.key_hook = None;
            return;
        }
        if self.key_hook.is_some() {
            return;
        }
        let Some((hook, keys)) =
            crate::win32::hwnd(window).and_then(crate::win32::hook_unnamed_keys)
        else {
            return;
        };
        self.key_hook = Some(cx.spawn(async move |this, cx| {
            let _hook = hook;
            if let Ok(key) = keys.recv().await {
                this.update(cx, |this, cx| {
                    this.record(CAPTURE_KEY, &key, cx);
                    this.recording = None;
                    // Drops this task, and with it the hook, once it yields.
                    this.key_hook = None;
                    cx.notify();
                })
                .ok();
            }
        }));
    }

    fn shortcut_row(&self, shortcut: &Shortcut, cx: &mut Context<Self>) -> AnyElement {
        let id = shortcut.id;
        let recording = self.recording == Some(id);
        let label = if recording {
            "Press a key…".to_owned()
        } else {
            display_key(self.config.key(id))
        };
        div()
            .h(px(ROW))
            .flex()
            .items_center()
            .justify_between()
            .child(shortcut.label)
            .child(
                button(id, label, recording)
                    .w(px(KEY_WIDTH))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let id = (this.recording != Some(id)).then_some(id);
                        this.set_recording(id, window, cx);
                        window.focus(&this.focus, cx);
                    })),
            )
            .into_any_element()
    }
}

/// Same look as the buttons in the tool options panel.
fn button(id: impl Into<ElementId>, label: impl Into<SharedString>, active: bool) -> Stateful<Div> {
    div()
        .id(id)
        .flex_none()
        .h(px(ROW))
        .px(px(8.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded_md()
        .cursor(CursorStyle::PointingHand)
        .when(active, |d| {
            d.bg(theme::accent())
                .text_color(theme::accent_fg())
                .hover(|s| s.bg(theme::accent_hover()))
        })
        .when(!active, |d| {
            d.bg(theme::surface_raised())
                .hover(|s| s.bg(theme::surface_hover()))
        })
        .child(label.into())
}

fn setting(label: &'static str, control: impl IntoElement) -> Div {
    div()
        .h(px(ROW))
        .flex()
        .items_center()
        .gap(px(6.0))
        .child(
            div()
                .flex_none()
                .w(px(LABEL_WIDTH))
                .text_color(theme::text_muted())
                .child(label),
        )
        .child(control)
}

/// Text that fills the remaining width and loses its start if too long, like a path.
fn value(text: impl Into<SharedString>) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .overflow_hidden()
        .whitespace_nowrap()
        .text_ellipsis_start()
        .child(text.into())
}

fn shorten_home(path: &std::path::Path) -> String {
    let text = path.display().to_string();
    match std::env::var("HOME") {
        Ok(home) if !home.is_empty() && text.starts_with(&home) => {
            format!("~{}", &text[home.len()..])
        }
        _ => text,
    }
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        window.set_client_inset(px(SHADOW));

        let title_bar = div()
            .flex_none()
            .h(px(TITLE_BAR))
            .pl(px(PAD + 2.0))
            .pr(px(3.0))
            .flex()
            .items_center()
            .justify_between()
            .border_b_1()
            .border_color(theme::border())
            // Wayland and X11 move the window from a press; Windows moves it when the
            // area hit-tests as a caption, and does nothing for `start_window_move`.
            .window_control_area(WindowControlArea::Drag)
            .on_mouse_down(MouseButton::Left, |_, window, _| window.start_window_move())
            .child(
                div()
                    .font_weight(FontWeight::MEDIUM)
                    .child("Crabshot Settings"),
            )
            .child(
                div()
                    .id("close-settings")
                    .size(px(20.0))
                    .rounded_md()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor(CursorStyle::PointingHand)
                    .hover(|s| s.bg(theme::surface_hover()))
                    .child(
                        svg()
                            .path("icons/x.svg")
                            .size(px(13.0))
                            .text_color(theme::text()),
                    )
                    // Keep a press on the button from starting a window drag.
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(|_, window, _| window.remove_window()),
            );

        let theme_choice = self.config.theme;
        let themes = div().flex_1().flex().gap(px(3.0)).children(
            [
                ("Dark", ThemeChoice::Dark),
                ("Light", ThemeChoice::Light),
                ("System", ThemeChoice::System),
            ]
            .map(|(label, choice)| {
                button(label, label, theme_choice == choice)
                    .flex_1()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.config.theme = choice;
                        this.changed(cx);
                    }))
            }),
        );

        let save_dir = self
            .config
            .save_dir
            .clone()
            .unwrap_or_else(|| self.default_save_dir.clone());
        let saving = div()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(4.0))
            .child(value(shorten_home(&save_dir)))
            .when(self.config.save_dir.is_some(), |d| {
                d.child(button("reset-dir", "Reset", false).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.config.save_dir = None;
                        this.changed(cx);
                    },
                )))
            })
            .child(
                button("choose-dir", "Choose…", false)
                    .on_click(cx.listener(|this, _, _, cx| this.choose_save_dir(cx))),
            );

        let hotkey = (self.hotkey)();
        let recording_capture = self.recording == Some(CAPTURE_KEY);
        let capture = div()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(4.0))
            .child(value(match (&hotkey.error, &hotkey.trigger) {
                _ if recording_capture => "Press a key…".to_owned(),
                (Some(error), _) if hotkey.editable => error.clone(),
                (Some(_), _) => "Unavailable: bind “crabshot capture” in your desktop".to_owned(),
                (None, Some(trigger)) => trigger.clone(),
                (None, None) => "Not set".to_owned(),
            }))
            .when(hotkey.error.is_none() || hotkey.editable, |d| {
                let editable = hotkey.editable;
                d.child(
                    button("configure-global", "Change…", recording_capture).on_click(cx.listener(
                        move |this, _, window, cx| {
                            if editable {
                                let id = (!recording_capture).then_some(CAPTURE_KEY);
                                this.set_recording(id, window, cx);
                                window.focus(&this.focus, cx);
                            } else {
                                cx.emit(SettingsEvent::ConfigureGlobalHotkey);
                            }
                        },
                    )),
                )
            });

        let shortcuts_header = div()
            .h(px(ROW))
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .text_color(theme::text_muted())
                    .child("Overlay shortcuts — click one, then press a key"),
            )
            .when(!self.config.keys.is_empty(), |d| {
                d.child(button("reset-keys", "Reset", false).on_click(cx.listener(
                    |this, _, window, cx| {
                        this.set_recording(None, window, cx);
                        this.config.reset_keys();
                        this.changed(cx);
                    },
                )))
            });

        let (actions, tools) = SHORTCUTS.split_at(LEFT_COLUMN);
        let column = |shortcuts: &[Shortcut], cx: &mut Context<Self>| {
            div().flex_1().flex().flex_col().gap(px(ROW_GAP)).children(
                shortcuts
                    .iter()
                    .map(|s| self.shortcut_row(s, cx))
                    .collect::<Vec<_>>(),
            )
        };
        let shortcuts = div()
            .flex()
            .items_start()
            .gap(px(COLUMN_GAP))
            .child(column(actions, cx))
            .child(column(tools, cx));

        let build = match self.info.commit {
            Some(commit) => format!("Build {} ({commit})", self.info.build),
            None => format!("Build {}", self.info.build),
        };
        let line = |height: f32| div().h(px(height)).flex().items_center();
        let wanted = (HEADER * window.scale_factor()).round() as u32;
        let size = APP_ICON_SIZES
            .into_iter()
            .find(|&s| s >= wanted)
            .unwrap_or(APP_ICON_SIZES[APP_ICON_SIZES.len() - 1]);
        let icon = format!("app/icon-{size}.png");
        let header = div()
            .flex_none()
            .h(px(HEADER))
            .flex()
            .items_center()
            .gap(px(12.0))
            .child(img(icon).flex_none().size(px(HEADER)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(LINE_GAP))
                    .child(
                        line(TITLE_LINE)
                            .text_base()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Crabshot"),
                    )
                    .child(line(DETAIL_LINE).child(format!("Version {}", self.info.version)))
                    .child(
                        line(DETAIL_LINE)
                            .text_color(theme::text_muted())
                            .child(build),
                    ),
            );

        let mut surface = theme::surface();
        if NATIVE_FRAME {
            // Nothing shows through an opaque window, except a light backing on Windows.
            surface.a = 1.0;
        }
        let frame = div()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(surface)
            .when(!NATIVE_FRAME, |d| {
                d.rounded_lg()
                    .border_1()
                    .border_color(theme::border())
                    .shadow_md()
            })
            .child(title_bar)
            .child(
                div()
                    .flex_1()
                    .p(px(PAD))
                    .flex()
                    .flex_col()
                    .gap(px(ROW_GAP))
                    .child(header)
                    .child(
                        div()
                            .flex_none()
                            .my(px(DIVIDER_MARGIN))
                            .h(px(1.0))
                            .bg(theme::border()),
                    )
                    .child(setting("Theme", themes))
                    .child(setting("Save to", saving))
                    .child(setting("Capture key", capture))
                    .child(shortcuts_header)
                    .child(shortcuts),
            );

        div()
            .id("crabshot-settings")
            .size_full()
            .p(px(SHADOW))
            .text_color(theme::text())
            .font_family(self.font.clone())
            .text_xs()
            .track_focus(&self.focus)
            .key_context("CrabshotSettings")
            .on_key_down(cx.listener(|this, event, window, cx| this.key_down(event, window, cx)))
            .child(frame)
    }
}
