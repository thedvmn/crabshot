//! The notification-area icon: a left click captures, a right click opens the menu.

use std::{ffi::c_void, ptr, time::Duration};

use anyhow::{Context as _, Result};
use async_channel::Sender;
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
        Graphics::Gdi::{
            BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS,
            DeleteObject,
        },
        UI::{
            Shell::{
                NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
                Shell_NotifyIconW,
            },
            WindowsAndMessaging::{
                AppendMenuW, CreateIconIndirect, CreatePopupMenu, DestroyMenu, GetCursorPos,
                GetSystemMetrics, HICON, ICONINFO, MF_SEPARATOR, MF_STRING, PostMessageW,
                RegisterWindowMessageW, SM_CXSMICON, SetForegroundWindow, TPM_NONOTIFY,
                TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, WM_APP, WM_CONTEXTMENU,
                WM_LBUTTONUP, WM_NULL, WM_RBUTTONUP,
            },
        },
    },
    core::{PCWSTR, w},
};

use super::window::{self, WindowId};
use crate::Command;

/// Lets the menu or the notification-area flyout close before the screen is captured.
const MENU_DELAY: Duration = Duration::from_millis(250);
const ICON_ID: u32 = 1;
const CALLBACK: u32 = WM_APP + 1;
const MENU_CAPTURE: u32 = 1;
const MENU_SETTINGS: u32 = 2;
const MENU_QUIT: u32 = 3;

/// Removes the icon when dropped, so none is left behind after quitting.
pub struct Handle(WindowId);

impl Drop for Handle {
    fn drop(&mut self) {
        let data = icon_data(self.0.hwnd());
        unsafe { Shell_NotifyIconW(NIM_DELETE, &data) }.ok().ok();
    }
}

pub fn spawn(commands: Sender<Command>) -> Result<Handle> {
    let window = window::spawn("crabshot-tray", "dev.crabshot.Crabshot.Tray", move |hwnd| {
        let icon = app_icon().context("creating the tray icon")?;
        add(hwnd, icon)?;
        // Sent when Explorer restarts, which forgets every icon.
        let taskbar_created = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
        let capture = Command::Capture {
            delay: Some(MENU_DELAY),
        };
        Ok(Box::new(move |hwnd, msg, _: WPARAM, lparam: LPARAM| {
            if msg == taskbar_created {
                add(hwnd, icon).ok();
                return Some(LRESULT(0));
            }
            if msg != CALLBACK {
                return None;
            }
            let command = match lparam.0 as u32 {
                WM_LBUTTONUP => Some(capture),
                WM_RBUTTONUP | WM_CONTEXTMENU => match show_menu(hwnd) {
                    MENU_CAPTURE => Some(capture),
                    MENU_SETTINGS => Some(Command::OpenSettings),
                    MENU_QUIT => Some(Command::Quit),
                    _ => None,
                },
                _ => None,
            };
            if let Some(command) = command {
                commands.send_blocking(command).ok();
            }
            Some(LRESULT(0))
        }))
    })?;
    Ok(Handle(window))
}

fn icon_data(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: ICON_ID,
        ..Default::default()
    }
}

fn add(hwnd: HWND, icon: HICON) -> Result<()> {
    let mut data = icon_data(hwnd);
    data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    data.uCallbackMessage = CALLBACK;
    data.hIcon = icon;
    for (dst, src) in data.szTip.iter_mut().zip("Crabshot".encode_utf16()) {
        *dst = src;
    }
    unsafe { Shell_NotifyIconW(NIM_ADD, &data) }
        .ok()
        .context("Shell_NotifyIconW")
}

/// Shows the menu at the pointer and returns the chosen item, or 0.
fn show_menu(hwnd: HWND) -> u32 {
    let Ok(menu) = (unsafe { CreatePopupMenu() }) else {
        return 0;
    };
    let item = |id: u32, label: PCWSTR| unsafe {
        AppendMenuW(menu, MF_STRING, id as usize, label).ok();
    };
    item(MENU_CAPTURE, w!("Capture region"));
    item(MENU_SETTINGS, w!("Settings…"));
    unsafe { AppendMenuW(menu, MF_SEPARATOR, 0, None) }.ok();
    item(MENU_QUIT, w!("Quit"));

    let mut at = POINT::default();
    let chosen = unsafe {
        GetCursorPos(&mut at).ok();
        // Without this the menu doesn't close when clicking elsewhere.
        let _ = SetForegroundWindow(hwnd);
        let chosen = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
            at.x,
            at.y,
            None,
            hwnd,
            None,
        );
        PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0)).ok();
        DestroyMenu(menu).ok();
        chosen
    };
    chosen.0 as u32
}

/// The app icon at the small-icon size for the system DPI.
fn app_icon() -> Result<HICON> {
    let size = unsafe { GetSystemMetrics(SM_CXSMICON) }.max(16) as u32;
    let pixmap = crate::icon::render(size).context("rendering the icon")?;
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size as i32,
            biHeight: -(size as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits: *mut c_void = ptr::null_mut();
    unsafe {
        let color = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
        // Icons take straight (not premultiplied) BGRA.
        let bgra: Vec<u8> = pixmap
            .pixels()
            .iter()
            .flat_map(|p| {
                let c = p.demultiply();
                [c.blue(), c.green(), c.red(), c.alpha()]
            })
            .collect();
        ptr::copy_nonoverlapping(bgra.as_ptr(), bits as *mut u8, bgra.len());
        let mask = CreateBitmap(size as i32, size as i32, 1, 1, None);
        let icon = CreateIconIndirect(&ICONINFO {
            fIcon: true.into(),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask,
            hbmColor: color,
        });
        DeleteObject(color.into()).ok().ok();
        DeleteObject(mask.into()).ok().ok();
        Ok(icon?)
    }
}
