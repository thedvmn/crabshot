//! Copies as PNG, for apps that keep transparency, and as a device-independent bitmap,
//! which every Windows app can paste.

use std::{thread, time::Duration};

use anyhow::{Context as _, Result, bail};
use crabshot_core::{export, render::Pixmap};
use windows::{
    Win32::{
        Foundation::{GlobalFree, HANDLE, HWND},
        Graphics::Gdi::{BI_RGB, BITMAPINFOHEADER},
        System::{
            DataExchange::{
                CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW,
                SetClipboardData,
            },
            Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock},
            Ole::CF_DIB,
        },
        UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, HWND_MESSAGE, WINDOW_EX_STYLE, WINDOW_STYLE,
        },
    },
    core::w,
};

pub fn copy(pixmap: &Pixmap) {
    let png = match export::encode_png(pixmap) {
        Ok(png) => png,
        Err(err) => {
            log::error!("encoding PNG failed: {err}");
            return;
        }
    };
    if let Err(err) = set(&png, &dib(pixmap)) {
        log::error!("copying failed: {err:#}");
    }
}

/// A packed DIB: header, then 32-bit BGRA rows bottom to top.
fn dib(pixmap: &Pixmap) -> Vec<u8> {
    let (width, height) = (pixmap.width() as usize, pixmap.height() as usize);
    let header = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: width as i32,
        biHeight: height as i32,
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB.0,
        biSizeImage: (width * height * 4) as u32,
        ..Default::default()
    };
    // SAFETY: BITMAPINFOHEADER is plain old data.
    let header = unsafe {
        std::slice::from_raw_parts(
            &header as *const _ as *const u8,
            size_of::<BITMAPINFOHEADER>(),
        )
    };
    let mut out = Vec::with_capacity(header.len() + width * height * 4);
    out.extend_from_slice(header);
    for row in pixmap.pixels().chunks_exact(width).rev() {
        for p in row {
            let c = p.demultiply();
            out.extend_from_slice(&[c.blue(), c.green(), c.red(), c.alpha()]);
        }
    }
    out
}

fn set(png: &[u8], dib: &[u8]) -> Result<()> {
    // `EmptyClipboard` needs an owner window, or `SetClipboardData` fails.
    let owner = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("STATIC"),
            None,
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            None,
            None,
        )
    }
    .context("creating the clipboard owner")?;
    let result = with_clipboard(owner, || unsafe {
        EmptyClipboard().context("EmptyClipboard")?;
        let png_format = RegisterClipboardFormatW(w!("PNG"));
        put(png_format, png)?;
        put(u32::from(CF_DIB.0), dib)
    });
    unsafe { DestroyWindow(owner) }.ok();
    result
}

/// Another app may be holding the clipboard for a moment, so opening is retried.
fn with_clipboard(owner: HWND, f: impl FnOnce() -> Result<()>) -> Result<()> {
    let mut attempts = 0;
    while unsafe { OpenClipboard(Some(owner)) }.is_err() {
        attempts += 1;
        if attempts == 10 {
            bail!("the clipboard is busy");
        }
        thread::sleep(Duration::from_millis(20));
    }
    let result = f();
    unsafe { CloseClipboard() }.ok();
    result
}

/// Hands a copy of `bytes` to the clipboard, which then owns the memory.
unsafe fn put(format: u32, bytes: &[u8]) -> Result<()> {
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, bytes.len()).context("GlobalAlloc")?;
        let target = GlobalLock(memory) as *mut u8;
        if target.is_null() {
            GlobalFree(Some(memory)).ok();
            bail!("GlobalLock failed");
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), target, bytes.len());
        GlobalUnlock(memory).ok();
        if let Err(err) = SetClipboardData(format, Some(HANDLE(memory.0))) {
            GlobalFree(Some(memory)).ok();
            return Err(err).context("SetClipboardData");
        }
        Ok(())
    }
}
