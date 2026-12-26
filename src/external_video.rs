//! Optional host-granted existing FFmpeg/ffprobe *process* provider.
//! Fixed command arguments, local immutable bytes via pipes, no audio output.
//! Not a sandbox, linked decoder, executable discovery or remote media API.
use crate::{
    Extent, FrameId,
    frame_stream::{FramePermit, FrameStream, StreamError},
};
use std::{
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU8, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoFormat {
    MatroskaVp8,
    PipeMp4H264,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoRepeat {
    Once,
    Loop,
}
#[derive(Clone, Copy, Debug)]
pub struct ExternalVideoBudget {
    pub encoded_bytes: usize,
    /// Exact permitted input and output extent. Dynamic input resolution is
    /// normalized to this fixed output; decoder allocation is best-effort.
    pub extent: Extent,
    pub fps: u32,
    pub max_frames: usize,
    pub decoded_bytes: usize,
    pub max_diagnostic_bytes: usize,
    /// FFmpeg maximum individual allocation request, not process RSS quota.
    pub max_alloc_bytes: u64,
    /// Shared deadline for probing and decoding, including process startup.
    pub timeout: Duration,
}
#[derive(Debug)]
pub enum ExternalVideoError {
    Budget,
    InvalidExecutable,
    FormatMismatch,
    ProbeOutput,
    SourceExtent,
    Cancelled,
    Timeout,
    OutputLimit,
    DiagnosticLimit,
    InvalidFrame,
    ProcessExit(Option<i32>),
    Io(io::Error),
    Worker,
    Stream(StreamError),
}
impl From<io::Error> for ExternalVideoError {
    fn from(v: io::Error) -> Self {
        Self::Io(v)
    }
}
impl From<StreamError> for ExternalVideoError {
    fn from(v: StreamError) -> Self {
        Self::Stream(v)
    }
}
impl std::fmt::Display for ExternalVideoError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for ExternalVideoError {}
/// The trusted host supplies already-installed vetted absolute executable
/// paths, with no automatic discovery/install. A matching name is not
/// cryptographic verification; host owns executable integrity and permissions.
pub struct ExternalVideoTools {
    ffmpeg: PathBuf,
    ffprobe: PathBuf,
}
impl ExternalVideoTools {
    pub fn from_host_paths(ffmpeg: &Path, ffprobe: &Path) -> Result<Self, ExternalVideoError> {
        fn checked(path: &Path, name: &str) -> Result<PathBuf, ExternalVideoError> {
            if !path.is_absolute() {
                return Err(ExternalVideoError::InvalidExecutable);
            }
            let resolved = path.canonicalize()?;
            let actual = resolved
                .file_name()
                .and_then(|n| n.to_str())
                .ok_or(ExternalVideoError::InvalidExecutable)?;
            let expected = if cfg!(windows) {
                format!("{name}.exe")
            } else {
                name.into()
            };
            if !actual.eq_ignore_ascii_case(&expected) || !resolved.is_file() {
                return Err(ExternalVideoError::InvalidExecutable);
            }
            Ok(resolved)
        }
        Ok(Self {
            ffmpeg: checked(ffmpeg, "ffmpeg")?,
            ffprobe: checked(ffprobe, "ffprobe")?,
        })
    }
    /// Decode an entire bounded short local clip at explicitly selected fixed
    /// cadence. Host must run off UI thread, supply cancellation, and grant
    /// authorized reviewed bytes. No file path or caller command arguments.
    pub fn decode(
        &self,
        bytes: &[u8],
        format: VideoFormat,
        b: ExternalVideoBudget,
        cancel: &AtomicBool,
    ) -> Result<DecodedVideo, ExternalVideoError> {
        let out_cap = b
            .max_frames
            .checked_mul(b.extent.byte_len())
            .ok_or(ExternalVideoError::Budget)?
            .min(b.decoded_bytes);
        if bytes.is_empty()
            || bytes.len() > b.encoded_bytes
            || b.fps == 0
            || b.max_frames == 0
            || out_cap < b.extent.byte_len()
            || b.max_alloc_bytes == 0
            || b.max_diagnostic_bytes == 0
            || b.timeout.is_zero()
        {
            return Err(ExternalVideoError::Budget);
        }
        let frame_limit = (out_cap / b.extent.byte_len())
            .checked_add(1)
            .ok_or(ExternalVideoError::Budget)?;
        if frame_limit > i64::MAX as usize {
            return Err(ExternalVideoError::Budget);
        }
        let (demuxer, codec) = match format {
            VideoFormat::MatroskaVp8 if bytes.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]) => {
                ("matroska", "vp8")
            }
            VideoFormat::PipeMp4H264 if bytes.get(4..8) == Some(b"ftyp") => ("mov", "h264"),
            _ => return Err(ExternalVideoError::FormatMismatch),
        };
        let deadline = Instant::now()
            .checked_add(b.timeout)
            .ok_or(ExternalVideoError::Budget)?;
        let mut probe = base_command(&self.ffprobe);
        probe.args([
            "-v",
            "error",
            "-max_alloc",
            &b.max_alloc_bytes.to_string(),
            "-threads",
            "1",
            "-protocol_whitelist",
            "pipe",
            "-f",
            demuxer,
        ]);
        if demuxer == "mov" {
            probe.args(["-enable_drefs", "0", "-use_absolute_path", "0"]);
        }
        probe.args([
            "-i",
            "pipe:0",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=codec_name,width,height",
            "-of",
            "default=noprint_wrappers=1:nokey=0",
        ]);
        // Three fixed short metadata fields: not arbitrary ffprobe JSON/tags.
        let metadata = run(probe, bytes, 1024, b.max_diagnostic_bytes, deadline, cancel)?;
        parse_probe(&metadata, codec, b.extent)?;
        let mut decode = base_command(&self.ffmpeg);
        decode.args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-nostats",
            "-nostdin",
            "-xerror",
            "-max_alloc",
            &b.max_alloc_bytes.to_string(),
            "-filter_threads",
            "1",
            "-threads",
            "1",
            "-protocol_whitelist",
            "pipe",
            "-f",
            demuxer,
        ]);
        if demuxer == "mov" {
            decode.args(["-enable_drefs", "0", "-use_absolute_path", "0"]);
        }
        decode.args([
            "-c:v",
            codec,
            "-noautorotate",
            "-i",
            "pipe:0",
            "-map",
            "0:v:0",
            "-an",
            "-sn",
            "-dn",
            "-map_metadata",
            "-1",
            "-map_chapters",
            "-1",
            "-vf",
            &format!(
                "fps={},scale={}:{}:flags=bilinear",
                b.fps,
                b.extent.width(),
                b.extent.height()
            ),
            "-fps_mode",
            "passthrough",
            "-frames:v",
            &frame_limit.to_string(),
            "-threads",
            "1",
            "-c:v",
            "rawvideo",
            "-pix_fmt",
            "rgba",
            "-f",
            "rawvideo",
            "pipe:1",
        ]);
        let output = run(
            decode,
            bytes,
            out_cap,
            b.max_diagnostic_bytes,
            deadline,
            cancel,
        )?;
        if output.is_empty() || !output.len().is_multiple_of(b.extent.byte_len()) {
            return Err(ExternalVideoError::InvalidFrame);
        }
        Ok(DecodedVideo {
            extent: b.extent,
            fps: b.fps,
            frames: output.into_boxed_slice(),
        })
    }
}
/// Packed immutable RGBA clip, selected fixed rate, CPU output. No timestamps
/// from original variable-rate stream and no claim of realtime performance.
pub struct DecodedVideo {
    extent: Extent,
    fps: u32,
    frames: Box<[u8]>,
}
#[derive(Clone, Copy, Debug)]
pub struct VideoSample<'a> {
    pub index: usize,
    pub pixels: &'a [u8],
    pub finished: bool,
}
impl DecodedVideo {
    pub fn extent(&self) -> Extent {
        self.extent
    }
    pub fn fps(&self) -> u32 {
        self.fps
    }
    pub fn frame_count(&self) -> usize {
        self.frames.len() / self.extent.byte_len()
    }
    pub fn retained_bytes(&self) -> usize {
        self.frames.len()
    }
    pub fn sample(&self, elapsed: Duration, repeat: VideoRepeat) -> VideoSample<'_> {
        // u64 seconds * 1e9 * u32 fps fits u128.
        let time_index = elapsed.as_nanos() * u128::from(self.fps) / 1_000_000_000u128;
        let count = self.frame_count();
        let finished = repeat == VideoRepeat::Once && time_index >= count as u128;
        let index = match repeat {
            VideoRepeat::Once => time_index.min((count - 1) as u128),
            VideoRepeat::Loop => time_index % (count as u128),
        } as usize;
        let len = self.extent.byte_len();
        VideoSample {
            index,
            pixels: &self.frames[index * len..(index + 1) * len],
            finished,
        }
    }
    pub fn offer_at(
        &self,
        stream: &mut FrameStream,
        permit: &FramePermit,
        sequence: u64,
        elapsed: Duration,
        repeat: VideoRepeat,
    ) -> Result<(FrameId, usize), ExternalVideoError> {
        if self.extent != permit.size().extent {
            return Err(ExternalVideoError::SourceExtent);
        }
        let sample = self.sample(elapsed, repeat);
        Ok((stream.offer(permit, sequence, sample.pixels)?, sample.index))
    }
}
fn parse_probe(bytes: &[u8], codec: &str, extent: Extent) -> Result<(), ExternalVideoError> {
    let s = std::str::from_utf8(bytes).map_err(|_| ExternalVideoError::ProbeOutput)?;
    let (mut c, mut w, mut h) = (None, None, None);
    for line in s.lines() {
        let (k, v) = line
            .split_once('=')
            .ok_or(ExternalVideoError::ProbeOutput)?;
        match k {
            "codec_name" if c.is_none() => c = Some(v),
            "width" if w.is_none() => {
                w = Some(
                    v.parse::<u32>()
                        .map_err(|_| ExternalVideoError::ProbeOutput)?,
                )
            }
            "height" if h.is_none() => {
                h = Some(
                    v.parse::<u32>()
                        .map_err(|_| ExternalVideoError::ProbeOutput)?,
                )
            }
            _ => return Err(ExternalVideoError::ProbeOutput),
        }
    }
    if c != Some(codec) {
        return Err(ExternalVideoError::FormatMismatch);
    }
    if (w, h) != (Some(extent.width()), Some(extent.height())) {
        return Err(ExternalVideoError::SourceExtent);
    }
    Ok(())
}
fn base_command(path: &Path) -> Command {
    let mut command = Command::new(path);
    command
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Hidden background worker; no shell, profile or inherited FFREPORT.
        command.creation_flags(0x08000000);
        if let Some(value) = std::env::var_os("SystemRoot") {
            command.env("SystemRoot", value);
        }
    }
    command
}
struct ChildGuard(Child);
impl Drop for ChildGuard {
    fn drop(&mut self) {
        if !matches!(self.0.try_wait(), Ok(Some(_))) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}
const OUTPUT: u8 = 1;
const DIAGNOSTIC: u8 = 2;
const WORKER: u8 = 3;
fn flag(stop: &AtomicU8, code: u8) {
    let _ = stop.compare_exchange(0, code, Ordering::AcqRel, Ordering::Acquire);
}
fn read_bounded(
    mut reader: impl Read,
    cap: usize,
    keep: bool,
    stop: &AtomicU8,
    code: u8,
) -> Result<Vec<u8>, ExternalVideoError> {
    let mut output = Vec::new();
    let mut total = 0usize;
    let mut chunk = [0u8; 8192];
    loop {
        let n = match reader.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => {
                flag(stop, WORKER);
                return Err(e.into());
            }
        };
        let Some(next) = total.checked_add(n).filter(|n| *n <= cap) else {
            flag(stop, code);
            return Err(if code == OUTPUT {
                ExternalVideoError::OutputLimit
            } else {
                ExternalVideoError::DiagnosticLimit
            });
        };
        if keep {
            if next > output.capacity() {
                let capacity = next.max(output.capacity().saturating_mul(2)).min(cap);
                if output.try_reserve_exact(capacity - output.len()).is_err() {
                    flag(stop, WORKER);
                    return Err(ExternalVideoError::Budget);
                }
            }
            output.extend_from_slice(&chunk[..n]);
        }
        total = next;
    }
    Ok(output)
}
fn interruption(deadline: Instant, cancel: &AtomicBool) -> Option<ExternalVideoError> {
    if cancel.load(Ordering::Acquire) {
        Some(ExternalVideoError::Cancelled)
    } else if Instant::now() >= deadline {
        Some(ExternalVideoError::Timeout)
    } else {
        None
    }
}
fn stop_error(stop: &AtomicU8) -> Option<ExternalVideoError> {
    match stop.load(Ordering::Acquire) {
        OUTPUT => Some(ExternalVideoError::OutputLimit),
        DIAGNOSTIC => Some(ExternalVideoError::DiagnosticLimit),
        WORKER => Some(ExternalVideoError::Worker),
        _ => None,
    }
}
fn run(
    mut command: Command,
    input: &[u8],
    output_cap: usize,
    diagnostic_cap: usize,
    deadline: Instant,
    cancel: &AtomicBool,
) -> Result<Vec<u8>, ExternalVideoError> {
    if let Some(error) = interruption(deadline, cancel) {
        return Err(error);
    }
    let stop = Arc::new(AtomicU8::new(0));
    thread::scope(|scope| {
        // Keep guard inside scope so any early failure kills/reaps before
        // scoped reader/writer joins. The trusted decoder creates no child tree.
        let mut child = ChildGuard(command.spawn()?);
        let mut stdin = child.0.stdin.take().ok_or(ExternalVideoError::Worker)?;
        let stdout = child.0.stdout.take().ok_or(ExternalVideoError::Worker)?;
        let stderr = child.0.stderr.take().ok_or(ExternalVideoError::Worker)?;
        let s = stop.clone();
        let writer = thread::Builder::new().spawn_scoped(scope, move || {
            if let Err(e) = stdin.write_all(input) {
                // Probe may exit after headers; output/error status remains
                // authoritative. Broken pipe does not prove complete validation.
                if e.kind() != io::ErrorKind::BrokenPipe {
                    flag(&s, WORKER);
                    return Err(e);
                }
            }
            Ok(())
        })?;
        let s = stop.clone();
        let reader = thread::Builder::new().spawn_scoped(scope, move || {
            read_bounded(stdout, output_cap, true, &s, OUTPUT)
        })?;
        let s = stop.clone();
        let diagnostics = thread::Builder::new().spawn_scoped(scope, move || {
            read_bounded(stderr, diagnostic_cap, false, &s, DIAGNOSTIC)
        })?;
        let status: ExitStatus = loop {
            if let Some(error) = interruption(deadline, cancel).or_else(|| stop_error(&stop)) {
                return Err(error);
            }
            if let Some(status) = child.0.try_wait()? {
                break status;
            }
            thread::sleep(Duration::from_millis(5));
        };
        let out = reader.join().map_err(|_| ExternalVideoError::Worker)?;
        let err = diagnostics.join().map_err(|_| ExternalVideoError::Worker)?;
        let written = writer.join().map_err(|_| ExternalVideoError::Worker)?;
        if let Some(error) = interruption(deadline, cancel).or_else(|| stop_error(&stop)) {
            return Err(error);
        }
        let out = out?;
        err?;
        written?;
        if !status.success() {
            return Err(ExternalVideoError::ProcessExit(status.code()));
        }
        Ok(out)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_probe_fields_and_bounded_pipe_output() {
        let extent = Extent::new(4, 2).unwrap();
        assert!(parse_probe(b"codec_name=vp8\nwidth=4\nheight=2\n", "vp8", extent).is_ok());
        assert!(matches!(
            parse_probe(
                b"codec_name=vp8\nwidth=bad\nwidth=4\nheight=2\n",
                "vp8",
                extent
            ),
            Err(ExternalVideoError::ProbeOutput)
        ));
        assert!(matches!(
            parse_probe(b"codec_name=h264\nwidth=4\nheight=2\n", "vp8", extent),
            Err(ExternalVideoError::FormatMismatch)
        ));
        assert!(matches!(
            parse_probe(b"codec_name=vp8\nwidth=4\nheight=3\n", "vp8", extent),
            Err(ExternalVideoError::SourceExtent)
        ));
        let stop = AtomicU8::new(0);
        assert_eq!(
            read_bounded(io::Cursor::new([1u8; 4]), 4, true, &stop, OUTPUT).unwrap(),
            [1; 4]
        );
        assert!(matches!(
            read_bounded(io::Cursor::new([1u8; 5]), 4, true, &stop, OUTPUT),
            Err(ExternalVideoError::OutputLimit)
        ));
        assert!(matches!(
            stop_error(&stop),
            Some(ExternalVideoError::OutputLimit)
        ));
        let stop = AtomicU8::new(0);
        assert!(matches!(
            read_bounded(io::Cursor::new([1u8; 5]), 4, false, &stop, DIAGNOSTIC),
            Err(ExternalVideoError::DiagnosticLimit)
        ));
    }
    #[test]
    fn fixed_rate_sample_is_total_at_extreme_elapsed() {
        let clip = DecodedVideo {
            extent: Extent::new(1, 1).unwrap(),
            fps: u32::MAX,
            frames: vec![0, 0, 0, 255, 1, 1, 1, 255].into_boxed_slice(),
        };
        assert!(clip.sample(Duration::MAX, VideoRepeat::Once).finished);
        assert_eq!(clip.sample(Duration::MAX, VideoRepeat::Once).index, 1);
        assert!(clip.sample(Duration::MAX, VideoRepeat::Loop).index < 2);
    }
}
