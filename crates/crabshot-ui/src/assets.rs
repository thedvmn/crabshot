use std::borrow::Cow;

use anyhow::Result;
use gpui::{AssetSource, SharedString};

macro_rules! icons {
    ($($name:literal),* $(,)?) => {
        &[$((concat!("icons/", $name, ".svg"), include_bytes!(concat!("../assets/icons/", $name, ".svg")))),*]
    };
}

const FILES: &[(&str, &[u8])] = icons![
    "square",
    "circle",
    "type",
    "arrow-up-right",
    "pencil",
    "highlighter",
    "droplets",
    "grid-3x3",
    "list-ordered",
    "undo-2",
    "redo-2",
    "save",
    "copy",
    "scan",
    "x",
    "upload",
    "grip-vertical",
    "grip-horizontal",
    "sliders-horizontal",
    "pipette",
    "minus",
];

/// The app icon pre-rendered at the header's size for 100%, 125%, 150% and 200% scaling:
/// small rasterisations of the SVG at draw time shimmer, these are drawn 1:1.
pub const APP_ICON_SIZES: [u32; 4] = [64, 80, 96, 128];

const APP_ICONS: [(&str, &[u8]); 4] = [
    (
        "app/icon-64.png",
        include_bytes!("../../../assets/icon-64.png"),
    ),
    (
        "app/icon-80.png",
        include_bytes!("../../../assets/icon-80.png"),
    ),
    (
        "app/icon-96.png",
        include_bytes!("../../../assets/icon-96.png"),
    ),
    (
        "app/icon-128.png",
        include_bytes!("../../../assets/icon-128.png"),
    ),
];

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(FILES
            .iter()
            .chain(APP_ICONS.iter())
            .find(|(name, _)| *name == path)
            .map(|(_, bytes)| Cow::Borrowed(*bytes)))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        Ok(FILES
            .iter()
            .filter(|(name, _)| name.starts_with(path))
            .map(|(name, _)| SharedString::new_static(name))
            .collect())
    }
}
