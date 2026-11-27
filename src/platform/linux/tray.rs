use std::time::Duration;

use anyhow::Result;
use async_channel::Sender;
use ksni::{
    MenuItem,
    blocking::{Handle, TrayMethods as _},
    menu::StandardItem,
};

use crate::Command;

/// Lets the tray menu finish closing before the screen is captured.
const MENU_DELAY: Duration = Duration::from_millis(250);

struct Tray {
    commands: Sender<Command>,
    icons: Vec<ksni::Icon>,
}

/// The app icon at the sizes trays ask for, as ARGB32 in network byte order. Sent as pixmaps
/// rather than an icon name, so it shows on every desktop without installing a theme icon.
fn render_icons() -> Vec<ksni::Icon> {
    [16u32, 22, 24, 32, 48, 64]
        .into_iter()
        .filter_map(|size| {
            let pixmap = crate::icon::render(size)?;
            let data = pixmap
                .pixels()
                .iter()
                .flat_map(|p| {
                    let c = p.demultiply();
                    [c.alpha(), c.red(), c.green(), c.blue()]
                })
                .collect();
            Some(ksni::Icon {
                width: size as i32,
                height: size as i32,
                data,
            })
        })
        .collect()
}

impl ksni::Tray for Tray {
    fn id(&self) -> String {
        "crabshot".into()
    }

    fn title(&self) -> String {
        "Crabshot".into()
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        self.icons.clone()
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        self.commands
            .send_blocking(Command::Capture {
                delay: Some(MENU_DELAY),
            })
            .ok();
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        vec![
            StandardItem {
                label: "Capture region".into(),
                activate: Box::new(|tray: &mut Self| {
                    tray.commands
                        .send_blocking(Command::Capture {
                            delay: Some(MENU_DELAY),
                        })
                        .ok();
                }),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: "Settings…".into(),
                icon_name: "configure".into(),
                activate: Box::new(|tray: &mut Self| {
                    tray.commands.send_blocking(Command::OpenSettings).ok();
                }),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: "Quit".into(),
                icon_name: "application-exit".into(),
                activate: Box::new(|tray: &mut Self| {
                    tray.commands.send_blocking(Command::Quit).ok();
                }),
                ..Default::default()
            }
            .into(),
        ]
    }
}

pub fn spawn(commands: Sender<Command>) -> Result<Handle<impl ksni::Tray>> {
    Ok(Tray {
        commands,
        icons: render_icons(),
    }
    .spawn()?)
}
