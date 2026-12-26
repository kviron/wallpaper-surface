use std::io::{self, Cursor, Read};
use wallpaper_surface_sdk::package::*;

fn budget() -> IndexBudget {
    IndexBudget {
        entries: 128,
        path_bytes: 1024,
        index_bytes: 64 * 1024,
    }
}
fn header(tag: &[u8; 8], entries: &[(&[u8], u32, u32)]) -> Vec<u8> {
    let mut data = Vec::new();
    data.extend_from_slice(&8u32.to_le_bytes());
    data.extend_from_slice(tag);
    data.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    for (name, offset, len) in entries {
        data.extend_from_slice(&(name.len() as u32).to_le_bytes());
        data.extend_from_slice(name);
        data.extend_from_slice(&offset.to_le_bytes());
        data.extend_from_slice(&len.to_le_bytes());
    }
    data
}
fn container(tag: &[u8; 8], entries: &[(&[u8], u32, u32)], payload: &[u8]) -> Vec<u8> {
    let mut data = header(tag, entries);
    data.extend_from_slice(payload);
    data
}
fn expect_error(data: &[u8], err: PackageError) {
    assert!(matches!(Package::open(data,budget()),Err(e) if e==err));
}
#[test]
fn exact_versions_relative_offsets_and_borrowed_payload() {
    let description = b"{\"synthetic\":true}";
    let mut payload = vec![11, 22, 33, 44];
    payload.extend_from_slice(description);
    let entries: [(&[u8], u32, u32); 3] = [
        (b"scene.json", 4, description.len() as u32),
        (b"textures/sample.tex", 0, 4),
        (b"empty", (4 + description.len()) as u32, 0),
    ];
    for (version, tag) in [
        (PackageVersion::V0001, b"PKGV0001"),
        (PackageVersion::V0002, b"PKGV0002"),
        (PackageVersion::V0007, b"PKGV0007"),
        (PackageVersion::V0008, b"PKGV0008"),
        (PackageVersion::V0020, b"PKGV0020"),
    ] {
        let bytes = container(tag, &entries, &payload);
        let pack = Package::open(&bytes, budget()).unwrap();
        assert_eq!(pack.index().version(), version);
        assert_eq!(
            pack.index().payload_offset() as usize,
            header(tag, &entries).len()
        );
        assert_eq!(pack.index().archive_len() as usize, bytes.len());
        assert_eq!(pack.asset("scene.json"), Some(description.as_slice()));
        assert_eq!(
            pack.asset("textures/sample.tex"),
            Some(&[11, 22, 33, 44][..])
        );
        assert_eq!(pack.asset("empty"), Some(&[][..]));
        assert_eq!(pack.asset("SCENE.JSON"), None, "lookup is exact");
        let span = pack.index().entry("scene.json").unwrap().span();
        assert_eq!(
            pack.asset("scene.json").unwrap().as_ptr(),
            bytes[span.offset as usize..].as_ptr()
        );
        assert_eq!(
            pack.index()
                .entries()
                .iter()
                .map(Entry::path)
                .collect::<Vec<_>>(),
            ["empty", "scene.json", "textures/sample.tex"]
        );
    }
}
#[test]
fn malformed_header_unknown_versions_and_truncated_index() {
    let bytes = container(b"PKGV0001", &[(b"x", 0, 1)], &[1]);
    for n in 0..header(b"PKGV0001", &[(b"x", 0, 1)]).len() {
        expect_error(&bytes[..n], PackageError::Truncated);
    }
    expect_error(
        &container(b"PKGV0012", &[], &[]),
        PackageError::UnsupportedVersion,
    );
    expect_error(
        &container(b"PKGV9999", &[], &[]),
        PackageError::UnsupportedVersion,
    );
    expect_error(
        &container(b"PKGV00x2", &[], &[]),
        PackageError::InvalidHeader,
    );
    expect_error(
        &container(b"MPKG0001", &[], &[]),
        PackageError::InvalidHeader,
    );
    let mut wrong = bytes.clone();
    wrong[0] = 9;
    expect_error(&wrong, PackageError::InvalidHeader);
}
#[test]
fn names_never_traverse_or_create_ambiguous_aliases() {
    for invalid in [
        b"".as_slice(),
        b"/x",
        b"../x",
        b"x/../y",
        b"./x",
        b"x/./y",
        b"x//y",
        b"x/",
        b"x\\y",
        b"\\server\\file",
        b"C:/a",
        b"x:y",
        b"a\0b",
        b"line\npath",
        b"trailing.",
        b"trailing /x",
        b"\xff",
    ] {
        expect_error(
            &container(b"PKGV0001", &[(invalid, 0, 0)], &[]),
            PackageError::InvalidPath,
        );
    }
    for second in [b"same/path".as_slice(), b"SAME/path"] {
        expect_error(
            &container(
                b"PKGV0001",
                &[(b"same/path", 0, 1), (second, 1, 1)],
                &[1, 2],
            ),
            PackageError::DuplicatePath,
        );
    }
    let unicode = "images/кириллица.png";
    let data = container(b"PKGV0001", &[(unicode.as_bytes(), 0, 1)], &[23]);
    assert_eq!(
        Package::open(&data, budget()).unwrap().asset(unicode),
        Some(&[23][..])
    );
}
#[test]
fn payload_out_of_range_alias_and_overlap_rejected() {
    expect_error(
        &container(b"PKGV0002", &[(b"a", 1, 2)], &[0, 1]),
        PackageError::InvalidSpan,
    );
    expect_error(
        &container(b"PKGV0002", &[(b"a", u32::MAX, u32::MAX)], &[]),
        PackageError::InvalidSpan,
    );
    expect_error(
        &container(b"PKGV0002", &[(b"a", 2, 0)], &[1]),
        PackageError::InvalidSpan,
    );
    for entries in [
        [(b"a".as_slice(), 0, 2), (b"b".as_slice(), 1, 2)],
        [(b"a".as_slice(), 0, 2), (b"b".as_slice(), 0, 2)],
        [(b"a".as_slice(), 1, 2), (b"b".as_slice(), 0, 2)],
    ] {
        expect_error(
            &container(b"PKGV0002", &entries, &[1, 2, 3]),
            PackageError::OverlappingPayloads,
        );
    }
    let data = container(
        b"PKGV0002",
        &[(b"a", 0, 2), (b"b", 1, 0), (b"c", 2, 1), (b"d", 4, 1)],
        &[1, 2, 3, 4, 5, 6],
    );
    let p = Package::open(&data, budget()).unwrap();
    assert_eq!(p.asset("b"), Some(&[][..]));
    assert_eq!(p.asset("d"), Some(&[5][..]));
}
#[test]
fn metadata_grants_and_short_reads_are_enforced() {
    let bytes = container(b"PKGV0001", &[(b"abc", 0, 1)], &[1]);
    for limits in [
        IndexBudget {
            entries: 0,
            ..budget()
        },
        IndexBudget {
            path_bytes: 2,
            ..budget()
        },
        IndexBudget {
            index_bytes: 30,
            ..budget()
        },
    ] {
        assert!(matches!(
            Package::open(&bytes, limits),
            Err(PackageError::BudgetExhausted)
        ));
    }
    let mut malformed = header(b"PKGV0001", &[]);
    malformed[12..16].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(matches!(
        Package::open(&malformed, budget()),
        Err(PackageError::BudgetExhausted)
    ));
    let mut path_size = header(b"PKGV0001", &[(b"a", 0, 0)]);
    path_size[16..20].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(matches!(
        Package::open(&path_size, budget()),
        Err(PackageError::BudgetExhausted)
    ));
    let mut cursor = Cursor::new(&bytes[..18]);
    assert!(matches!(
        PackageIndex::read(&mut cursor, bytes.len() as u64, budget()),
        Err(PackageError::Truncated)
    ));
    struct Failing;
    impl Read for Failing {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(io::Error::other("synthetic reader failure"))
        }
    }
    assert!(matches!(
        PackageIndex::read(Failing, 100, budget()),
        Err(PackageError::Read)
    ));
}
#[test]
fn streaming_index_does_not_read_or_allocate_multi_gigabyte_payload() {
    let header = header(
        b"PKGV0020",
        &[(b"small.json", 0, 8), (b"large.tex", 8, u32::MAX - 8)],
    );
    let total = header.len() as u64 + u64::from(u32::MAX);
    let mut reader = Cursor::new(&header);
    let index = PackageIndex::read(&mut reader, total, budget()).unwrap();
    assert_eq!(
        reader.position(),
        header.len() as u64,
        "parser never asks for payload bytes"
    );
    let span = index.entry("large.tex").unwrap().span();
    assert_eq!(span.offset, header.len() as u64 + 8);
    assert_eq!(span.offset + span.length, total);
    assert_eq!(index.archive_len(), total);
}

#[test]
fn exact_v0008_metadata_proof_and_neighboring_versions_refused() {
    let entries = [
        (b"scene.json".as_slice(), 4, 3),
        (b"textures/original.tex".as_slice(), 0, 4),
    ];
    let index = header(b"PKGV0008", &entries);
    // Cursor contains metadata only. Validating against host-supplied payload
    // length cannot read payload: the reader would hit EOF immediately.
    let mut reader = Cursor::new(&index);
    let p = PackageIndex::read(&mut reader, index.len() as u64 + 7, budget()).unwrap();
    assert_eq!(p.version(), PackageVersion::V0008);
    assert_eq!(reader.position(), index.len() as u64);
    assert_eq!(
        p.entry("scene.json").unwrap().span(),
        AssetSpan {
            offset: index.len() as u64 + 4,
            length: 3
        }
    );
    let data = container(b"PKGV0008", &entries, b"RGBAabc");
    assert_eq!(
        Package::open(&data, budget()).unwrap().asset("scene.json"),
        Some(b"abc".as_slice())
    );
    for tag in [b"PKGV0006", b"PKGV0009", b"PKGV0011"] {
        expect_error(
            &container(tag, &entries, b"RGBAabc"),
            PackageError::UnsupportedVersion,
        );
    }
    for n in 0..index.len() {
        expect_error(&data[..n], PackageError::Truncated);
    }
    expect_error(
        &container(b"PKGV0008", &[(b"a", 0, 2), (b"b", 1, 2)], b"abc"),
        PackageError::OverlappingPayloads,
    );
    expect_error(
        &container(b"PKGV0008", &[(b"a", u32::MAX, 1)], b""),
        PackageError::InvalidSpan,
    );
    expect_error(
        &container(b"PKGV0008", &[(b"a/../b", 0, 0)], b""),
        PackageError::InvalidPath,
    );
    expect_error(
        &container(b"PKGV0008", &[(b"a", 0, 0), (b"A", 0, 0)], b""),
        PackageError::DuplicatePath,
    );
}
