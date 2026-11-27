//! Captures with two backends and reports how closely they agree, per monitor.
//! `cargo run --release -p crabshot-capture --example compare_backends [reference] [candidate]`

use std::time::Instant;

use anyhow::Result;
use crabshot_capture::{backend, monitors};

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let reference = args.next().unwrap_or_else(|| "kwin".into());
    let candidate = args.next().unwrap_or_else(|| "portal".into());
    let monitors = monitors()?;

    let capture = |name: &str| {
        let backend = backend(name)?;
        let started = Instant::now();
        let captures = backend.capture(&monitors)?;
        println!(
            "{name}: {} monitor(s) in {:?}",
            captures.len(),
            started.elapsed()
        );
        anyhow::Ok(captures)
    };
    let (a, b) = (capture(&reference)?, capture(&candidate)?);

    for (a, b) in a.iter().zip(&b) {
        if (a.width, a.height) != (b.width, b.height) {
            println!(
                "{}: sizes differ, {reference} {}×{} vs {candidate} {}×{}",
                a.monitor.name, a.width, a.height, b.width, b.height
            );
            continue;
        }
        let pixels = (a.width * a.height) as usize;
        let (mut different, mut total, mut largest) = (0usize, 0u64, 0u8);
        for (p, q) in a
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .zip(b.rgba.as_chunks::<4>().0)
        {
            let d = (0..3).map(|c| p[c].abs_diff(q[c])).max().unwrap_or(0);
            different += usize::from(d > 0);
            total += d as u64;
            largest = largest.max(d);
        }
        println!(
            "{}: {}×{}, {:.3}% identical, mean difference {:.2}/255, largest {largest}",
            a.monitor.name,
            a.width,
            a.height,
            (pixels - different) as f64 / pixels as f64 * 100.0,
            total as f64 / pixels as f64,
        );
    }
    Ok(())
}
