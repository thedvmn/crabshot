//! The global capture shortcut via `RegisterHotKey`. Unlike on Wayland the app picks the
//! key, which the settings page records and stores as `capture_key`.

use std::sync::{Arc, Mutex};

use async_channel::Sender;
use crabshot_ui::{Config, GlobalHotkey, display_key};
use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    UI::{
        Input::KeyboardAndMouse::{
            HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN,
            RegisterHotKey, UnregisterHotKey, VkKeyScanW,
        },
        WindowsAndMessaging::{PostMessageW, WM_APP, WM_HOTKEY},
    },
};

use super::window::{self, WindowId};
use crate::{Command, accelerator::Accelerator};

const HOTKEY_ID: i32 = 1;
/// Re-register with the key in `Shared::key`.
const REBIND: u32 = WM_APP + 1;

struct Shared {
    key: String,
    status: GlobalHotkey,
}

pub struct Hotkey {
    shared: Arc<Mutex<Shared>>,
    window: Option<WindowId>,
}

impl Hotkey {
    pub fn spawn(commands: Sender<Command>, config: &Config) -> Self {
        let shared = Arc::new(Mutex::new(Shared {
            key: config.capture_key().to_owned(),
            status: GlobalHotkey {
                editable: true,
                ..Default::default()
            },
        }));
        let state = shared.clone();
        let window = window::spawn(
            "crabshot-hotkey",
            "dev.crabshot.Crabshot.Hotkey",
            move |hwnd| {
                register(hwnd, &state);
                Ok(Box::new(
                    move |hwnd, msg, wparam: WPARAM, _: LPARAM| match msg {
                        WM_HOTKEY if wparam.0 == HOTKEY_ID as usize => {
                            commands
                                .send_blocking(Command::Capture { delay: None })
                                .ok();
                            Some(LRESULT(0))
                        }
                        REBIND => {
                            unsafe { UnregisterHotKey(Some(hwnd), HOTKEY_ID) }.ok();
                            register(hwnd, &state);
                            commands.send_blocking(Command::HotkeyChanged).ok();
                            Some(LRESULT(0))
                        }
                        _ => None,
                    },
                ))
            },
        );
        let window = window
            .inspect_err(|err| {
                log::warn!("global shortcut unavailable: {err:#}");
                shared.lock().unwrap().status.error =
                    Some("Global shortcuts aren't available.".into());
            })
            .ok();
        Self { shared, window }
    }

    pub fn status(&self) -> GlobalHotkey {
        self.shared.lock().unwrap().status.clone()
    }

    /// The settings page records the key itself here, so there is no editor to open.
    pub fn configure(&self) {}

    pub fn rebind(&self, key: &str) {
        self.shared.lock().unwrap().key = key.to_owned();
        if let Some(window) = self.window {
            unsafe { PostMessageW(Some(window.hwnd()), REBIND, WPARAM(0), LPARAM(0)) }.ok();
        }
    }
}

fn register(hwnd: HWND, shared: &Mutex<Shared>) {
    let key = shared.lock().unwrap().key.clone();
    let shown = display_key(&key);
    let result = registration(&key)
        .ok_or_else(|| format!("{shown} can't be a global shortcut"))
        .and_then(|(modifiers, vk)| {
            unsafe { RegisterHotKey(Some(hwnd), HOTKEY_ID, modifiers, vk) }
                .map_err(|_| format!("{shown} is taken by another app"))
        });
    let mut shared = shared.lock().unwrap();
    shared.status.trigger = Some(shown);
    shared.status.error = result
        .err()
        .inspect(|err| log::warn!("global shortcut: {err}"));
    if shared.status.error.is_none() {
        log::info!("global shortcut: {key}");
    }
}

fn registration(key: &str) -> Option<(HOT_KEY_MODIFIERS, u32)> {
    let accelerator = Accelerator::parse(key)?;
    let vk = accelerator.fixed_virtual_key().map(u32::from).or_else(|| {
        let mut chars = accelerator.key.chars();
        let (Some(c), None) = (chars.next(), chars.next()) else {
            return None;
        };
        let mut units = [0u16; 2];
        let [unit] = c.encode_utf16(&mut units) else {
            return None;
        };
        // Low byte: the key that types `c` on the current layout; -1 if none does.
        let scan = unsafe { VkKeyScanW(*unit) };
        (scan != -1).then_some((scan & 0xff) as u32)
    })?;
    let mut modifiers = MOD_NOREPEAT;
    for (on, flag) in [
        (accelerator.ctrl, MOD_CONTROL),
        (accelerator.alt, MOD_ALT),
        (accelerator.shift, MOD_SHIFT),
        (accelerator.super_key, MOD_WIN),
    ] {
        if on {
            modifiers |= flag;
        }
    }
    Some((modifiers, vk))
}
