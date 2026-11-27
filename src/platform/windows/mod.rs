pub mod clipboard;
pub mod hotkey;
pub mod ipc;
pub mod tray;
mod window;

use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};

/// Must run before any window exists. Per-monitor DPI awareness makes Windows report real
/// pixels, so captures are sharp and line up with the monitors; without it, both are
/// scaled for the primary monitor's DPI.
pub fn init() {
    if let Err(err) =
        unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) }
    {
        log::debug!("DPI awareness not set: {err}");
    }
}
