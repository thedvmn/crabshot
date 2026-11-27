use std::time::Instant;

use crabshot_core::{
    document::{
        Color, Document, LineStyle, Outline, ShapeKind, StepShape, StepStyle, Stroke, TextStyle,
    },
    export,
    geometry::{Point, Rect},
    render::{Backdrop, PixelRect, Renderer, Tile},
};

const RED: Color = Color::rgb(0xef4444);
const SKY: Color = Color::rgb(0x0ea5e9);
const WHITE: Color = Color::rgb(0xffffff);
const INK: Color = Color::rgb(0x1c1917);

fn text(
    r: &mut Renderer,
    at: Point,
    content: &str,
    size: f32,
    color: Color,
    bg: Option<Color>,
) -> ShapeKind {
    let style = TextStyle {
        color,
        font_size: size,
        background: bg,
    };
    ShapeKind::Text {
        origin: at,
        extent: r.measure_text(content, &style),
        content: content.into(),
        style,
    }
}

fn step(x: f32, y: f32) -> ShapeKind {
    ShapeKind::Step {
        center: Point::new(x, y),
        style: StepStyle {
            diameter: 32.0,
            fill: RED,
            text: WHITE,
            shape: StepShape::Circle,
        },
    }
}

fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let t = Instant::now();
    let mut r = Renderer::new();
    println!("font system ready in {:?}", t.elapsed());

    let (w, h) = (900u32, 520u32);
    let canvas = Rect::new(0.0, 0.0, w as f32, h as f32);
    let paper = Backdrop::new(vec![
        Tile::from_rgba(
            canvas,
            w,
            h,
            [0xfa, 0xfa, 0xf9, 0xff].repeat((w * h) as usize),
        )
        .unwrap(),
    ]);
    let mut screen = Document::new();
    screen.set_selection(Some(canvas));
    let lines = [
        "Invoice #20431 — due 2026-12-01",
        "Account holder: Jane Example",
        "IBAN: XX12 3456 7890 1234 5678 90",
        "Password: hunter2-correct-horse",
        "Total: 1,234.56 EUR",
    ];
    for (i, line) in lines.iter().enumerate() {
        let shape = text(
            &mut r,
            Point::new(60.0, 60.0 + i as f32 * 48.0),
            line,
            26.0,
            INK,
            None,
        );
        screen.add(shape);
    }
    let screen_px = r.render(&screen, &paper).unwrap();
    let backdrop = Backdrop::new(vec![Tile {
        bounds: canvas,
        pixmap: screen_px,
    }]);

    let mut doc = Document::new();
    doc.set_selection(Some(Rect::new(20.0, 20.0, 860.0, 480.0)));
    let stroke = Some(Stroke {
        color: RED,
        width: 4.0,
    });
    doc.add(ShapeKind::Rect {
        rect: Rect::new(50.0, 50.0, 470.0, 46.0),
        outline: Outline { stroke, fill: None },
    });
    doc.add(ShapeKind::Blur {
        rect: Rect::new(50.0, 100.0, 460.0, 44.0),
        radius: 6.0,
    });
    doc.add(ShapeKind::Obfuscate {
        rect: Rect::new(50.0, 150.0, 520.0, 90.0),
        block_size: 10.0,
        seed: 7,
    });
    doc.add(ShapeKind::Ellipse {
        rect: Rect::new(40.0, 242.0, 330.0, 58.0),
        outline: Outline {
            stroke: Some(Stroke {
                color: SKY,
                width: 3.0,
            }),
            fill: None,
        },
    });
    doc.add(ShapeKind::Line {
        from: Point::new(700.0, 420.0),
        to: Point::new(390.0, 272.0),
        style: LineStyle {
            stroke: Stroke {
                color: RED,
                width: 5.0,
            },
            dashed: false,
            arrow_start: false,
            arrow_end: true,
        },
    });
    doc.add(ShapeKind::Line {
        from: Point::new(600.0, 120.0),
        to: Point::new(840.0, 120.0),
        style: LineStyle {
            stroke: Stroke {
                color: SKY,
                width: 3.0,
            },
            dashed: true,
            arrow_start: true,
            arrow_end: true,
        },
    });
    let label = text(
        &mut r,
        Point::new(600.0, 430.0),
        "Check this total",
        22.0,
        WHITE,
        Some(RED),
    );
    doc.add(label);
    doc.add(ShapeKind::Rect {
        rect: Rect::new(600.0, 200.0, 120.0, 70.0),
        outline: Outline {
            stroke,
            fill: Some(Color { a: 0x55, ..SKY }),
        },
    });
    let s1 = doc.add(step(30.0, 72.0));
    let removed = doc.add(step(30.0, 122.0));
    doc.add(step(30.0, 270.0));
    doc.add(step(30.0, 360.0));
    doc.remove(removed);

    let t = Instant::now();
    let out = r.render(&doc, &backdrop).unwrap();
    println!(
        "rendered {}×{} with {} shapes in {:?} (step {:?} is #{:?})",
        out.width(),
        out.height(),
        doc.shapes().len(),
        t.elapsed(),
        s1,
        doc.step_number(s1)
    );

    let region = PixelRect::enclosing(&doc.selection().unwrap()).unwrap();
    let t = Instant::now();
    let mut partial = backdrop.render(region);
    r.draw_shapes(&mut partial, region, &doc, doc.shapes());
    println!("backdrop + all shapes again: {:?}", t.elapsed());

    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/render-demo.png");
    std::fs::write(&path, export::encode_png(&out)?)?;
    println!("wrote {}", path.canonicalize()?.display());
    Ok(())
}
