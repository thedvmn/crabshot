//! One daemon per user session, found by its window class. A named mutex makes starting
//! a second one fail; commands from the CLI arrive as posted window messages.

use anyhow::{Context as _, Result, bail};
use async_channel::Sender;
use windows::{
    Win32::{
        Foundation::{
            CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, LPARAM, LRESULT,
            WAIT_OBJECT_0, WPARAM,
        },
        System::Threading::{CreateMutexW, OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject},
        UI::WindowsAndMessaging::{FindWindowW, GetWindowThreadProcessId, PostMessageW, WM_APP},
    },
    core::w,
};

use super::window;
use crate::Command;

const CLASS: &str = "dev.crabshot.Crabshot.Daemon";
const QUIT_TIMEOUT_MS: u32 = 10_000;

pub enum Method {
    Capture,
    Settings,
    Quit,
}

impl Method {
    fn message(&self) -> u32 {
        WM_APP
            + match self {
                Method::Capture => 1,
                Method::Settings => 2,
                Method::Quit => 3,
            }
    }
}

/// Holds the single-instance mutex until dropped.
pub struct Server(HANDLE);

impl Drop for Server {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) }.ok();
    }
}

/// Fails if another daemon is already running in this session.
pub fn serve(commands: Sender<Command>) -> Result<Server> {
    let mutex = unsafe { CreateMutexW(None, false, w!("Local\\dev.crabshot.Crabshot")) }
        .context("CreateMutexW")?;
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        unsafe { CloseHandle(mutex) }.ok();
        bail!("crabshot is already running");
    }
    let server = Server(mutex);
    window::spawn("crabshot-ipc", CLASS, move |_| {
        Ok(Box::new(move |_, msg, _: WPARAM, _: LPARAM| {
            let command = [
                (Method::Capture, Command::Capture { delay: None }),
                (Method::Settings, Command::OpenSettings),
                (Method::Quit, Command::Quit),
            ]
            .into_iter()
            .find(|(method, _)| method.message() == msg)?
            .1;
            commands.send_blocking(command).ok();
            Some(LRESULT(0))
        }))
    })?;
    Ok(server)
}

/// For `Quit`, also waits for the daemon to exit, because the installer runs `crabshot
/// quit` before replacing the exe, which it can't do while the exe is running.
pub fn send(method: Method) -> Result<()> {
    let hwnd = unsafe { FindWindowW(&windows::core::HSTRING::from(CLASS), None) }
        .context("crabshot is not running")?;
    // Opened before posting, so the process can't exit and its id be reused in between.
    let process = matches!(method, Method::Quit)
        .then(|| {
            let mut pid = 0;
            unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
            unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid) }.ok()
        })
        .flatten();
    let posted = unsafe { PostMessageW(Some(hwnd), method.message(), WPARAM(0), LPARAM(0)) }
        .context("sending to the running crabshot");
    if let Some(process) = process {
        if posted.is_ok()
            && unsafe { WaitForSingleObject(process, QUIT_TIMEOUT_MS) } != WAIT_OBJECT_0
        {
            log::warn!("crabshot did not exit within {QUIT_TIMEOUT_MS} ms");
        }
        unsafe { CloseHandle(process) }.ok();
    }
    posted
}
