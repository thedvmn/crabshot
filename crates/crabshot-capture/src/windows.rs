//! Windows: monitors from `EnumDisplayMonitors`, pixels from GDI.

use std::{ffi::c_void, ptr};

use anyhow::{Context as _, Result, ensure};
use crabshot_core::geometry::Rect;
use windows::{
    Win32::{
        Foundation::{LPARAM, RECT},
        Graphics::Gdi::{
            BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CAPTUREBLT, CreateCompatibleDC,
            CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, EnumDisplayMonitors, GetDC,
            GetMonitorInfoW, HDC, HMONITOR, MONITORINFO, MONITORINFOEXW, ReleaseDC, SRCCOPY,
            SelectObject,
        },
        UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
    },
    core::BOOL,
};

use crate::{Backend, Monitor, MonitorCapture};

struct Display {
    name: String,
    /// Physical pixels in the virtual-screen space.
    rect: RECT,
    scale: f32,
}

fn displays() -> Result<Vec<Display>> {
    unsafe extern "system" fn each(monitor: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
        // SAFETY: `data` is the `Vec` passed to `EnumDisplayMonitors` below, which outlives
        // the enumeration.
        let found = unsafe { &mut *(data.0 as *mut Vec<Display>) };
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        if unsafe { GetMonitorInfoW(monitor, &mut info as *mut _ as *mut MONITORINFO) }.as_bool() {
            let (mut dpi_x, mut dpi_y) = (96, 96);
            let scale =
                unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) }
                    .map_or(1.0, |()| dpi_x as f32 / 96.0);
            let len = info
                .szDevice
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(info.szDevice.len());
            found.push(Display {
                name: String::from_utf16_lossy(&info.szDevice[..len]),
                rect: info.monitorInfo.rcMonitor,
                scale,
            });
        }
        true.into()
    }
    let mut found: Vec<Display> = Vec::new();
    unsafe {
        EnumDisplayMonitors(
            None,
            None,
            Some(each),
            LPARAM(&mut found as *mut _ as isize),
        )
    }
    .ok()
    .context("EnumDisplayMonitors")?;
    ensure!(!found.is_empty(), "no monitors");
    Ok(found)
}

/// Windows places monitors in physical pixels and gives each its own scale, so there is no
/// shared logical space as on Wayland. Sizes are physical / own scale, which is what an
/// overlay window on that monitor measures in. Positions are divided by the smallest scale:
/// that can leave gaps between monitors of different scales but never overlaps them.
pub fn monitors() -> Result<Vec<Monitor>> {
    let displays = displays()?;
    let min_scale = displays.iter().map(|d| d.scale).fold(f32::MAX, f32::min);
    Ok(displays
        .into_iter()
        .map(|d| {
            let (w, h) = (d.rect.right - d.rect.left, d.rect.bottom - d.rect.top);
            Monitor {
                name: d.name,
                logical: Rect::new(
                    d.rect.left as f32 / min_scale,
                    d.rect.top as f32 / min_scale,
                    w as f32 / d.scale,
                    h as f32 / d.scale,
                ),
                physical_width: w.max(0) as u32,
                physical_height: h.max(0) as u32,
            }
        })
        .collect())
}

/// Copies each monitor from the screen with `BitBlt`. Works on every Windows version and
/// in remote sessions; DXGI desktop duplication would be a faster path for large desktops.
pub struct Gdi;

impl Backend for Gdi {
    fn name(&self) -> &'static str {
        "gdi"
    }

    fn capture(&self, monitors: &[Monitor]) -> Result<Vec<MonitorCapture>> {
        let displays = displays()?;
        let screen = ScreenDc::new()?;
        monitors
            .iter()
            .map(|monitor| {
                let display = displays
                    .iter()
                    .find(|d| d.name == monitor.name)
                    .with_context(|| format!("monitor {} disappeared", monitor.name))?;
                let rgba = screen.copy(display.rect)?;
                Ok(MonitorCapture {
                    monitor: monitor.clone(),
                    width: (display.rect.right - display.rect.left) as u32,
                    height: (display.rect.bottom - display.rect.top) as u32,
                    rgba,
                })
            })
            .collect()
    }
}

/// The screen's device context and a memory one to copy into, released on drop.
struct ScreenDc {
    screen: HDC,
    memory: HDC,
}

impl ScreenDc {
    fn new() -> Result<Self> {
        let screen = unsafe { GetDC(None) };
        ensure!(!screen.is_invalid(), "GetDC failed");
        let memory = unsafe { CreateCompatibleDC(Some(screen)) };
        if memory.is_invalid() {
            unsafe { ReleaseDC(None, screen) };
            anyhow::bail!("CreateCompatibleDC failed");
        }
        Ok(Self { screen, memory })
    }

    /// The pixels of `rect` (virtual-screen physical pixels) as straight RGBA.
    fn copy(&self, rect: RECT) -> Result<Vec<u8>> {
        let (width, height) = (rect.right - rect.left, rect.bottom - rect.top);
        ensure!(width > 0 && height > 0, "empty monitor");
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                // Negative: rows top to bottom.
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut c_void = ptr::null_mut();
        let bitmap = unsafe {
            CreateDIBSection(Some(self.screen), &info, DIB_RGB_COLORS, &mut bits, None, 0)
        }
        .context("CreateDIBSection")?;
        let previous = unsafe { SelectObject(self.memory, bitmap.into()) };
        // CAPTUREBLT includes layered (translucent) windows.
        let copied = unsafe {
            BitBlt(
                self.memory,
                0,
                0,
                width,
                height,
                Some(self.screen),
                rect.left,
                rect.top,
                SRCCOPY | CAPTUREBLT,
            )
        };
        let len = width as usize * height as usize * 4;
        let rgba = copied.map(|()| {
            // SAFETY: the DIB section holds `width * height` 32-bit pixels and stays alive
            // until `DeleteObject` below.
            let bgra = unsafe { std::slice::from_raw_parts(bits as *const u8, len) };
            let mut rgba = Vec::with_capacity(len);
            for px in bgra.as_chunks::<4>().0 {
                rgba.extend_from_slice(&[px[2], px[1], px[0], 0xff]);
            }
            rgba
        });
        unsafe {
            SelectObject(self.memory, previous);
            DeleteObject(bitmap.into()).ok().ok();
        }
        rgba.context("BitBlt")
    }
}

impl Drop for ScreenDc {
    fn drop(&mut self) {
        unsafe {
            DeleteDC(self.memory).ok().ok();
            ReleaseDC(None, self.screen);
        }
    }
}
