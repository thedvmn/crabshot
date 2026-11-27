//! Semantic colours for the UI chrome, in a dark and a light variant: Stone for surfaces,
//! text and everything neutral, Ferris orange for whatever is active or highlighted.
//! Colours drawn over the screenshot itself (dimming, selection border, handles) are the
//! same in both, since the content underneath is not ours to theme.

use std::sync::atomic::{AtomicBool, Ordering};

use gpui::{Hsla, Rgba, rgb, rgba};

static LIGHT: AtomicBool = AtomicBool::new(false);
static DIM: AtomicBool = AtomicBool::new(true);

/// Whether the screen outside the selection is dimmed; off only for documentation renders.
pub fn set_screen_dim(dim: bool) {
    DIM.store(dim, Ordering::Relaxed);
}

pub fn set_light(light: bool) {
    LIGHT.store(light, Ordering::Relaxed);
}

pub fn is_light() -> bool {
    LIGHT.load(Ordering::Relaxed)
}

fn pick(dark: u32, light: u32) -> Rgba {
    rgb(if is_light() { light } else { dark })
}

pub fn surface() -> Rgba {
    rgba(if is_light() { 0xfafaf9f2 } else { 0x1c1917f2 })
}
pub fn surface_raised() -> Rgba {
    pick(0x292524, 0xe7e5e4)
}
pub fn surface_hover() -> Rgba {
    pick(0x44403c, 0xd6d3d1)
}
pub fn border() -> Rgba {
    pick(0x44403c, 0xd6d3d1)
}
pub fn text() -> Rgba {
    pick(0xf5f5f4, 0x1c1917)
}
pub fn text_muted() -> Rgba {
    pick(0xa8a29e, 0x78716c)
}
/// Ferris orange: active tools and options, selections, focus.
pub fn accent() -> Rgba {
    rgb(0xf74c00)
}
pub fn accent_hover() -> Rgba {
    pick(0xff6a26, 0xd94300)
}
pub fn accent_fg() -> Rgba {
    rgb(0xffffff)
}
pub fn knob() -> Rgba {
    pick(0xf5f5f4, 0xffffff)
}
pub fn invalid() -> Rgba {
    pick(0xef4444, 0xdc2626)
}
pub fn readout_bg() -> Rgba {
    pick(0x292524, 0xf5f5f4)
}
pub fn readout_text() -> Rgba {
    pick(0xe7e5e4, 0x292524)
}

pub fn dim_overlay() -> Rgba {
    rgba(if DIM.load(Ordering::Relaxed) {
        0x0c0a098c
    } else {
        0
    })
}
pub fn selection_border() -> Rgba {
    accent()
}
pub fn handle_fill() -> Rgba {
    rgb(0xffffff)
}

pub fn color(c: crabshot_core::document::Color) -> Hsla {
    Rgba {
        r: c.r as f32 / 255.0,
        g: c.g as f32 / 255.0,
        b: c.b as f32 / 255.0,
        a: c.a as f32 / 255.0,
    }
    .into()
}
