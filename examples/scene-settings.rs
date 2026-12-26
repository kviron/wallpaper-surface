//! Explicitly selected local archive: read only its index and scene.json
//! metadata, not media, shader source, script execution or extraction.
#[cfg(feature = "scene-json")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use std::{
        env,
        fs::{self, File},
        io::{Read, Seek, SeekFrom},
        path::PathBuf,
    };
    use wallpaper_surface_sdk::{
        package::{IndexBudget, PackageIndex},
        scene_json::{JsonBudget, settings::inspect_scene_settings_json},
    };
    fn grant<T: std::str::FromStr>(
        a: Option<std::ffi::OsString>,
    ) -> Result<T, Box<dyn std::error::Error>>
    where
        T::Err: std::error::Error + 'static,
    {
        Ok(a.ok_or("missing explicit grant")?
            .to_str()
            .ok_or("invalid grant")?
            .parse()?)
    }
    let mut args = env::args_os().skip(1);
    let path=PathBuf::from(args.next().ok_or("usage: scene-settings <archive> <entries> <path-bytes> <index-bytes> <json-bytes> <nodes> <depth> <string-bytes> <layers>")?);
    let budget = IndexBudget {
        entries: grant(args.next())?,
        path_bytes: grant(args.next())?,
        index_bytes: grant(args.next())?,
    };
    let json_budget = JsonBudget {
        bytes: grant(args.next())?,
        nodes: grant(args.next())?,
        depth: grant(args.next())?,
        string_bytes: grant(args.next())?,
        layers: grant(args.next())?,
        grants: 0,
    };
    if args.next().is_some() {
        return Err("unexpected argument".into());
    }
    if !fs::symlink_metadata(&path)?.file_type().is_file() {
        return Err("not a regular explicitly selected archive file".into());
    }
    let mut file = File::open(path)?;
    let before = file.metadata()?;
    if !before.is_file() {
        return Err("not a regular archive handle".into());
    }
    let index = PackageIndex::read(&mut file, before.len(), budget)?;
    let span = index
        .entry("scene.json")
        .ok_or("no exact scene.json entry")?
        .span();
    let len = usize::try_from(span.length)?;
    if len > json_budget.bytes {
        return Err("scene.json exceeds explicit grant".into());
    }
    let mut json = vec![0; len];
    file.seek(SeekFrom::Start(span.offset))?;
    file.read_exact(&mut json)?;
    let after = file.metadata()?;
    if before.len() != after.len() || before.modified()? != after.modified()? {
        return Err("archive changed during inspection".into());
    }
    let s = inspect_scene_settings_json(&json, json_budget)?;
    println!(
        "version={:?} index_bytes={} scene_json_bytes={} projection={}x{} objects={} camera_present={} clear={:?} rgb={:?} bloom={:?} parallax={:?} shake={:?} preview={:?} fade={:?}",
        index.version(),
        index.payload_offset(),
        len,
        s.extent().width(),
        s.extent().height(),
        s.objects(),
        s.camera().is_some(),
        s.clear_enabled(),
        s.clear_color(),
        s.bloom(),
        s.camera_parallax(),
        s.camera_shake(),
        s.camera_preview(),
        s.camera_fade()
    );
    println!("flat_profile_issues={:?}", s.issues());
    Ok(())
}
#[cfg(not(feature = "scene-json"))]
fn main() {
    eprintln!("Enable the optional scene-json feature for this metadata-only probe.");
}
