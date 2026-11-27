use resvg::{tiny_skia, usvg};

const SVG: &[u8] = include_bytes!("../assets/icon.svg");

/// The app icon rendered at `size`×`size`, premultiplied RGBA.
pub fn render(size: u32) -> Option<tiny_skia::Pixmap> {
    let tree = usvg::Tree::from_data(SVG, &usvg::Options::default())
        .inspect_err(|err| log::warn!("the bundled icon failed to parse: {err}"))
        .ok()?;
    let mut pixmap = tiny_skia::Pixmap::new(size, size)?;
    let scale = size as f32 / tree.size().width().max(tree.size().height());
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    Some(pixmap)
}
