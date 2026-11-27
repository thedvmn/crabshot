//! Hidden windows on their own threads, for the parts of Windows that talk to an app
//! through window messages: hotkeys, the tray icon, and other instances of Crabshot.

use std::{cell::RefCell, sync::mpsc};

use anyhow::{Context as _, Result};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DispatchMessageW, GWLP_USERDATA, GetMessageW,
            GetWindowLongPtrW, MSG, RegisterClassW, SetWindowLongPtrW, TranslateMessage,
            WINDOW_EX_STYLE, WNDCLASSW, WS_OVERLAPPED,
        },
    },
    core::{HSTRING, PCWSTR},
};

/// Handles a message, or returns `None` for the default handling.
pub type Handler = Box<dyn FnMut(HWND, u32, WPARAM, LPARAM) -> Option<LRESULT>>;

/// An `HWND` that can cross threads; only ever used to address messages.
#[derive(Clone, Copy, Debug)]
pub struct WindowId(isize);

impl WindowId {
    pub fn hwnd(self) -> HWND {
        HWND(self.0 as *mut _)
    }
}

/// Creates a never-shown top-level window of class `class` on a new thread named `thread`,
/// and runs that thread's message loop. `make` runs on the new thread once the window
/// exists and returns its message handler. Returns when `make` has finished.
///
/// Top-level rather than message-only, because `FindWindowW` and the taskbar's
/// "TaskbarCreated" broadcast only reach top-level windows.
pub fn spawn(
    thread: &str,
    class: &'static str,
    make: impl FnOnce(HWND) -> Result<Handler> + Send + 'static,
) -> Result<WindowId> {
    let (ready, created) = mpsc::channel();
    std::thread::Builder::new()
        .name(thread.into())
        .spawn(move || {
            let class = HSTRING::from(class);
            let window = create(&class).and_then(|hwnd| Ok((hwnd, make(hwnd)?)));
            let hwnd = match window {
                Ok((hwnd, handler)) => {
                    let handler = Box::into_raw(Box::new(RefCell::new(handler)));
                    unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, handler as isize) };
                    ready.send(Ok(WindowId(hwnd.0 as isize))).ok();
                    hwnd
                }
                Err(err) => {
                    ready.send(Err(err)).ok();
                    return;
                }
            };
            let _ = hwnd;
            let mut msg = MSG::default();
            while unsafe { GetMessageW(&mut msg, None, 0, 0) }.as_bool() {
                unsafe {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        })
        .context("spawning a window thread")?;
    created.recv().context("window thread ended early")?
}

fn create(class: &HSTRING) -> Result<HWND> {
    let instance = unsafe { GetModuleHandleW(None) }?;
    let name = PCWSTR(class.as_ptr());
    let wc = WNDCLASSW {
        lpfnWndProc: Some(window_proc),
        hInstance: instance.into(),
        lpszClassName: name,
        ..Default::default()
    };
    // Fails harmlessly if the class is already registered.
    unsafe { RegisterClassW(&wc) };
    Ok(unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            name,
            name,
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance.into()),
            None,
        )
    }?)
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let handler = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const RefCell<Handler>;
    // SAFETY: set once in `spawn` and never freed, since the window lives as long as the
    // process. A handler that runs a nested message loop (the tray menu) is re-entered
    // through here; that inner call finds it borrowed and falls back to the default.
    if let Some(cell) = unsafe { handler.as_ref() }
        && let Ok(mut handler) = cell.try_borrow_mut()
        && let Some(result) = handler(hwnd, msg, wparam, lparam)
    {
        return result;
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}
