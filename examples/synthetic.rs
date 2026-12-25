use wallpaper_surface_sdk::{Completion, Extent, Surface, cover_rgba_into};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Synthetic 4x2 image: one grayscale level per source pixel.
    let values = [10, 20, 30, 40, 50, 60, 70, 80];
    let source: Vec<u8> = values.into_iter().flat_map(|v| [v, v, v, 255]).collect();
    let source_extent = Extent::new(4, 2)?;
    let surface = Surface::new(Extent::new(2, 2)?);
    let mut g = surface.generation()?;
    let mut buffer = vec![0; g.extent().byte_len()];
    for target in [Extent::new(2, 2)?, Extent::new(4, 2)?] {
        if target != g.extent() {
            g = surface.resize(target)?;
            buffer.resize(target.byte_len(), 0);
        }
        cover_rgba_into(source_extent, &source, target, &mut buffer)?;
        surface.publish(&g, &buffer)?;
        let frame = surface.acquire()?.expect("synthetic latest frame");
        let sampled: Vec<u8> = frame
            .pixels()
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| p[0])
            .collect();
        println!(
            "{}x{} {:?}: {:?}",
            target.width(),
            target.height(),
            frame.id(),
            sampled
        );
        let expected: &[u8] = if target.width() == 2 {
            &[20, 30, 60, 70]
        } else {
            &values
        };
        assert_eq!(sampled, expected);
        assert_eq!(frame.acknowledge()?, Completion::Presented);
    }
    Ok(())
}
