//! Times the CPU work behind one blur/obfuscate tile at various sizes.
//! `cargo run --release -p crabshot-core --example preview_cost`

use std::time::Instant;

use crabshot_core::{
    document::{Document, ShapeKind},
    geometry::Rect,
    render::{Backdrop, Quality, Renderer, Tile, effect_plan},
};

fn time<T>(runs: u32, mut f: impl FnMut() -> T) -> f64 {
    let started = Instant::now();
    for _ in 0..runs {
        std::hint::black_box(f());
    }
    started.elapsed().as_secs_f64() * 1000.0 / runs as f64
}

fn main() {
    let mut renderer = Renderer::new();
    let (w, h) = (1920u32, 1080u32);
    let canvas = Rect::new(0.0, 0.0, w as f32, h as f32);
    let rgba: Vec<u8> = (0..w * h)
        .flat_map(|i| {
            [
                (i % 251) as u8,
                (i / 7 % 241) as u8,
                (i / 13 % 239) as u8,
                255,
            ]
        })
        .collect();
    let backdrop = Backdrop::new(vec![Tile::from_rgba(canvas, w, h, rgba).unwrap()]);

    println!("{:<34} {:>9} {:>9}", "tile", "exact", "draft");
    for (label, rect) in [
        ("400×300", Rect::new(100.0, 100.0, 400.0, 300.0)),
        ("1920×1080 (full monitor)", canvas),
    ] {
        for (name, kind) in [
            ("blur r=3", ShapeKind::Blur { rect, radius: 3.0 }),
            ("blur r=6", ShapeKind::Blur { rect, radius: 6.0 }),
            ("blur r=12", ShapeKind::Blur { rect, radius: 12.0 }),
            (
                "obfuscate b=10",
                ShapeKind::Obfuscate {
                    rect,
                    block_size: 10.0,
                    seed: 1,
                },
            ),
        ] {
            let mut doc = Document::new();
            doc.set_selection(Some(canvas));
            let id = doc.add(kind);
            let plan = effect_plan(&doc, id).unwrap();
            let mut run = |quality| {
                time(8, || {
                    renderer
                        .render_effect(&doc, &backdrop, &plan, quality)
                        .unwrap()
                        .pixmap
                        .width()
                })
            };
            let (exact, draft) = (run(Quality::Exact), run(Quality::Draft));
            println!(
                "{:<34} {exact:>7.2}ms {draft:>7.2}ms",
                format!("{label} {name}")
            );
        }
    }
}
