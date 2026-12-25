use std::{num::NonZeroU32, time::Duration};
use wallpaper_surface_sdk::{
    Crossfade, Easing, FramePacer, MixError, PresentationRate, TransitionState, mix_rgba,
};
fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}
#[test]
fn waits_for_ready_times_easing_and_retirement() {
    for (ease, expected) in [(Easing::Linear, 250), (Easing::SmoothStep, 156)] {
        let mut f = Crossfade::new(ms(100), ease);
        assert_eq!(f.at(ms(1000)), TransitionState::Waiting);
        f.ready(ms(2000));
        f.ready(ms(2015));
        assert_eq!(f.at(ms(1995)), TransitionState::Waiting);
        assert_eq!(
            f.at(ms(2000)),
            TransitionState::Mixing {
                incoming_permille: 0
            }
        );
        assert_eq!(
            f.at(ms(2025)),
            TransitionState::Mixing {
                incoming_permille: expected
            }
        );
        assert_eq!(
            f.at(ms(2050)),
            TransitionState::Mixing {
                incoming_permille: 500
            }
        );
        assert_eq!(f.at(ms(2100)), TransitionState::Complete);
    }
    let mut cut = Crossfade::new(Duration::ZERO, Easing::Linear);
    assert_eq!(cut.at(ms(9)), TransitionState::Waiting);
    cut.ready(ms(10));
    assert_eq!(cut.at(ms(9)), TransitionState::Waiting);
    assert_eq!(cut.at(ms(10)), TransitionState::Complete);
}
#[test]
fn premultiplied_mix_and_validation() {
    let a = [200, 0, 50, 0];
    let b = [10, 70, 100, 255];
    let mut d = [13; 4];
    mix_rgba(&a, &b, &mut d, 0).unwrap();
    assert_eq!(d, a);
    mix_rgba(&a, &b, &mut d, 500).unwrap();
    assert_eq!(d, [10, 70, 100, 128]);
    mix_rgba(&a, &b, &mut d, 1000).unwrap();
    assert_eq!(d, b);
    assert_eq!(mix_rgba(&a[..2], &b, &mut d, 1), Err(MixError::Length));
    assert_eq!(d, b);
    assert_eq!(mix_rgba(&a, &b, &mut d, 1001), Err(MixError::Weight));
    assert_eq!(d, b);
}
#[test]
fn capped_presenter_never_creates_frames_or_catches_up() {
    let mut p = FramePacer::new(PresentationRate::AtMost(NonZeroU32::new(30).unwrap()));
    assert!(p.admit(ms(0)));
    assert!(!p.admit(ms(33)));
    assert!(p.admit(ms(34)));
    assert!(p.admit(ms(1000)));
    assert!(!p.admit(ms(1000)));
    assert!(!p.admit(ms(0)));
    p.set_rate(PresentationRate::Paused);
    assert!(!p.admit(ms(2000)));
    p.set_rate(PresentationRate::Source);
    assert!(p.admit(ms(2010)));
    assert!(p.admit(ms(2011)));
}

#[test]
fn full_duration_domain_and_maximum_presentation_rate() {
    let mut p = FramePacer::new(PresentationRate::AtMost(NonZeroU32::new(u32::MAX).unwrap()));
    assert!(p.admit(Duration::ZERO));
    assert!(!p.admit(Duration::ZERO));
    assert!(p.admit(Duration::from_nanos(1)));
    assert!(p.admit(Duration::MAX));
    assert!(!p.admit(Duration::MAX));
    for easing in [Easing::Linear, Easing::SmoothStep] {
        let mut f = Crossfade::new(Duration::MAX, easing);
        f.ready(Duration::ZERO);
        assert_eq!(
            f.at(Duration::MAX / 2),
            TransitionState::Mixing {
                incoming_permille: 500
            }
        );
        assert_eq!(f.at(Duration::MAX), TransitionState::Complete);
    }
}

#[test]
fn rate_change_preserves_last_admission_and_no_catchup() {
    let capped = |hz| PresentationRate::AtMost(NonZeroU32::new(hz).unwrap());
    let mut p = FramePacer::new(capped(60));
    assert!(p.admit(ms(100)));
    p.set_rate(capped(30));
    assert!(!p.admit(ms(99)));
    assert!(!p.admit(ms(133)));
    assert!(p.admit(ms(134)));
    p.set_rate(PresentationRate::Paused);
    assert!(!p.admit(ms(900)));
    p.set_rate(capped(60));
    assert!(!p.admit(ms(100)));
    assert!(!p.admit(ms(150)));
    assert!(p.admit(ms(151)));
    p.set_rate(PresentationRate::Source);
    assert!(!p.admit(ms(150)));
    assert!(p.admit(ms(152)));
    p.set_rate(capped(60));
    assert!(!p.admit(ms(153)));
    assert!(p.admit(ms(169)));
}
