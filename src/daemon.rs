use std::{cell::RefCell, rc::Rc, sync::Arc, time::Instant};

use anyhow::{Context as _, Result};
use crabshot_capture::Backend;
use crabshot_core::{export, render::Pixmap};
use crabshot_ui::{AppInfo, Config, Overlay, SessionEvent, SettingsEvent};
use gpui::{AnyWindowHandle, App, AppContext as _, QuitMode};

use crate::{
    Command, config,
    platform::{clipboard, hotkey::Hotkey, ipc, tray},
    save,
};

const INFO: AppInfo = AppInfo {
    version: env!("CARGO_PKG_VERSION"),
    build: env!("CRABSHOT_BUILD"),
    commit: option_env!("CRABSHOT_COMMIT"),
};

struct State {
    config: Config,
    overlay: Option<Overlay>,
    capturing: bool,
    settings: Option<AnyWindowHandle>,
    hotkey: Option<Rc<Hotkey>>,
    commands: async_channel::Sender<Command>,
}

type Shared = Rc<RefCell<State>>;

/// Runs the daemon, performing `first` as soon as it is up.
pub fn run(first: Option<Command>) -> Result<()> {
    let (commands, receiver) = async_channel::unbounded::<Command>();
    let backend: Arc<dyn Backend> = crabshot_capture::detect()
        .context("no way to capture the screen on this desktop")?
        .into();
    // A self-test run is a throwaway instance: it must not take the bus name, shortcut or
    // tray from a daemon the user already has running.
    let standalone = crate::selftest::enabled();
    let config = if standalone {
        crate::selftest::config()
    } else {
        config::load()
    };
    let _ipc = (!standalone)
        .then(|| ipc::serve(commands.clone()))
        .transpose()?;
    let hotkey = (!standalone).then(|| Rc::new(Hotkey::spawn(commands.clone(), &config)));
    let _tray = (!standalone).then(|| {
        tray::spawn(commands.clone())
            .inspect_err(|err| log::warn!("tray icon unavailable: {err:#}"))
            .ok()
    });
    if let Some(first) = first {
        commands.send_blocking(first).ok();
    }

    log::info!(
        "crabshot {} build {} (config: {})",
        INFO.version,
        INFO.build,
        config::path().display()
    );
    gpui_platform::application()
        .with_assets(crabshot_ui::Assets)
        .with_quit_mode(QuitMode::Explicit)
        .run(move |cx: &mut App| {
            crabshot_ui::init(cx, &config);
            log::info!(
                "crabshot daemon ready (capture backend: {})",
                backend.name()
            );
            let state: Shared = Rc::new(RefCell::new(State {
                config,
                overlay: None,
                capturing: false,
                settings: None,
                hotkey,
                commands: commands.clone(),
            }));
            cx.spawn(async move |cx| {
                while let Ok(command) = receiver.recv().await {
                    match command {
                        Command::Capture { delay } => {
                            let (state, backend) = (state.clone(), backend.clone());
                            cx.update(|cx| start_capture(cx, state, backend, delay));
                        }
                        Command::OpenSettings => cx.update(|cx| open_settings(cx, &state)),
                        // The settings page shows the shortcut; let it redraw.
                        Command::HotkeyChanged => cx.update(|cx| cx.refresh_windows()),
                        Command::Quit => {
                            cx.update(|cx| cx.quit());
                            break;
                        }
                    }
                }
            })
            .detach();
        });
    Ok(())
}

fn open_settings(cx: &mut App, state: &Shared) {
    let existing = state.borrow().settings;
    if let Some(window) = existing
        && window
            .update(cx, |_, window, _| window.activate_window())
            .is_ok()
    {
        return;
    }
    let (config, hotkey) = {
        let s = state.borrow();
        (s.config.clone(), s.hotkey.clone())
    };
    let status = {
        let hotkey = hotkey.clone();
        Rc::new(move || match &hotkey {
            Some(hotkey) => hotkey.status(),
            None => Default::default(),
        })
    };
    match crabshot_ui::open_settings(cx, config, INFO, save::default_dir(), status) {
        Ok((window, view)) => {
            let events = state.clone();
            cx.subscribe(&view, move |_, event: &SettingsEvent, cx| match event {
                SettingsEvent::Changed(config) => {
                    if crate::selftest::enabled() {
                        log::info!("selftest: settings changed, not saved");
                    } else if let Err(err) = config::save(config) {
                        log::error!("could not save settings: {err:#}");
                    }
                    crabshot_ui::apply_config(cx, config);
                    let previous =
                        std::mem::replace(&mut events.borrow_mut().config, config.clone());
                    if previous.capture_key() != config.capture_key()
                        && let Some(hotkey) = &hotkey
                    {
                        hotkey.rebind(config.capture_key());
                    }
                }
                SettingsEvent::ConfigureGlobalHotkey => {
                    if let Some(hotkey) = &hotkey {
                        hotkey.configure();
                    }
                }
            })
            .detach();
            state.borrow_mut().settings = Some(window);
            crate::selftest::hold_settings(cx);
        }
        Err(err) => log::error!("could not open settings: {err:#}"),
    }
}

fn start_capture(
    cx: &mut App,
    state: Shared,
    backend: Arc<dyn Backend>,
    delay: Option<std::time::Duration>,
) {
    {
        let mut s = state.borrow_mut();
        if s.overlay.is_some() || s.capturing {
            log::debug!("capture already in progress");
            return;
        }
        s.capturing = true;
    }
    let started = Instant::now();
    let capture = cx.background_spawn(async move {
        if let Some(delay) = delay {
            std::thread::sleep(delay);
        }
        crabshot_capture::capture_all(backend.as_ref())
    });
    cx.spawn(async move |cx| {
        let result = capture.await;
        cx.update(|cx| {
            state.borrow_mut().capturing = false;
            let set = match result {
                Ok(set) => crate::selftest::staged_backdrop(set),
                Err(err) => {
                    log::error!("capture failed: {err:#}");
                    return;
                }
            };
            log::info!(
                "captured {} monitor(s) in {:?}",
                set.captures.len(),
                started.elapsed()
            );
            match Overlay::open(cx, &set, started) {
                Ok(overlay) => {
                    let events = state.clone();
                    cx.subscribe(&overlay.session, move |_, event: &SessionEvent, cx| {
                        on_session_event(event, &events, cx)
                    })
                    .detach();
                    crate::selftest::maybe_run(&overlay, cx);
                    state.borrow_mut().overlay = Some(overlay);
                    log::info!("overlay open after {:?}", started.elapsed());
                }
                Err(err) => log::error!("could not open the overlay: {err:#}"),
            }
        });
    })
    .detach();
}

fn close_overlay(state: &Shared, cx: &mut App) {
    let overlay = state.borrow_mut().overlay.take();
    if let Some(overlay) = overlay {
        overlay.close(cx);
    }
}

fn on_session_event(event: &SessionEvent, state: &Shared, cx: &mut App) {
    match event {
        SessionEvent::Copy(pixmap) => {
            let pixmap = pixmap.clone();
            cx.background_spawn(async move { clipboard::copy(&pixmap) })
                .detach();
        }
        SessionEvent::Save(pixmap) => {
            // The file dialog would open underneath the overlay, so close it first.
            close_overlay(state, cx);
            let dir = state.borrow().config.save_dir.clone();
            save_with_dialog(pixmap.clone(), dir.unwrap_or_else(save::default_dir), cx);
        }
        SessionEvent::Close => {
            close_overlay(state, cx);
            if crate::selftest::capture_again() {
                let commands = state.borrow().commands.clone();
                commands
                    .send_blocking(Command::Capture { delay: None })
                    .ok();
            }
        }
    }
}

fn save_with_dialog(pixmap: Arc<Pixmap>, dir: std::path::PathBuf, cx: &mut App) {
    std::fs::create_dir_all(&dir).ok();
    let name = save::default_name();
    let chosen = cx.prompt_for_new_path(&dir, Some(&name));
    cx.spawn(async move |cx| {
        let path = match chosen.await {
            Ok(Ok(Some(path))) => path,
            Ok(Ok(None)) | Err(_) => return,
            Ok(Err(err)) => {
                let fallback = dir.join(&name);
                log::warn!(
                    "file dialog unavailable ({err:#}); saving to {}",
                    fallback.display()
                );
                fallback
            }
        };
        let result = cx
            .background_spawn(async move {
                let png = export::encode_png(&pixmap).map_err(|e| anyhow::anyhow!(e))?;
                save::write_png(&path, &png).map(|()| path)
            })
            .await;
        match result {
            Ok(path) => log::info!("saved {}", path.display()),
            Err(err) => log::error!("saving failed: {err:#}"),
        }
    })
    .detach();
}
