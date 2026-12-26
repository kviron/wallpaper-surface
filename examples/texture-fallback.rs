//! Local synthetic CPU-reference fixtures for the browser compressed/fallback test.
use wallpaper_surface_sdk::texture::{TextureAsset, TextureBudget};
fn main() {
    let blocks: &[(&str, u32, &[u8], [u8; 4])] = &[
        ("bc1-rgba", 7, &[0, 248, 0, 0, 0, 0, 0, 0], [255, 0, 0, 255]),
        (
            "bc2-rgba",
            6,
            &[
                136, 136, 136, 136, 136, 136, 136, 136, 224, 7, 0, 0, 0, 0, 0, 0,
            ],
            [0, 255, 0, 136],
        ),
        (
            "bc3-rgba",
            4,
            &[255, 0, 0, 0, 0, 0, 0, 0, 31, 0, 0, 0, 0, 0, 0, 0],
            [0, 0, 255, 255],
        ),
        (
            "bc1-rgba",
            7,
            &[0, 0, 255, 255, 255, 255, 255, 255],
            [0, 0, 0, 0],
        ),
    ];
    print!("[");
    for (i, (format, code, encoded, expected)) in blocks.iter().enumerate() {
        let mut bytes = b"TEXV0005\0TEXI0001\0".to_vec();
        for word in [*code, 0, 4, 4, 4, 4, 0] {
            bytes.extend_from_slice(&word.to_le_bytes());
        }
        bytes.extend_from_slice(b"TEXB0001\0");
        for word in [1u32, 1, 4, 4, encoded.len() as u32] {
            bytes.extend_from_slice(&word.to_le_bytes());
        }
        bytes.extend_from_slice(encoded);
        let image = TextureAsset::parse(&bytes, TextureBudget { rgba_bytes: 64 }).unwrap();
        let decoded = image.to_resource(i as u64).unwrap().pixels;
        assert_eq!(decoded, expected.repeat(16));
        if i != 0 {
            print!(",");
        }
        print!(
            "{{\"format\":\"{format}\",\"blocks\":{:?},\"rgba\":{:?},\"expected\":{:?}}}",
            encoded, decoded, expected
        );
    }
    println!("]");
}
