use tiny_skia::Pixmap;

pub fn encode_png(pixmap: &Pixmap) -> Result<Vec<u8>, Box<dyn std::error::Error + Send + Sync>> {
    Ok(pixmap.encode_png()?)
}

/// Straight (non-premultiplied) RGBA bytes, row-major.
pub fn to_rgba(pixmap: Pixmap) -> Vec<u8> {
    pixmap.take_demultiplied()
}
