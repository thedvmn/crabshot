use anyhow::{Context as _, Result, bail};
use crabshot_core::geometry::Rect;
use wayland_client::{
    Connection, Dispatch, QueueHandle, WEnum,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{wl_output, wl_registry},
};
use wayland_protocols::xdg::xdg_output::zv1::client::{zxdg_output_manager_v1, zxdg_output_v1};

use crate::Monitor;

#[derive(Debug, Clone, Default)]
struct OutputInfo {
    name: String,
    logical_x: i32,
    logical_y: i32,
    logical_width: i32,
    logical_height: i32,
    transform: Option<wl_output::Transform>,
    mode: Option<(i32, i32)>,
}

impl OutputInfo {
    fn into_monitor(self) -> Monitor {
        let (w, h) = self.mode.unwrap_or_default();
        let rotated = matches!(
            self.transform,
            Some(
                wl_output::Transform::_90
                    | wl_output::Transform::_270
                    | wl_output::Transform::Flipped90
                    | wl_output::Transform::Flipped270
            )
        );
        let (physical_width, physical_height) = if rotated { (h, w) } else { (w, h) };
        Monitor {
            name: self.name,
            logical: Rect::new(
                self.logical_x as f32,
                self.logical_y as f32,
                self.logical_width as f32,
                self.logical_height as f32,
            ),
            physical_width: physical_width.max(0) as u32,
            physical_height: physical_height.max(0) as u32,
        }
    }
}

#[derive(Default)]
struct State {
    outputs: Vec<OutputInfo>,
}

/// Monitor layout from `xdg_output` (GPUI's own display bounds are wrong under fractional scaling).
pub fn monitors() -> Result<Vec<Monitor>> {
    let conn = Connection::connect_to_env().context("connecting to the Wayland compositor")?;
    let (globals, mut queue) =
        registry_queue_init::<State>(&conn).context("initialising the Wayland registry")?;
    let qh = queue.handle();

    let manager: zxdg_output_manager_v1::ZxdgOutputManagerV1 = globals
        .bind(&qh, 2..=3, ())
        .context("compositor does not provide zxdg_output_manager_v1")?;

    let mut state = State::default();
    let mut wl_outputs = Vec::new();
    for global in globals.contents().clone_list() {
        if global.interface == "wl_output" {
            let index = state.outputs.len();
            state.outputs.push(OutputInfo::default());
            let output: wl_output::WlOutput =
                globals
                    .registry()
                    .bind(global.name, global.version.min(4), &qh, index);
            manager.get_xdg_output(&output, &qh, index);
            wl_outputs.push(output);
        }
    }
    if wl_outputs.is_empty() {
        bail!("compositor advertises no wl_output");
    }

    queue.roundtrip(&mut state)?;
    queue.roundtrip(&mut state)?;

    Ok(state
        .outputs
        .into_iter()
        .map(OutputInfo::into_monitor)
        .collect())
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<zxdg_output_manager_v1::ZxdgOutputManagerV1, ()> for State {
    fn event(
        _: &mut Self,
        _: &zxdg_output_manager_v1::ZxdgOutputManagerV1,
        _: zxdg_output_manager_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<wl_output::WlOutput, usize> for State {
    fn event(
        state: &mut Self,
        _: &wl_output::WlOutput,
        event: wl_output::Event,
        index: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let info = &mut state.outputs[*index];
        match event {
            wl_output::Event::Name { name } => info.name = name,
            wl_output::Event::Geometry {
                transform: WEnum::Value(transform),
                ..
            } => info.transform = Some(transform),
            wl_output::Event::Mode {
                flags: WEnum::Value(flags),
                width,
                height,
                ..
            } if flags.contains(wl_output::Mode::Current) => info.mode = Some((width, height)),
            _ => {}
        }
    }
}

impl Dispatch<zxdg_output_v1::ZxdgOutputV1, usize> for State {
    fn event(
        state: &mut Self,
        _: &zxdg_output_v1::ZxdgOutputV1,
        event: zxdg_output_v1::Event,
        index: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let info = &mut state.outputs[*index];
        match event {
            zxdg_output_v1::Event::LogicalPosition { x, y } => {
                info.logical_x = x;
                info.logical_y = y;
            }
            zxdg_output_v1::Event::LogicalSize { width, height } => {
                info.logical_width = width;
                info.logical_height = height;
            }
            zxdg_output_v1::Event::Name { name } if info.name.is_empty() => info.name = name,
            _ => {}
        }
    }
}
