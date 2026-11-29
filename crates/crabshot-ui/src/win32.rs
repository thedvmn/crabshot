//! Windows fix-ups for what GPUI can't express or doesn't handle.

use std::cell::RefCell;

use async_channel::{Receiver, Sender};
use gpui::{App, Window};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow},
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Input::KeyboardAndMouse::{
            GetAsyncKeyState, VIRTUAL_KEY, VK_CONTROL, VK_LWIN, VK_MENU, VK_PAUSE, VK_RWIN,
            VK_SHIFT, VK_SNAPSHOT,
        },
        WindowsAndMessaging::{
            CallNextHookEx, GWL_STYLE, GetForegroundWindow, GetWindowLongPtrW, HC_ACTION, HHOOK,
            IsWindow, KBDLLHOOKSTRUCT, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOZORDER,
            SetWindowLongPtrW, SetWindowPos, SetWindowsHookExW, UnhookWindowsHookEx,
            WH_KEYBOARD_LL, WM_KEYDOWN, WM_SYSKEYDOWN, WS_CAPTION, WS_POPUP, WS_SYSMENU,
            WS_THICKFRAME,
        },
    },
};

/// The window's `HWND` as an integer, which, unlike `HWND`, can be kept in a `'static` task.
pub fn hwnd(window: &Window) -> Option<isize> {
    // `Window` has an inherent `window_handle` (GPUI's handle) that shadows the trait's.
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
        _ => None,
    }
}

/// Makes an overlay a frameless popup covering exactly its monitor.
///
/// GPUI creates `WindowKind::PopUp` windows with no style bits, which Windows treats as an
/// overlapped window and gives a caption and border. GPUI hides only the top of that frame,
/// then centres the frame on the requested bounds, so the client area ends up half a border
/// above the monitor's top edge (the capture looks shifted up), and the frame's sides spill
/// onto neighbouring monitors.
///
/// `SetWindowPos` sends `WM_MOVE` straight back to GPUI, whose handler updates the window, so
/// this runs as a task outside the current update, as GPUI's own `resize` does.
pub fn cover_monitor(hwnd: isize, cx: &mut App) {
    cx.spawn(async move |_| {
        let hwnd = HWND(hwnd as *mut _);
        // SAFETY: plain Win32 calls; a window closed in the meantime fails `IsWindow`.
        unsafe {
            if !IsWindow(Some(hwnd)).as_bool() {
                return;
            }
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            if !GetMonitorInfoW(monitor, &mut info).as_bool() {
                log::warn!("no monitor info for overlay window");
                return;
            }
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
            let frame = (WS_CAPTION | WS_THICKFRAME | WS_SYSMENU).0;
            SetWindowLongPtrW(hwnd, GWL_STYLE, ((style & !frame) | WS_POPUP.0) as isize);
            let r = info.rcMonitor;
            if let Err(err) = SetWindowPos(
                hwnd,
                None,
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_FRAMECHANGED | SWP_NOZORDER | SWP_NOACTIVATE,
            ) {
                log::warn!("placing overlay window: {err}");
            }
        }
    })
    .detach();
}

/// Removes the hook from [`hook_unnamed_keys`] when dropped.
pub struct KeyHook(HHOOK);

/// Where the hook sends keys: the window that must be in front, and the channel.
struct HookTarget {
    hook: HHOOK,
    hwnd: isize,
    keys: Sender<String>,
}

thread_local! {
    // A low-level hook runs on the thread that installed it, so this is never shared.
    static HOOK_TARGET: RefCell<Option<HookTarget>> = const { RefCell::new(None) };
}

/// Catches Print Screen and Pause, which never reach GPUI: it has no name for either key,
/// and Windows sends no `WM_KEYDOWN` for Print Screen at all.
///
/// While the returned hook lives, each press of one of them while `hwnd` is in front arrives
/// on the channel as a keystroke like `ctrl-shift-printscreen`. The press is swallowed, so
/// it doesn't also open the Snipping Tool or trigger the current capture shortcut.
pub fn hook_unnamed_keys(hwnd: isize) -> Option<(KeyHook, Receiver<String>)> {
    // SAFETY: `keyboard_hook` matches HOOKPROC and stays valid for the process's lifetime.
    let hook = unsafe {
        let module = GetModuleHandleW(None).ok()?;
        SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_hook), Some(module.into()), 0)
    }
    .inspect_err(|err| log::warn!("keyboard hook: {err}"))
    .ok()?;
    let (keys, received) = async_channel::unbounded();
    HOOK_TARGET.set(Some(HookTarget { hook, hwnd, keys }));
    Some((KeyHook(hook), received))
}

impl Drop for KeyHook {
    fn drop(&mut self) {
        HOOK_TARGET.with_borrow_mut(|target| {
            if target.as_ref().is_some_and(|t| t.hook == self.0) {
                *target = None;
            }
        });
        // SAFETY: the hook was installed by `hook_unnamed_keys` and is removed only here.
        unsafe { UnhookWindowsHookEx(self.0) }.ok();
    }
}

unsafe extern "system" fn keyboard_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && matches!(wparam.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN) {
        // SAFETY: for HC_ACTION, `lparam` points to a KBDLLHOOKSTRUCT.
        let info = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        let key = match VIRTUAL_KEY(info.vkCode as u16) {
            VK_SNAPSHOT => Some("printscreen"),
            VK_PAUSE => Some("pause"),
            _ => None,
        };
        let sent = key.is_some_and(|key| {
            HOOK_TARGET.with_borrow(|target| {
                target.as_ref().is_some_and(|t| {
                    unsafe { GetForegroundWindow() }.0 as isize == t.hwnd
                        && t.keys.try_send(with_modifiers(key)).is_ok()
                })
            })
        });
        if sent {
            return LRESULT(1);
        }
    }
    // SAFETY: passes the event on unchanged, as every hook must.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

/// `key` with the modifiers held now, in the order GPUI writes them.
fn with_modifiers(key: &str) -> String {
    // SAFETY: plain Win32 call; the high bit is set while the key is down.
    let down = |vk: VIRTUAL_KEY| unsafe { GetAsyncKeyState(vk.0.into()) } < 0;
    let mut keystroke = String::new();
    for (held, modifier) in [
        (down(VK_CONTROL), "ctrl-"),
        (down(VK_MENU), "alt-"),
        (down(VK_LWIN) || down(VK_RWIN), "super-"),
        (down(VK_SHIFT), "shift-"),
    ] {
        if held {
            keystroke.push_str(modifier);
        }
    }
    keystroke + key
}
