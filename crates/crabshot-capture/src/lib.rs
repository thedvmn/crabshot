#[cfg(target_os = "linux")]
mod kwin;
#[cfg(target_os = "linux")]
mod portal;
#[cfg(target_os = "linux")]
mod wayland;
#[cfg(windows)]
mod windows;

use anyhow::{Context as _, Result, bail, ensure};
use crabshot_core::{
    geometry::Rect,
    render::{Backdrop, Tile},
};

#[cfg(target_os = "linux")]
pub use wayland::monitors;
#[cfg(windows)]
pub use windows::monitors;

#[derive(Clone, Debug, PartialEq)]
pub struct Monitor {
    /// Connector name, e.g. `DP-1`; on Windows the GDI device name, e.g. `\\.\DISPLAY1`.
    pub name: String,
    /// Position and size in the compositor's global logical space. Windows has no such
    /// space; see `windows::monitors` for how one is made.
    pub logical: Rect,
    pub physical_width: u32,
    pub physical_height: u32,
}

impl Monitor {
    pub fn scale(&self) -> f32 {
        if self.logical.size.width > 0.0 {
            self.physical_width as f32 / self.logical.size.width
        } else {
            1.0
        }
    }
}

pub struct MonitorCapture {
    pub monitor: Monitor,
    pub width: u32,
    pub height: u32,
    /// Straight RGBA, row-major, `width * height * 4` bytes.
    pub rgba: Vec<u8>,
}

pub struct CaptureSet {
    pub captures: Vec<MonitorCapture>,
}

impl CaptureSet {
    /// Canvas pixels per logical pixel: the highest monitor scale, so nothing is downsampled.
    pub fn canvas_scale(&self) -> f32 {
        self.captures
            .iter()
            .map(|c| c.monitor.scale())
            .fold(1.0, f32::max)
    }

    pub fn backdrop(&self) -> Backdrop {
        let scale = self.canvas_scale();
        Backdrop::new(
            self.captures
                .iter()
                .filter_map(|c| {
                    Tile::from_rgba(
                        c.monitor.logical.scale(scale),
                        c.width,
                        c.height,
                        c.rgba.clone(),
                    )
                })
                .collect(),
        )
    }
}

pub trait Backend: Send + Sync {
    fn name(&self) -> &'static str;
    fn capture(&self, monitors: &[Monitor]) -> Result<Vec<MonitorCapture>>;
}

/// A specific backend by name: `kwin` or `portal` on Linux, `gdi` on Windows.
pub fn backend(name: &str) -> Result<Box<dyn Backend>> {
    match name {
        #[cfg(windows)]
        "gdi" => Ok(Box::new(windows::Gdi)),
        #[cfg(target_os = "linux")]
        "kwin" => kwin::KWin::probe()
            .map(|b| Box::new(b) as Box<dyn Backend>)
            .context("the KWin capture backend is not available"),
        #[cfg(target_os = "linux")]
        "portal" => portal::Portal::probe()
            .map(|b| Box::new(b) as Box<dyn Backend>)
            .context("the Screenshot portal is not available"),
        other => bail!("unknown capture backend {other:?}"),
    }
}

/// Picks a capture backend: a compositor-specific fast path when one is available,
/// otherwise the generic portal. `CRABSHOT_CAPTURE_BACKEND` forces one by name.
pub fn detect() -> Result<Box<dyn Backend>> {
    match std::env::var("CRABSHOT_CAPTURE_BACKEND") {
        Ok(name) => backend(&name),
        #[cfg(target_os = "linux")]
        Err(_) => backend("kwin").or_else(|_| backend("portal")).context(
            "no way to capture the screen: neither KWin nor the Screenshot portal responded",
        ),
        #[cfg(windows)]
        Err(_) => backend("gdi"),
    }
}

/// Cuts one image of the whole desktop into per-monitor captures, as backends that can
/// only capture everything at once need.
///
/// The image is assumed to cover the bounding box of all monitors uniformly. That holds
/// when every monitor has the same scale; with mixed scales how a compositor stitches is
/// its own business, and the pieces are then only approximately aligned.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn split_desktop_image(
    width: u32,
    height: u32,
    rgba: &[u8],
    monitors: &[Monitor],
) -> Result<Vec<MonitorCapture>> {
    ensure!(
        rgba.len() == width as usize * height as usize * 4,
        "image data does not match {width}×{height}"
    );
    let desktop = monitors
        .iter()
        .map(|m| m.logical)
        .reduce(|a, b| a.union(&b))
        .context("no monitors")?;
    ensure!(
        !desktop.is_empty() && width > 0 && height > 0,
        "empty desktop"
    );
    let kx = width as f32 / desktop.size.width;
    let ky = height as f32 / desktop.size.height;

    monitors
        .iter()
        .map(|monitor| {
            let m = monitor.logical;
            let x = (((m.left() - desktop.left()) * kx).round() as u32).min(width);
            let y = (((m.top() - desktop.top()) * ky).round() as u32).min(height);
            let w = ((m.size.width * kx).round() as u32).min(width - x);
            let h = ((m.size.height * ky).round() as u32).min(height - y);
            ensure!(
                w > 0 && h > 0,
                "monitor {} lies outside the image",
                monitor.name
            );
            let mut piece = Vec::with_capacity(w as usize * h as usize * 4);
            for row in y..y + h {
                let start = (row as usize * width as usize + x as usize) * 4;
                piece.extend_from_slice(&rgba[start..start + w as usize * 4]);
            }
            Ok(MonitorCapture {
                monitor: monitor.clone(),
                width: w,
                height: h,
                rgba: piece,
            })
        })
        .collect()
}

pub fn capture_all(backend: &dyn Backend) -> Result<CaptureSet> {
    let monitors = monitors()?;
    Ok(CaptureSet {
        captures: backend.capture(&monitors)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn monitor(name: &str, logical: Rect, scale: u32) -> Monitor {
        Monitor {
            name: name.into(),
            logical,
            physical_width: logical.size.width as u32 * scale,
            physical_height: logical.size.height as u32 * scale,
        }
    }

    /// An image whose pixel at (x, y) is [x, y, 0, 255].
    fn gradient(width: u32, height: u32) -> Vec<u8> {
        (0..height)
            .flat_map(|y| (0..width).flat_map(move |x| [x as u8, y as u8, 0, 255]))
            .collect()
    }

    #[test]
    fn side_by_side_monitors_get_their_own_halves() {
        let monitors = [
            monitor("right", Rect::new(8.0, 0.0, 8.0, 4.0), 1),
            monitor("left", Rect::new(0.0, 0.0, 8.0, 4.0), 1),
        ];
        let pieces = split_desktop_image(16, 4, &gradient(16, 4), &monitors).unwrap();
        assert_eq!((pieces[0].width, pieces[0].height), (8, 4));
        assert_eq!(pieces[0].rgba[..4], [8, 0, 0, 255]);
        assert_eq!(pieces[1].rgba[..4], [0, 0, 0, 255]);
        assert_eq!(pieces[1].rgba[pieces[1].rgba.len() - 4..], [7, 3, 0, 255]);
    }

    #[test]
    fn a_scaled_desktop_image_is_split_at_its_own_resolution() {
        let monitors = [
            monitor("a", Rect::new(0.0, 0.0, 8.0, 4.0), 2),
            monitor("b", Rect::new(8.0, 0.0, 8.0, 4.0), 2),
        ];
        let pieces = split_desktop_image(32, 8, &gradient(32, 8), &monitors).unwrap();
        assert_eq!((pieces[1].width, pieces[1].height), (16, 8));
        assert_eq!(pieces[1].rgba[..4], [16, 0, 0, 255]);
    }

    #[test]
    fn offset_layouts_use_the_bounding_box_origin() {
        // The second monitor sits below and to the right; the desktop starts at (-4, 0).
        let monitors = [
            monitor("a", Rect::new(-4.0, 0.0, 4.0, 4.0), 1),
            monitor("b", Rect::new(0.0, 4.0, 6.0, 2.0), 1),
        ];
        let pieces = split_desktop_image(10, 6, &gradient(10, 6), &monitors).unwrap();
        assert_eq!(pieces[0].rgba[..4], [0, 0, 0, 255]);
        assert_eq!((pieces[1].width, pieces[1].height), (6, 2));
        assert_eq!(pieces[1].rgba[..4], [4, 4, 0, 255]);
    }

    #[test]
    fn mismatched_data_is_rejected() {
        let monitors = [monitor("a", Rect::new(0.0, 0.0, 4.0, 4.0), 1)];
        assert!(split_desktop_image(4, 4, &[0; 10], &monitors).is_err());
        assert!(split_desktop_image(4, 4, &gradient(4, 4), &[]).is_err());
    }
}
