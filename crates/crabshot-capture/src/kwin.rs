use std::{collections::HashMap, io::Read as _, os::fd::AsFd as _};

use anyhow::{Context as _, Result, bail, ensure};
use zbus::{
    blocking::{Connection, Proxy},
    zvariant::{Fd, OwnedValue, Value},
};

use crate::{Backend, Monitor, MonitorCapture};

const SERVICE: &str = "org.kde.KWin.ScreenShot2";
const PATH: &str = "/org/kde/KWin/ScreenShot2";

pub struct KWin {
    conn: Connection,
}

impl KWin {
    pub fn probe() -> Option<Self> {
        let conn = Connection::session().ok()?;
        let version: u32 = proxy(&conn).ok()?.get_property("Version").ok()?;
        log::info!("using KWin ScreenShot2 v{version}");
        Some(Self { conn })
    }
}

impl Backend for KWin {
    fn name(&self) -> &'static str {
        "kwin"
    }

    fn capture(&self, monitors: &[Monitor]) -> Result<Vec<MonitorCapture>> {
        std::thread::scope(|scope| {
            let handles: Vec<_> = monitors
                .iter()
                .map(|m| scope.spawn(move || capture_screen(&self.conn, m)))
                .collect();
            handles
                .into_iter()
                .map(|h| h.join().expect("capture thread panicked"))
                .collect()
        })
    }
}

fn proxy(conn: &Connection) -> Result<Proxy<'static>> {
    Ok(Proxy::new(conn, SERVICE, PATH, SERVICE)?)
}

fn capture_screen(conn: &Connection, monitor: &Monitor) -> Result<MonitorCapture> {
    let (mut reader, writer) = std::io::pipe()?;
    let options: HashMap<&str, Value> = HashMap::from([
        ("native-resolution", Value::from(true)),
        ("include-cursor", Value::from(false)),
    ]);
    let results: HashMap<String, OwnedValue> = proxy(conn)?
        .call(
            "CaptureScreen",
            &(monitor.name.as_str(), options, Fd::from(writer.as_fd())),
        )
        .with_context(|| format!("KWin CaptureScreen({})", monitor.name))?;
    // KWin writes through its own dup of the pipe; ours must close for the read to end.
    drop(writer);
    let mut data = Vec::new();
    reader.read_to_end(&mut data)?;

    let width: u32 = get(&results, "width")?;
    let height: u32 = get(&results, "height")?;
    let stride: u32 = get(&results, "stride")?;
    let format: u32 = get(&results, "format")?;
    if (width, height) != (monitor.physical_width, monitor.physical_height) {
        log::warn!(
            "{}: KWin returned {width}×{height}, expected {}×{}",
            monitor.name,
            monitor.physical_width,
            monitor.physical_height
        );
    }
    Ok(MonitorCapture {
        monitor: monitor.clone(),
        width,
        height,
        rgba: to_rgba(&data, width, height, stride, format)?,
    })
}

fn get<T>(results: &HashMap<String, OwnedValue>, key: &str) -> Result<T>
where
    T: TryFrom<OwnedValue>,
    T::Error: std::error::Error + Send + Sync + 'static,
{
    let value = results
        .get(key)
        .with_context(|| format!("KWin result is missing {key:?}"))?;
    Ok(T::try_from(value.try_clone()?)?)
}

/// Converts the `QImage::Format` values KWin produces into straight RGBA.
fn to_rgba(data: &[u8], width: u32, height: u32, stride: u32, format: u32) -> Result<Vec<u8>> {
    let (w, h, stride) = (width as usize, height as usize, stride as usize);
    ensure!(
        data.len() >= stride * h,
        "short read: {} < {}",
        data.len(),
        stride * h
    );
    let bpp = match format {
        4 | 5 | 6 | 16 | 17 | 18 => 4,
        13 | 29 => 3,
        other => bail!("unsupported QImage::Format {other}"),
    };
    let mut out = Vec::with_capacity(w * h * 4);
    for row in data.chunks_exact(stride).take(h) {
        for p in row[..w * bpp].chunks_exact(bpp) {
            let [r, g, b, a] = match format {
                // 0xAARRGGBB words, little-endian.
                4 => [p[2], p[1], p[0], 255],
                5 | 6 => [p[2], p[1], p[0], p[3]],
                16 => [p[0], p[1], p[2], 255],
                17 | 18 => [p[0], p[1], p[2], p[3]],
                13 => [p[0], p[1], p[2], 255],
                _ => [p[2], p[1], p[0], 255],
            };
            let unpremultiply = |v: u8| {
                if matches!(format, 6 | 18) && a != 0 && a != 255 {
                    ((v as u32 * 255 + a as u32 / 2) / a as u32).min(255) as u8
                } else {
                    v
                }
            };
            out.extend_from_slice(&[unpremultiply(r), unpremultiply(g), unpremultiply(b), a]);
        }
    }
    Ok(out)
}
