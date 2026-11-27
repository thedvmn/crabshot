use crabshot_core::{export, render::Pixmap};
use wl_clipboard_rs::copy::{MimeType, Options, Source};

/// Puts `pixmap` on the clipboard as a PNG.
pub fn copy(pixmap: &Pixmap) {
    match export::encode_png(pixmap) {
        Ok(png) => copy_png(png),
        Err(err) => log::error!("encoding PNG failed: {err}"),
    }
}

/// Serves `png` on the clipboard from a background thread until another app replaces it.
/// The daemon must stay alive for pastes to work, which is why copying lives here.
fn copy_png(png: Vec<u8>) {
    std::thread::Builder::new()
        .name("crabshot-clipboard".into())
        .spawn(move || {
            let mut options = Options::new();
            options.foreground(true);
            let prepared = options.prepare_copy(
                Source::Bytes(png.into_boxed_slice()),
                MimeType::Specific("image/png".into()),
            );
            match prepared {
                Ok(prepared) => {
                    if let Err(err) = prepared.serve() {
                        log::warn!("clipboard serving ended: {err}");
                    }
                }
                Err(err) => log::error!("could not take the clipboard: {err}"),
            }
        })
        .expect("spawning clipboard thread");
}
