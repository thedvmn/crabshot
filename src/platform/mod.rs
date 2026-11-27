//! Desktop integration: single-instance control (`ipc`), the global shortcut (`hotkey`),
//! the tray icon (`tray`) and the clipboard. Each platform provides the same modules.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::*;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::*;
