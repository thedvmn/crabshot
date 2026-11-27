use anyhow::{Context as _, Result};
use async_channel::Sender;
use zbus::fdo::RequestNameFlags;

use crate::Command;

const NAME: &str = "dev.crabshot.Crabshot";
const PATH: &str = "/dev/crabshot/Crabshot";

pub enum Method {
    Capture,
    Settings,
    Quit,
}

struct Service {
    commands: Sender<Command>,
}

#[zbus::interface(name = "dev.crabshot.Crabshot")]
impl Service {
    async fn capture(&self) {
        self.commands
            .send(Command::Capture { delay: None })
            .await
            .ok();
    }

    async fn settings(&self) {
        self.commands.send(Command::OpenSettings).await.ok();
    }

    async fn quit(&self) {
        self.commands.send(Command::Quit).await.ok();
    }
}

/// Claims the well-known name; fails if another daemon already owns it.
pub fn serve(commands: Sender<Command>) -> Result<zbus::blocking::Connection> {
    let conn = zbus::blocking::connection::Builder::session()?
        .serve_at(PATH, Service { commands })?
        .build()?;
    // The builder's `name()` queues behind an existing owner instead of failing.
    conn.request_name_with_flags(NAME, RequestNameFlags::DoNotQueue.into())
        .context("crabshot is already running")?;
    Ok(conn)
}

pub fn send(method: Method) -> Result<()> {
    let name = match method {
        Method::Capture => "Capture",
        Method::Settings => "Settings",
        Method::Quit => "Quit",
    };
    zbus::blocking::Connection::session()?.call_method(Some(NAME), PATH, Some(NAME), name, &())?;
    Ok(())
}
