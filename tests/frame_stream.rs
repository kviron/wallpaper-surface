use std::time::Duration;
use wallpaper_surface_sdk::{Completion, Error, Extent, dynamics::*, frame_stream::*, scene::*};
fn source(id: u64, revision: u64) -> StreamSource {
    StreamSource { id, revision }
}
fn size(serial: u64, w: u32, h: u32) -> StreamSize {
    StreamSize {
        serial,
        extent: Extent::new(w, h).unwrap(),
    }
}
fn stream() -> FrameStream {
    FrameStream::new(
        source(1, 1),
        size(1, 2, 1),
        StreamBudget { frame_bytes: 64 },
    )
    .unwrap()
}
#[test]
fn latest_owned_lease_and_receipt_generation_are_bounded() {
    let mut a = stream();
    let mut b = stream();
    assert!(matches!(a.permit(), Err(StreamError::Hidden)));
    a.set_visible(true).unwrap();
    b.set_visible(true).unwrap();
    let p = a.permit().unwrap();
    let foreign = b.permit().unwrap();
    assert_eq!(
        a.offer_owned(&foreign, 1, vec![0; 8]),
        Err(StreamError::ForeignPermit)
    );
    a.offer_owned(&p, 1, vec![1; 8]).unwrap();
    a.offer_owned(&p, 2, vec![2; 8]).unwrap();
    assert_eq!(
        a.offer_owned(&p, 3, vec![0; 7]),
        Err(StreamError::Transport(Error::FrameLength))
    );
    assert_eq!(a.offer(&p, 2, &[0; 8]), Err(StreamError::StaleSequence));
    let old = a.acquire().unwrap().unwrap();
    assert_eq!(old.producer_sequence(), 2);
    assert_eq!(old.pixels(), &[2; 8]);
    for seq in 3..103 {
        a.offer_owned(&p, seq, vec![seq as u8; 8]).unwrap();
    }
    assert!(matches!(
        a.acquire(),
        Err(StreamError::Transport(Error::Busy))
    ));
    assert_eq!(a.resize(size(1, 1, 1)), Err(StreamError::ConflictingSize));
    assert_eq!(a.resize(size(2, 8, 8)), Err(StreamError::Budget));
    a.resize(size(2, 1, 1)).unwrap();
    assert_eq!(a.resize(size(1, 2, 1)), Err(StreamError::StaleSize));
    assert_eq!(a.offer(&p, 103, &[0; 8]), Err(StreamError::StalePermit));
    let q = a.permit().unwrap();
    a.offer_owned(&q, 1, vec![3; 4]).unwrap();
    assert!(!old.is_current().unwrap());
    assert!(matches!(
        a.acquire(),
        Err(StreamError::Transport(Error::Busy))
    ));
    let stale = old.acknowledge().unwrap();
    assert_ne!(stale.completion(), Completion::Presented);
    assert_eq!(a.observe(stale), ReceiptObservation::Stale);
    let lease = a.acquire().unwrap().unwrap();
    assert_eq!(lease.pixels(), &[3; 4]);
    assert_eq!(
        a.observe(lease.acknowledge().unwrap()),
        ReceiptObservation::FirstPresented
    );
    a.offer(&q, 2, &[0; 4]).unwrap();
    let lease = a.acquire().unwrap().unwrap();
    assert_eq!(
        a.observe(lease.acknowledge().unwrap()),
        ReceiptObservation::Presented
    );
    assert_eq!(
        a.replace_source(source(1, 1)),
        Err(StreamError::StaleSource)
    );
    a.replace_source(source(2, 1)).unwrap();
    let q = a.permit().unwrap();
    a.offer(&q, 1, &[6; 4]).unwrap();
    let lease = a.acquire().unwrap().unwrap();
    a.set_visible(false).unwrap();
    assert!(matches!(a.acquire(), Err(StreamError::Hidden)));
    a.set_visible(true).unwrap();
    assert_eq!(a.offer(&q, 2, &[0; 4]), Err(StreamError::StalePermit));
    assert_eq!(
        a.observe(lease.acknowledge().unwrap()),
        ReceiptObservation::Stale
    );
    let p = a.permit().unwrap();
    a.offer(&p, 1, &[0; 4]).unwrap();
    let lease = a.acquire().unwrap().unwrap();
    drop(a);
    assert!(!lease.is_current().unwrap());
}
fn sample(utc_millis: i64, ms: u64) -> ClockInput {
    ClockInput {
        utc_millis,
        offset_minutes: 0,
        monotonic: Duration::from_millis(ms),
    }
}
#[derive(Default)]
struct Glyphs(Vec<String>);
impl TextRasterizer for Glyphs {
    fn rasterize(
        &mut self,
        _font: u64,
        _size_px: u32,
        text: &str,
    ) -> Result<Option<TextMask>, SceneError> {
        self.0.push(text.into());
        let last = text.as_bytes().last().unwrap() - b'0';
        Ok(Some(TextMask {
            extent: Extent::new(1, 1).unwrap(),
            coverage: vec![last * 25],
        }))
    }
}
fn clock_scene() -> Scene {
    Scene::new(
        Manifest {
            version: VERSION,
            extent: Extent::new(1, 1).unwrap(),
            layers: vec![Layer {
                id: 1,
                x: 0,
                y: 0,
                opacity: 255,
                content: Content::Text {
                    font: 1,
                    size_px: 1,
                    color: [255, 0, 0, 255],
                    text: "00:00:00".into(),
                },
            }],
            bindings: vec![Binding::Text {
                layer: 1,
                format: TextFormat::Clock24 { seconds: true },
            }],
        },
        vec![],
    )
    .unwrap()
}
#[test]
fn scene_session_clock_renders_real_pixel_and_excludes_hidden_time() {
    let mut session = SceneSession::new(
        clock_scene(),
        source(1, 1),
        size(1, 1, 1),
        StreamBudget { frame_bytes: 16 },
        PainterBudget {
            glyph_entries: 3,
            glyph_bytes: 3,
        },
    )
    .unwrap();
    let mut fonts = Glyphs::default();
    session.set_visible(true, sample(1000, 0)).unwrap();
    let p = session.permit().unwrap();
    let (_, t) = session
        .render_frame(&p, 1, sample(1000, 0), &mut fonts, 1)
        .unwrap();
    assert_eq!(t.running, Duration::ZERO);
    let lease = session.acquire().unwrap().unwrap();
    assert_eq!(lease.pixels(), &[255, 0, 0, 25]);
    assert_eq!(
        session.observe(lease.acknowledge().unwrap()),
        ReceiptObservation::FirstPresented
    );
    session
        .render_frame(&p, 2, sample(2000, 1000), &mut fonts, 1)
        .unwrap();
    let lease = session.acquire().unwrap().unwrap();
    assert_eq!(lease.pixels(), &[255, 0, 0, 50]);
    drop(lease);
    session.set_visible(false, sample(2000, 1000)).unwrap();
    assert!(matches!(
        session.render_frame(&p, 3, sample(5000, 4000), &mut fonts, 1),
        Err(StreamError::StalePermit)
    ));
    assert_eq!(fonts.0, ["00:00:01", "00:00:02"]);
    session.set_visible(true, sample(6000, 5000)).unwrap();
    let fresh = session.permit().unwrap();
    let (_, t) = session
        .render_frame(&fresh, 1, sample(6000, 5000), &mut fonts, 1)
        .unwrap();
    assert_eq!(t.running, Duration::from_secs(1));
    assert_eq!(fonts.0.last().unwrap(), "00:00:06");
    let lease = session.acquire().unwrap().unwrap();
    assert_eq!(lease.pixels(), &[255, 0, 0, 150]);
    session.replace_scene(clock_scene(), source(2, 1)).unwrap();
    assert_eq!(
        session.observe(lease.acknowledge().unwrap()),
        ReceiptObservation::Stale
    );
    session.resize(size(2, 2, 1)).unwrap();
    let fresh = session.permit().unwrap();
    let (_, t) = session
        .seek_frame(
            &fresh,
            1,
            sample(7000, 6000),
            Duration::from_secs(20),
            &mut fonts,
            1,
        )
        .unwrap();
    assert_eq!(t.playhead, Duration::from_secs(20));
    let lease = session.acquire().unwrap().unwrap();
    assert_eq!(lease.pixels(), &[255, 0, 0, 175, 0, 0, 0, 0]);
    drop(lease);
    session.close().unwrap();
    assert!(matches!(session.permit(), Err(StreamError::Closed)));
}

#[test]
fn rejects_pre_ticked_scene_without_retiring_current_session() {
    let budget = StreamBudget { frame_bytes: 16 };
    let painter = PainterBudget {
        glyph_entries: 3,
        glyph_bytes: 3,
    };
    let mut scene = clock_scene();
    scene.tick(sample(1000, 0), Tick::Pause).unwrap();
    assert!(matches!(
        SceneSession::new(scene, source(1, 1), size(1, 1, 1), budget, painter),
        Err(StreamError::SceneAlreadyStarted)
    ));
    let mut session =
        SceneSession::new(clock_scene(), source(1, 1), size(1, 1, 1), budget, painter).unwrap();
    session.set_visible(true, sample(2000, 1000)).unwrap();
    let permit = session.permit().unwrap();
    let mut scene = clock_scene();
    scene.tick(sample(0, 0), Tick::Frame).unwrap();
    assert_eq!(
        session.replace_scene(scene, source(2, 1)),
        Err(StreamError::SceneAlreadyStarted)
    );
    let mut fonts = Glyphs::default();
    session
        .render_frame(&permit, 1, sample(2000, 1000), &mut fonts, 1)
        .unwrap();
    assert_eq!(
        session.acquire().unwrap().unwrap().pixels(),
        &[255, 0, 0, 50]
    );
}
