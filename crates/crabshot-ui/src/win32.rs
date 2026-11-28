//! Windows fix-ups for what GPUI's window options can't express.

use gpui::{App, Window};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::{
    Foundation::HWND,
    Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow},
    UI::WindowsAndMessaging::{
        GWL_STYLE, GetWindowLongPtrW, IsWindow, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOZORDER,
        SetWindowLongPtrW, SetWindowPos, WS_CAPTION, WS_POPUP, WS_SYSMENU, WS_THICKFRAME,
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
