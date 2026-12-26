//! Converts the original synthetic V1 atlas fixture to equivalent V2/V3
//! wire records; not a production parser or copied external fixture.
pub fn modernize_v1(v1: &[u8], version: u8, width: u32, height: u32) -> Vec<u8> {
    assert!(matches!(version, 2 | 3));
    let tag = v1
        .windows(9)
        .rposition(|w| w == b"TEXS0001\0")
        .expect("original fixture tag");
    let count = u32::from_le_bytes(v1[tag + 9..tag + 13].try_into().unwrap());
    let mut out = v1[..tag].to_vec();
    out.extend_from_slice(if version == 2 {
        b"TEXS0002\0"
    } else {
        b"TEXS0003\0"
    });
    out.extend_from_slice(&count.to_le_bytes());
    if version == 3 {
        out.extend_from_slice(&width.to_le_bytes());
        out.extend_from_slice(&height.to_le_bytes());
    }
    let (records, remainder) = v1[tag + 13..].as_chunks::<32>();
    assert!(remainder.is_empty());
    for record in records {
        out.extend_from_slice(&record[..8]);
        for p in record[8..].as_chunks::<4>().0 {
            let n = i32::from_le_bytes(*p);
            out.extend_from_slice(&(n as f32).to_bits().to_le_bytes());
        }
    }
    out
}
