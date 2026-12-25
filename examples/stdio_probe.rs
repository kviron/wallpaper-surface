use std::io::{BufRead, Write};
use wallpaper_surface_sdk::{Completion, Extent, ImageGrade, Surface, cover_rgba_into};

/// Disposable host interoperability probe, not an IPC protocol for deployment.
/// The line contains a handful of synthetic bytes, not a bulk image codec.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let source = Extent::new(4, 2)?;
    let pixels: Vec<u8> = [10, 20, 30, 40, 50, 60, 70, 80]
        .into_iter()
        .flat_map(|v| [v, v, v, 255])
        .collect();
    let mut replies = std::io::stdin().lock().lines();
    let surface = Surface::new(Extent::new(2, 2)?);
    let mut generation = surface.generation()?;
    for (target, brightness) in [
        (Extent::new(2, 2)?, 0),
        (Extent::new(4, 2)?, 0),
        (Extent::new(4, 2)?, -500),
    ] {
        if target != generation.extent() {
            generation = surface.resize(target)?;
        }
        let mut frame = vec![0; target.byte_len()];
        cover_rgba_into(source, &pixels, target, &mut frame)?;
        ImageGrade::new(brightness, 1000, 1000)?.apply_rgba8(&mut frame)?;
        surface.publish(&generation, &frame)?;
        let lease = surface.acquire()?.ok_or("missing frame")?;
        let id = lease.id();
        println!(
            "{} {} {} {} {:?}",
            id.generation,
            id.sequence,
            target.width(),
            target.height(),
            lease.pixels()
        );
        std::io::stdout().flush()?;
        let answer = replies
            .next()
            .ok_or("host closed without acknowledgement")??;
        if answer != format!("presented {} {}", id.generation, id.sequence) {
            return Err("unmatched presentation acknowledgement".into());
        }
        if lease.acknowledge()? != Completion::Presented {
            return Err("stale lease".into());
        }
    }
    surface.close()?;
    Ok(())
}
