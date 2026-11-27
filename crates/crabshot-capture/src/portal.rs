//! Capture through `org.freedesktop.portal.Screenshot`: the generic path, available on
//! any desktop with xdg-desktop-portal (KDE, GNOME, Hyprland, ...). Slower than a
//! compositor-specific backend, since the image travels as a PNG file, and the desktop
//! may ask the user for permission the first time.

use anyhow::{Context as _, Result, bail};
use ashpd::desktop::screenshot::Screenshot;
use zbus::blocking::{Connection, Proxy};

use crate::{Backend, Monitor, MonitorCapture, split_desktop_image};

pub struct Portal;

impl Portal {
    pub fn probe() -> Option<Self> {
        let conn = Connection::session().ok()?;
        let proxy = Proxy::new(
            &conn,
            "org.freedesktop.portal.Desktop",
            "/org/freedesktop/portal/desktop",
            "org.freedesktop.portal.Screenshot",
        )
        .ok()?;
        let version: u32 = proxy.get_property("version").ok()?;
        log::info!("using the Screenshot portal v{version}");
        Some(Self)
    }
}

impl Backend for Portal {
    fn name(&self) -> &'static str {
        "portal"
    }

    fn capture(&self, monitors: &[Monitor]) -> Result<Vec<MonitorCapture>> {
        let uri = async_io::block_on(async {
            // Portals identify host apps by a registered ID; harmless if already done.
            if let Ok(id) = ashpd::AppID::try_from("dev.crabshot.Crabshot") {
                ashpd::register_host_app(id).await.ok();
            }
            let request = Screenshot::request()
                .interactive(false)
                .modal(false)
                .send()
                .await?;
            anyhow::Ok(request.response()?.uri().as_str().to_owned())
        })
        .context("the Screenshot portal refused or failed")?;

        let path = file_path(&uri)?;
        let bytes = std::fs::read(&path).with_context(|| format!("reading {path}"))?;
        // The portal wrote this file only to hand us the pixels.
        std::fs::remove_file(&path).ok();
        let image = image::load_from_memory(&bytes)
            .context("decoding the portal's screenshot")?
            .into_rgba8();
        split_desktop_image(image.width(), image.height(), image.as_raw(), monitors)
    }
}

/// `file:///some/path%20with%20spaces.png` → `/some/path with spaces.png`.
fn file_path(uri: &str) -> Result<String> {
    let Some(encoded) = uri.strip_prefix("file://") else {
        bail!("the portal returned a non-file URI: {uri}");
    };
    let bytes = encoded.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = (bytes[i] == b'%')
            .then(|| encoded.get(i + 1..i + 3))
            .flatten()
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match hex {
            Some(byte) => {
                out.push(byte);
                i += 3;
            }
            None => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    String::from_utf8(out).context("the portal returned a non-UTF-8 path")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_uris_are_decoded() {
        assert_eq!(
            file_path("file:///home/me/Pictures/Screenshot%20from%202026.png").unwrap(),
            "/home/me/Pictures/Screenshot from 2026.png"
        );
        assert_eq!(file_path("file:///tmp/a%25b.png").unwrap(), "/tmp/a%b.png");
        assert!(file_path("https://example.com/x.png").is_err());
    }
}
