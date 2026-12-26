#![cfg(all(feature = "external-video", not(target_arch = "wasm32")))]
//! Generate original silent tiny synthetic fixture in memory using host binary.
use std::{
    io::Write,
    path::PathBuf,
    process::{Command, Stdio},
};
use wallpaper_surface_sdk::{
    Extent,
    external_video::{ExternalVideoTools, VideoFormat},
};
pub fn tools() -> (PathBuf, ExternalVideoTools) {
    let ff = std::env::var_os("WALLPAPER_SDK_FFMPEG")
        .map(PathBuf::from)
        .expect("explicit host FFmpeg executable");
    let fp = std::env::var_os("WALLPAPER_SDK_FFPROBE")
        .map(PathBuf::from)
        .expect("explicit host ffprobe executable");
    let tools = ExternalVideoTools::from_host_paths(&ff, &fp).unwrap();
    (ff, tools)
}
pub fn extent() -> Extent {
    Extent::new(4, 2).unwrap()
}
pub fn expected(format: VideoFormat) -> Vec<Vec<u8>> {
    let colors = match format {
        VideoFormat::MatroskaVp8 => [[0, 0, 0], [255, 255, 255], [0, 0, 0]],
        VideoFormat::PipeMp4H264 => [[200, 10, 20], [20, 180, 30], [10, 40, 220]],
    };
    colors
        .into_iter()
        .map(|[r, g, b]| [r, g, b, 255].repeat(8))
        .collect()
}
pub fn fixture(ff: &std::path::Path, format: VideoFormat) -> Vec<u8> {
    let raw: Vec<u8> = expected(format)
        .iter()
        .flat_map(|frame| {
            frame
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|p| p[..3].iter().copied())
        })
        .collect();
    let mut cmd = Command::new(ff);
    cmd.env_clear().args([
        "-hide_banner",
        "-loglevel",
        "error",
        "-nostdin",
        "-filter_threads",
        "1",
        "-protocol_whitelist",
        "pipe",
        "-f",
        "rawvideo",
        "-pixel_format",
        "rgb24",
        "-video_size",
        "4x2",
        "-framerate",
        "2",
        "-i",
        "pipe:0",
        "-an",
        "-threads",
        "1",
        "-g",
        "1",
    ]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
        if let Some(value) = std::env::var_os("SystemRoot") {
            cmd.env("SystemRoot", value);
        }
    }
    match format {
        VideoFormat::MatroskaVp8 => {
            cmd.args([
                "-c:v", "libvpx", "-crf", "4", "-b:v", "100k", "-pix_fmt", "yuv420p", "-f", "webm",
            ]);
        }
        VideoFormat::PipeMp4H264 => {
            cmd.args([
                "-c:v",
                "libx264rgb",
                "-crf",
                "0",
                "-preset",
                "ultrafast",
                "-movflags",
                "frag_keyframe+empty_moov+default_base_moof",
                "-f",
                "mp4",
            ]);
        }
    }
    let mut child = cmd
        .arg("pipe:1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(&raw).unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "fixture generation {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stdout.len() < 16384);
    output.stdout
}
