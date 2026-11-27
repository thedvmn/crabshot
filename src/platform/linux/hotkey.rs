use std::sync::{Arc, Mutex};

use anyhow::{Context as _, Result};
use ashpd::{
    AppID,
    desktop::{
        CreateSessionOptions,
        global_shortcuts::{
            BindShortcutsOptions, ConfigureShortcutsOptions, GlobalShortcuts, NewShortcut,
        },
    },
};
use async_channel::{Receiver, Sender};
use crabshot_ui::{Config, GlobalHotkey};
use futures_util::{FutureExt as _, StreamExt as _};

use crate::Command;

const CAPTURE: &str = "capture";

/// The global capture shortcut, registered through the desktop portal on its own thread.
pub struct Hotkey {
    status: Arc<Mutex<GlobalHotkey>>,
    configure: Sender<()>,
}

impl Hotkey {
    /// The desktop owns the shortcut's key, so `config` has nothing for it here.
    pub fn spawn(commands: Sender<Command>, _config: &Config) -> Self {
        let status = Arc::new(Mutex::new(GlobalHotkey::default()));
        let (configure, requests) = async_channel::unbounded();
        let shared = status.clone();
        std::thread::Builder::new()
            .name("crabshot-hotkey".into())
            .spawn(move || {
                if let Err(err) = smol::block_on(listen(&commands, &shared, requests)) {
                    log::warn!(
                        "global shortcut unavailable: {err:#}. Bind `crabshot capture` in your desktop's shortcut settings instead."
                    );
                    shared.lock().unwrap().error = Some("Global shortcuts aren't available here.".into());
                    commands.send_blocking(Command::HotkeyChanged).ok();
                }
            })
            .expect("spawning hotkey thread");
        Self { status, configure }
    }

    pub fn status(&self) -> GlobalHotkey {
        self.status.lock().unwrap().clone()
    }

    /// Opens the desktop's editor for the shortcut.
    pub fn configure(&self) {
        self.configure.send_blocking(()).ok();
    }

    /// The desktop owns the key, so there is nothing to change here.
    pub fn rebind(&self, _key: &str) {}
}

async fn listen(
    commands: &Sender<Command>,
    status: &Mutex<GlobalHotkey>,
    requests: Receiver<()>,
) -> Result<()> {
    if let Err(err) = ashpd::register_host_app(AppID::try_from("dev.crabshot.Crabshot")?).await {
        log::debug!("host app registration failed: {err}");
    }
    let portal = GlobalShortcuts::new()
        .await
        .context("GlobalShortcuts portal")?;
    let mut activated = portal.receive_activated().await?.fuse();
    let mut changed = portal.receive_shortcuts_changed().await?.fuse();
    let session = portal
        .create_session(CreateSessionOptions::default())
        .await?;
    let shortcuts = [NewShortcut::new(CAPTURE, "Capture a screenshot region")
        .preferred_trigger("CTRL+SHIFT+Print")];
    let bound = portal
        .bind_shortcuts(&session, &shortcuts, None, BindShortcutsOptions::default())
        .await?
        .response()
        .context("binding was refused")?;

    let publish = |trigger: Option<&str>| {
        if let Some(trigger) = trigger {
            log::info!("global shortcut: {trigger}");
            status.lock().unwrap().trigger = Some(trigger.to_owned());
        }
        commands.send_blocking(Command::HotkeyChanged).ok();
    };
    let trigger_of = |shortcuts: &[ashpd::desktop::global_shortcuts::Shortcut]| {
        shortcuts
            .iter()
            .find(|s| s.id() == CAPTURE)
            .map(|s| s.trigger_description().to_owned())
    };
    publish(trigger_of(bound.shortcuts()).as_deref());

    loop {
        futures_util::select! {
            event = activated.next() => match event {
                Some(event) if event.shortcut_id() == CAPTURE => {
                    commands.send(Command::Capture { delay: None }).await.ok();
                }
                Some(_) => {}
                None => return Ok(()),
            },
            event = changed.next() => {
                if let Some(event) = event {
                    publish(trigger_of(event.shortcuts()).as_deref());
                }
            },
            request = requests.recv().fuse() => {
                if request.is_err() {
                    return Ok(());
                }
                let options = ConfigureShortcutsOptions::default();
                if let Err(err) = portal.configure_shortcuts(&session, None, options).await {
                    log::warn!("could not open the shortcut editor: {err}");
                }
            },
        }
    }
}
