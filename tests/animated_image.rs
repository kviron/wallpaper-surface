#![cfg(feature = "animated-image")]
mod animated_fixture;
use animated_fixture::*;
use std::time::Duration;
use wallpaper_surface_sdk::{animated_image::*, frame_stream::*};
fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}
fn budget() -> AnimationBudget {
    AnimationBudget {
        encoded_bytes: 4096,
        max_width: 4,
        max_height: 1,
        max_frames: 3,
        retained_bytes: 48,
        max_cycle: ms(600),
        decoder_alloc_bytes: 1_048_576,
        zero_delay: None,
        webp_background: CLEAR,
    }
}
#[test]
fn gif_and_apng_restore_previous_and_exact_timeline() {
    for (bytes, format) in [
        (gif(), AnimatedFormat::Gif),
        (apng(1), AnimatedFormat::Apng),
    ] {
        let a = decode_animated(&bytes, format, budget()).unwrap();
        assert_eq!(a.frame_count(), 3);
        assert_eq!(a.retained_bytes(), 24);
        assert_eq!(a.cycle(), ms(600));
        for (t, index, expected) in [
            (0, 0, [RED, RED]),
            (99, 0, [RED, RED]),
            (100, 1, [GREEN, RED]),
            (299, 1, [GREEN, RED]),
            (300, 2, [RED, BLUE]),
            (599, 2, [RED, BLUE]),
            (600, 0, [RED, RED]),
            (1200, 0, [RED, RED]),
        ] {
            let s = a.sample(ms(t), Repeat::Loop);
            assert_eq!(s.index, index);
            assert_eq!(s.pixels, expected.concat());
            assert!(!s.finished);
        }
        let s = a.sample(ms(600), Repeat::Once);
        assert!(s.finished);
        assert_eq!(s.index, 2);
        assert_eq!(s.pixels, [RED, BLUE].concat());
    }
}
#[test]
fn webp_background_dispose_and_frame_stream_owner_revoke() {
    let a = decode_animated(&animated_webp(), AnimatedFormat::WebP, budget()).unwrap();
    assert_eq!(a.retained_bytes(), 48);
    assert_eq!(a.cycle(), ms(600));
    for (t, expected) in [
        (0, [RED, RED, RED, RED]),
        (100, [GREEN, GREEN, RED, RED]),
        (300, [CLEAR, CLEAR, TRANSLUCENT_BLUE, TRANSLUCENT_BLUE]),
    ] {
        assert_eq!(a.sample(ms(t), Repeat::Once).pixels, expected.concat());
    }
    let mut stream = FrameStream::new(
        StreamSource { id: 1, revision: 1 },
        StreamSize {
            serial: 1,
            extent: a.extent(),
        },
        StreamBudget { frame_bytes: 16 },
    )
    .unwrap();
    stream.set_visible(true).unwrap();
    let p = stream.permit().unwrap();
    a.offer_at(&mut stream, &p, 1, ms(100), Repeat::Loop)
        .unwrap();
    a.offer_at(&mut stream, &p, 2, ms(300), Repeat::Loop)
        .unwrap();
    let lease = stream.acquire().unwrap().unwrap();
    assert_eq!(
        lease.pixels(),
        [CLEAR, CLEAR, TRANSLUCENT_BLUE, TRANSLUCENT_BLUE].concat()
    );
    assert_eq!(
        stream.observe(lease.acknowledge().unwrap()),
        ReceiptObservation::FirstPresented
    );
    stream.set_visible(false).unwrap();
    assert!(matches!(
        a.offer_at(&mut stream, &p, 3, ms(0), Repeat::Loop),
        Err(AnimationError::Stream(StreamError::StalePermit))
    ));
}
#[test]
fn exact_format_zero_delay_and_all_budgets_are_explicit() {
    let bytes = apng(1);
    assert!(matches!(
        decode_animated(&bytes, AnimatedFormat::Gif, budget()),
        Err(AnimationError::FormatMismatch)
    ));
    assert!(matches!(
        decode_animated(&static_png(2, RED), AnimatedFormat::Apng, budget()),
        Err(AnimationError::NotAnimated)
    ));
    let reject = |b| {
        assert!(matches!(
            decode_animated(&bytes, AnimatedFormat::Apng, b),
            Err(AnimationError::Budget)
        ))
    };
    reject(AnimationBudget {
        encoded_bytes: bytes.len() - 1,
        ..budget()
    });
    reject(AnimationBudget {
        max_width: 1,
        ..budget()
    });
    reject(AnimationBudget {
        max_frames: 2,
        ..budget()
    });
    reject(AnimationBudget {
        retained_bytes: 23,
        ..budget()
    });
    reject(AnimationBudget {
        max_cycle: ms(599),
        ..budget()
    });
    reject(AnimationBudget {
        decoder_alloc_bytes: 7,
        ..budget()
    });
    assert!(matches!(
        decode_animated(&apng(0), AnimatedFormat::Apng, budget()),
        Err(AnimationError::InvalidDuration)
    ));
    let a = decode_animated(
        &apng(0),
        AnimatedFormat::Apng,
        AnimationBudget {
            zero_delay: Some(ms(40)),
            ..budget()
        },
    )
    .unwrap();
    assert_eq!(a.cycle(), ms(540));
    assert_eq!(a.sample(ms(39), Repeat::Loop).index, 0);
    assert_eq!(a.sample(ms(40), Repeat::Loop).index, 1);
    let truncated = &bytes[..bytes.len() / 2];
    assert!(decode_animated(truncated, AnimatedFormat::Apng, budget()).is_err());
}
