// Release builds on Windows are GUI programs, so starting one opens no console window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod accelerator;
mod config;
mod daemon;
mod icon;
mod platform;
mod save;
mod selftest;

use std::time::Duration;

use anyhow::{Result, bail};
use platform::ipc;

#[derive(Clone, Copy, Debug)]
pub enum Command {
    Capture {
        delay: Option<Duration>,
    },
    OpenSettings,
    /// The global shortcut's trigger or availability changed.
    HotkeyChanged,
    Quit,
}

const USAGE: &str = "\
Usage: crabshot [COMMAND]

Commands:
  daemon     Run in the background with tray icon and global shortcut (default)
  capture    Capture now; starts the daemon if it isn't running
  settings   Open the settings window; starts the daemon if it isn't running
  quit       Stop the running daemon";

/// Asks the running daemon to act, or becomes the daemon and does it first thing.
fn send_or_start(method: ipc::Method, first: Command) -> Result<()> {
    ipc::send(method).or_else(|err| {
        log::info!("no running daemon ({err:#}); starting one");
        daemon::run(Some(first))
    })
}

fn main() -> Result<()> {
    env_logger::Builder::from_env(
        env_logger::Env::default()
            .default_filter_or("crabshot=info,crabshot_ui=info,crabshot_capture=info"),
    )
    .init();
    platform::init();

    let capture = Command::Capture { delay: None };
    match std::env::args().nth(1).as_deref() {
        None | Some("daemon") => daemon::run(None),
        Some("capture") if selftest::enabled() => daemon::run(Some(capture)),
        Some("capture") => send_or_start(ipc::Method::Capture, capture),
        Some("settings") if selftest::enabled() => daemon::run(Some(Command::OpenSettings)),
        Some("settings") => send_or_start(ipc::Method::Settings, Command::OpenSettings),
        Some("quit") => ipc::send(ipc::Method::Quit),
        Some("-h" | "--help" | "help") => {
            println!("{USAGE}");
            Ok(())
        }
        Some(other) => bail!("unknown command {other:?}\n\n{USAGE}"),
    }
}
