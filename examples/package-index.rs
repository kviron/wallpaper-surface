//! Explicit host-selected metadata-only PKGV index probe. No asset extraction.
use std::{
    env,
    fs::{self, File},
    io::Seek,
    path::PathBuf,
};
use wallpaper_surface_sdk::package::{IndexBudget, PackageIndex};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args_os().skip(1);
    let path = PathBuf::from(
        args.next()
            .ok_or("usage: package-index <archive> <entries> <path-bytes> <index-bytes>")?,
    );
    let entries = args
        .next()
        .ok_or("missing entry grant")?
        .to_str()
        .ok_or("invalid entry grant")?
        .parse()?;
    let path_bytes = args
        .next()
        .ok_or("missing path byte grant")?
        .to_str()
        .ok_or("invalid path byte grant")?
        .parse()?;
    let index_bytes = args
        .next()
        .ok_or("missing index byte grant")?
        .to_str()
        .ok_or("invalid index byte grant")?
        .parse()?;
    if args.next().is_some() {
        return Err("unexpected argument".into());
    }
    if !fs::symlink_metadata(&path)?.file_type().is_file() {
        return Err("not a regular explicitly selected archive file".into());
    }
    // Unbuffered handle: never prefetch into a well-formed payload. The host
    // selects a stable file and binds the returned index to that source.
    let mut file = File::open(path)?;
    let before = file.metadata()?;
    if !before.is_file() {
        return Err("not a regular archive handle".into());
    }
    let index = PackageIndex::read(
        &mut file,
        before.len(),
        IndexBudget {
            entries,
            path_bytes,
            index_bytes,
        },
    )?;
    let consumed = file.stream_position()?;
    let after = file.metadata()?;
    if consumed != index.payload_offset()
        || after.len() != before.len()
        || before.modified()? != after.modified()?
    {
        return Err("archive changed during index inspection".into());
    }
    println!(
        "version={:?} archive_bytes={} entries={} index_bytes={} consumed_bytes={} scene_json_bytes={:?}",
        index.version(),
        index.archive_len(),
        index.entries().len(),
        index.payload_offset(),
        consumed,
        index.entry("scene.json").map(|e| e.span().length)
    );
    Ok(())
}
