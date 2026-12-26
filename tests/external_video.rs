#![cfg(all(feature = "external-video", not(target_arch = "wasm32")))]
mod external_video_fixture;
use external_video_fixture::*;
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
use wallpaper_surface_sdk::{external_video::*, frame_stream::*};
fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}
fn budget() -> ExternalVideoBudget {
    ExternalVideoBudget {
        encoded_bytes: 16384,
        extent: extent(),
        fps: 2,
        max_frames: 3,
        decoded_bytes: 96,
        max_diagnostic_bytes: 8192,
        max_alloc_bytes: 64 * 1024 * 1024,
        timeout: Duration::from_secs(8),
    }
}
#[test]
#[ignore = "requires explicit host FFmpeg/ffprobe executables and original silent fixture encoder"]
fn external_video_real_silent_vp8_and_h264_fixed_rate_stream() {
    let (ff, tools) = tools();
    let cancel = AtomicBool::new(false);
    for format in [VideoFormat::MatroskaVp8, VideoFormat::PipeMp4H264] {
        let bytes = fixture(&ff, format);
        let clip = tools.decode(&bytes, format, budget(), &cancel).unwrap();
        assert_eq!(clip.frame_count(), 3);
        assert_eq!(clip.retained_bytes(), 96);
        assert_eq!(clip.fps(), 2);
        let colors = expected(format);
        for (t, index) in [
            (0, 0),
            (499, 0),
            (500, 1),
            (999, 1),
            (1000, 2),
            (1499, 2),
            (1500, 0),
        ] {
            let sample = clip.sample(ms(t), VideoRepeat::Loop);
            assert_eq!(sample.index, index);
            assert_eq!(sample.pixels, colors[index]);
            assert!(!sample.finished);
        }
        assert!(clip.sample(ms(1500), VideoRepeat::Once).finished);
        assert_eq!(clip.sample(ms(1500), VideoRepeat::Once).pixels, colors[2]);
        let mut stream = FrameStream::new(
            StreamSource { id: 1, revision: 1 },
            StreamSize {
                serial: 1,
                extent: extent(),
            },
            StreamBudget { frame_bytes: 32 },
        )
        .unwrap();
        stream.set_visible(true).unwrap();
        let p = stream.permit().unwrap();
        clip.offer_at(&mut stream, &p, 1, ms(0), VideoRepeat::Once)
            .unwrap();
        clip.offer_at(&mut stream, &p, 2, ms(500), VideoRepeat::Once)
            .unwrap();
        let lease = stream.acquire().unwrap().unwrap();
        assert_eq!(lease.pixels(), colors[1]);
        assert_eq!(
            stream.observe(lease.acknowledge().unwrap()),
            ReceiptObservation::FirstPresented
        );
        stream.set_visible(false).unwrap();
        assert!(matches!(
            clip.offer_at(&mut stream, &p, 3, ms(1000), VideoRepeat::Once),
            Err(ExternalVideoError::Stream(StreamError::StalePermit))
        ));
    }
}
#[test]
#[ignore = "requires explicit host FFmpeg/ffprobe executables and original silent fixture encoder"]
fn external_video_limits_invalid_and_cancellation() {
    let (ff, tools) = tools();
    let bytes = fixture(&ff, VideoFormat::MatroskaVp8);
    let cancel = AtomicBool::new(false);
    let format = VideoFormat::MatroskaVp8;
    assert!(matches!(
        tools.decode(
            &bytes,
            format,
            ExternalVideoBudget {
                max_frames: 2,
                ..budget()
            },
            &cancel
        ),
        Err(ExternalVideoError::OutputLimit)
    ));
    assert!(matches!(
        tools.decode(
            &bytes,
            format,
            ExternalVideoBudget {
                decoded_bytes: 63,
                ..budget()
            },
            &cancel
        ),
        Err(ExternalVideoError::OutputLimit)
    ));
    assert!(matches!(
        tools.decode(
            &bytes,
            format,
            ExternalVideoBudget {
                encoded_bytes: bytes.len() - 1,
                ..budget()
            },
            &cancel
        ),
        Err(ExternalVideoError::Budget)
    ));
    assert!(matches!(
        tools.decode(
            &bytes,
            format,
            ExternalVideoBudget {
                extent: wallpaper_surface_sdk::Extent::new(2, 2).unwrap(),
                ..budget()
            },
            &cancel
        ),
        Err(ExternalVideoError::SourceExtent)
    ));
    assert!(matches!(
        tools.decode(&bytes, VideoFormat::PipeMp4H264, budget(), &cancel),
        Err(ExternalVideoError::FormatMismatch)
    ));
    assert!(
        tools
            .decode(&[0x1a, 0x45, 0xdf, 0xa3, 0], format, budget(), &cancel)
            .is_err()
    );
    // Malformed input produces diagnostics; a too-small grant bounds them.
    let malformed = [0x1a, 0x45, 0xdf, 0xa3, 0];
    assert!(matches!(
        tools.decode(
            &malformed,
            format,
            ExternalVideoBudget {
                max_diagnostic_bytes: 1,
                ..budget()
            },
            &cancel
        ),
        Err(ExternalVideoError::DiagnosticLimit)
    ));
    let start = Instant::now();
    assert!(matches!(
        tools.decode(
            &bytes,
            format,
            ExternalVideoBudget {
                timeout: ms(5),
                ..budget()
            },
            &cancel
        ),
        Err(ExternalVideoError::Timeout)
    ));
    assert!(start.elapsed() < Duration::from_secs(2));
    cancel.store(true, Ordering::Release);
    assert!(matches!(
        tools.decode(&bytes, format, budget(), &cancel),
        Err(ExternalVideoError::Cancelled)
    ));
    cancel.store(false, Ordering::Release);
    let start = Instant::now();
    assert!(matches!(
        tools.decode(
            &bytes,
            format,
            ExternalVideoBudget {
                timeout: Duration::from_nanos(1),
                ..budget()
            },
            &cancel
        ),
        Err(ExternalVideoError::Timeout)
    ));
    assert!(start.elapsed() < Duration::from_secs(2));
    std::thread::scope(|scope| {
        let c = &cancel;
        scope.spawn(move || {
            std::thread::sleep(ms(5));
            c.store(true, Ordering::Release);
        });
        let result = tools.decode(&bytes, format, budget(), &cancel);
        assert!(matches!(result, Err(ExternalVideoError::Cancelled)));
    });
    // Cancellation killed/reaped the owned child; fresh independent decode works.
    cancel.store(false, Ordering::Release);
    assert!(tools.decode(&bytes, format, budget(), &cancel).is_ok());
}
