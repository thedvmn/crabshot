//! One daemon per user session, found by its window class. A named mutex makes starting
//! a second one fail; commands from the CLI arrive as posted window messages.

use anyhow::{Context as _, Result, bail};
use async_channel::Sender;
use windows::{
    Win32::{
        Foundation::{
            CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, LPARAM, LRESULT, WPARAM,
        },
        System::Threading::CreateMutexW,
        UI::WindowsAndMessaging::{FindWindowW, PostMessageW, WM_APP},
    },
    core::w,
};

use super::window;
use crate::Command;

const CLASS: &str = "dev.crabshot.Crabshot.Daemon";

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

pub fn send(method: Method) -> Result<()> {
    let hwnd = unsafe { FindWindowW(&windows::core::HSTRING::from(CLASS), None) }
        .context("crabshot is not running")?;
    unsafe { PostMessageW(Some(hwnd), method.message(), WPARAM(0), LPARAM(0)) }
        .context("sending to the running crabshot")?;
    Ok(())
}
