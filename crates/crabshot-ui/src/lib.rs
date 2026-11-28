mod assets;
mod config;
mod overlay;
mod paint;
mod picker;
mod session;
mod settings;
mod theme;
mod toolbar;
mod tools;
#[cfg(windows)]
mod win32;

use std::{cell::RefCell, rc::Rc, time::Instant};

use anyhow::{Context as _, Result};
use crabshot_capture::CaptureSet;
use crabshot_core::render::Renderer;
use gpui::{
    Action, AnyWindowHandle, App, AppContext as _, Bounds, Entity, Global, KeyBinding,
    KeyBindingContextPredicate, PlatformDisplay, SharedString, WindowAppearance,
    WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions,
};
#[cfg(target_os = "linux")]
use gpui::{
    layer_shell::{Anchor, KeyboardInteractivity, Layer, LayerShellOptions},
    point, px, size,
};
use uuid::Uuid;

pub use assets::Assets;
pub use config::{Config, DEFAULT_CAPTURE_KEY, SHORTCUTS, Shortcut, ThemeChoice, display_key};
pub use session::{Control, Session, SessionEvent};
pub use settings::{AppInfo, GlobalHotkey, SettingsEvent, SettingsView, open_settings};
pub use theme::set_screen_dim;
pub use tools::{ColorSlot, HIGHLIGHT_COLORS, Toggle, Tool, ToolSettings};

use overlay::OverlayView;
use session::SharedRenderer;

pub mod actions {
    gpui::actions!(
        crabshot,
        [
            CopyImage,
            SaveImage,
            Upload,
            Undo,
            Redo,
            DeleteSelected,
            Cancel,
            Reselect,
            TextBackspace,
            TextNewline,
            Paste,
            ToolRect,
            ToolEllipse,
            ToolLine,
            ToolPen,
            ToolHighlighter,
            ToolText,
            ToolBlur,
            ToolObfuscate,
            ToolStep,
        ]
    );
}

pub(crate) struct UiFont(pub(crate) SharedString);

impl Global for UiFont {}

/// Loads fonts and applies `config`. Call once at startup.
pub fn init(cx: &mut App, config: &Config) {
    let renderer = Renderer::new();
    let font = renderer.sans_family();
    log::info!("UI and annotation font: {font}");
    cx.set_global(UiFont(font.into()));
    cx.set_global(SharedRenderer(Rc::new(RefCell::new(renderer))));
    apply_config(cx, config);
}

/// Makes `config`'s theme and shortcuts take effect in every window.
pub fn apply_config(cx: &mut App, config: &Config) {
    theme::set_light(match config.theme {
        ThemeChoice::Dark => false,
        ThemeChoice::Light => true,
        ThemeChoice::System => matches!(
            cx.window_appearance(),
            WindowAppearance::Light | WindowAppearance::VibrantLight
        ),
    });
    bind_keys(cx, config);
    cx.refresh_windows();
}

fn bind_keys(cx: &mut App, config: &Config) {
    use actions::*;

    // Every overlay state carries "Crabshot", plus one of these for what has keyboard focus.
    let (any, overlay, text, input) = (
        Some("Crabshot"),
        Some("CrabshotOverlay"),
        Some("CrabshotText"),
        Some("CrabshotInput"),
    );
    cx.clear_key_bindings();
    cx.bind_keys([
        KeyBinding::new("escape", Cancel, any),
        KeyBinding::new("ctrl-u", Upload, any),
        KeyBinding::new("enter", CopyImage, overlay),
        KeyBinding::new("backspace", DeleteSelected, overlay),
        KeyBinding::new("enter", Cancel, text),
        KeyBinding::new("shift-enter", TextNewline, text),
        KeyBinding::new("backspace", TextBackspace, text),
        KeyBinding::new("ctrl-v", Paste, text),
        KeyBinding::new("enter", Cancel, input),
        KeyBinding::new("backspace", TextBackspace, input),
        KeyBinding::new("ctrl-v", Paste, input),
    ]);

    // Bound after the fixed ones, so a user's choice wins if the two collide.
    for shortcut in SHORTCUTS {
        let (action, context): (Box<dyn Action>, _) = match shortcut.id {
            "copy" => (Box::new(CopyImage), any),
            "save" => (Box::new(SaveImage), any),
            "undo" => (Box::new(Undo), any),
            "redo" => (Box::new(Redo), any),
            "delete" => (Box::new(DeleteSelected), overlay),
            "tool-rect" => (Box::new(ToolRect), overlay),
            "tool-ellipse" => (Box::new(ToolEllipse), overlay),
            "tool-line" => (Box::new(ToolLine), overlay),
            "tool-pen" => (Box::new(ToolPen), overlay),
            "tool-highlighter" => (Box::new(ToolHighlighter), overlay),
            "tool-text" => (Box::new(ToolText), overlay),
            "tool-blur" => (Box::new(ToolBlur), overlay),
            "tool-obfuscate" => (Box::new(ToolObfuscate), overlay),
            "tool-step" => (Box::new(ToolStep), overlay),
            other => unreachable!("shortcut {other:?} has no action"),
        };
        let predicate = context
            .and_then(|c| KeyBindingContextPredicate::parse(c).ok())
            .map(Rc::new);
        let bind = |key: &str, action: Box<dyn Action>, cx: &App| {
            KeyBinding::load(key, action, predicate.clone(), false, None, cx)
        };
        let key = config.key(shortcut.id);
        if key.is_empty() {
            continue;
        }
        let binding = bind(key, action.boxed_clone(), cx).or_else(|err| {
            log::warn!(
                "ignoring invalid key {key:?} for {}: {err}; using {}",
                shortcut.id,
                shortcut.default
            );
            bind(shortcut.default, action, cx)
        });
        if let Ok(binding) = binding {
            cx.bind_keys([binding]);
        }
    }
}

/// The UUID GPUI gives the display that `capture` calls `name`.
fn display_uuid(name: &str) -> Uuid {
    // Wayland: the connector name. Windows: the GDI device name as the UTF-16 array of
    // `MONITORINFOEXW::szDevice`, zero-padded to its 32 units, in big-endian bytes.
    #[cfg(windows)]
    let bytes: Vec<u8> = name
        .encode_utf16()
        .chain(std::iter::repeat(0))
        .take(32)
        .flat_map(u16::to_be_bytes)
        .collect();
    #[cfg(not(windows))]
    let bytes = name.as_bytes().to_vec();
    Uuid::new_v5(&Uuid::NAMESPACE_DNS, &bytes)
}

/// A borderless window over all of `display`: a layer-shell surface on Wayland, which
/// compositors place by output, and a topmost popup sized to the monitor on Windows.
fn overlay_placement(
    display: &dyn PlatformDisplay,
    logical: crabshot_core::geometry::Size,
) -> (Bounds<gpui::Pixels>, WindowKind) {
    #[cfg(target_os = "linux")]
    {
        let _ = display;
        (
            Bounds::new(
                point(px(0.0), px(0.0)),
                size(px(logical.width), px(logical.height)),
            ),
            WindowKind::LayerShell(LayerShellOptions {
                namespace: layer_namespace().into(),
                layer: Layer::Overlay,
                anchor: Anchor::all(),
                // Ignore other surfaces' exclusive zones so panels are covered too.
                exclusive_zone: Some(px(-1.0)),
                keyboard_interactivity: KeyboardInteractivity::Exclusive,
                ..Default::default()
            }),
        )
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = logical;
        (display.bounds(), WindowKind::PopUp)
    }
}

/// KWin gives layer surfaces a window type from their namespace, and its open/close
/// effects animate any type it doesn't recognise as a normal window. "critical-notification"
/// is recognised, sits above everything, and is not animated, so the overlay appears at
/// once. Other compositors match user rules (e.g. Hyprland's `layerrule = noanim, ...`)
/// against the namespace, so they get a recognisable one.
#[cfg(target_os = "linux")]
fn layer_namespace() -> &'static str {
    let kde = std::env::var("XDG_CURRENT_DESKTOP")
        .is_ok_and(|desktops| desktops.split(':').any(|d| d.eq_ignore_ascii_case("KDE")));
    if kde {
        "critical-notification"
    } else {
        "crabshot"
    }
}

pub struct Overlay {
    pub session: Entity<Session>,
    windows: Vec<AnyWindowHandle>,
}

impl Overlay {
    /// One overlay window per captured monitor, all sharing one [`Session`].
    /// `started` is when the capture was requested, for latency logging.
    pub fn open(cx: &mut App, capture: &CaptureSet, started: Instant) -> Result<Self> {
        let session = cx.new(|_| Session::new(capture));
        log::debug!("session ready after {:?}", started.elapsed());
        let font = cx.global::<UiFont>().0.clone();
        let displays = cx.displays();
        let mut windows = Vec::new();
        for (index, c) in capture.captures.iter().enumerate() {
            let name = &c.monitor.name;
            let uuid = display_uuid(name);
            let display = displays
                .iter()
                .find(|d| d.uuid().ok() == Some(uuid))
                .with_context(|| format!("no GPUI display for monitor {name}"))?;
            let display_id = display.id();
            let (bounds, kind) = overlay_placement(display.as_ref(), c.monitor.logical.size);
            let options = WindowOptions {
                titlebar: None,
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                display_id: Some(display_id),
                focus: true,
                show: true,
                app_id: Some("dev.crabshot.Crabshot".into()),
                window_background: WindowBackgroundAppearance::Opaque,
                // Only one overlay can be the active window; don't throttle the others.
                inactive_frame_interval: None,
                kind,
                // On Windows, a resizable borderless window gets a resize strip along its
                // top edge.
                is_resizable: false,
                is_movable: false,
                ..Default::default()
            };
            let session = session.clone();
            let font = font.clone();
            #[cfg(windows)]
            let mut hwnd = None;
            let handle = cx
                .open_window(options, |window, cx| {
                    #[cfg(windows)]
                    {
                        hwnd = win32::hwnd(window);
                    }
                    cx.new(|cx| OverlayView::new(session, index, font, started, window, cx))
                })
                .with_context(|| format!("opening overlay on {name}"))?;
            #[cfg(windows)]
            if let Some(hwnd) = hwnd {
                win32::cover_monitor(hwnd, cx);
            }
            log::debug!("opened overlay {index} for {name} on {display_id:?}");
            windows.push(handle.into());
        }
        Ok(Self { session, windows })
    }

    pub fn windows(&self) -> &[AnyWindowHandle] {
        &self.windows
    }

    pub fn close(self, cx: &mut App) {
        let images = self.session.update(cx, |s, _| s.all_images());
        for image in images {
            cx.drop_image(image, None);
        }
        for window in self.windows {
            window
                .update(cx, |_, window, _| window.remove_window())
                .ok();
        }
    }
}
