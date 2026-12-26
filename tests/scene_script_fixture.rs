#![cfg(all(feature = "scene-script", not(target_arch = "wasm32")))]
//! Original clock/date text and generic handwritten 3x5 digit pixels.
//! No external score, image, font, wallpaper, network or current OS time.
use std::{collections::BTreeMap, sync::atomic::AtomicBool, time::Duration};
use wallpaper_surface_sdk::{
    Extent, dynamics::*, frame_stream::*, runtime::*, scene::*, scene_script::*,
};
const UTC_START: i64 = 1_798_318_798_000; // 2026-12-26 20:59:58 UTC, Moscow 23:59:58.
const CLOCK_COLOR: [u8; 4] = [200, 30, 10, 255];
const DATE_COLOR: [u8; 4] = [20, 180, 30, 255];
const CLOCK_BEFORE: &str = "23:59:58";
const DATE_BEFORE: &str = "2026-12-26";
const CLOCK_AFTER: &str = "00:00:02";
const DATE_AFTER: &str = "2026-12-27";
pub fn extent() -> Extent {
    Extent::new(40, 10).unwrap()
}
fn sample(delta_ms: u64) -> ClockInput {
    ClockInput {
        utc_millis: UTC_START + delta_ms as i64,
        offset_minutes: 180,
        monotonic: Duration::from_millis(delta_ms),
    }
}
fn pattern(c: u8) -> Option<[u8; 5]> {
    Some(match c {
        b'0' => [7, 5, 5, 5, 7],
        b'1' => [2, 6, 2, 2, 7],
        b'2' => [7, 1, 7, 4, 7],
        b'3' => [7, 1, 7, 1, 7],
        b'4' => [5, 5, 7, 1, 1],
        b'5' => [7, 4, 7, 1, 7],
        b'6' => [7, 4, 7, 5, 7],
        b'7' => [7, 1, 1, 1, 1],
        b'8' => [7, 5, 7, 5, 7],
        b'9' => [7, 5, 7, 1, 7],
        b':' => [0, 2, 0, 2, 0],
        b'-' => [0, 0, 7, 0, 0],
        _ => return None,
    })
}
fn bitmap(text: &str) -> Result<TextMask, SceneError> {
    let w = text.len() * 4;
    let e = Extent::new(w as u32, 5).map_err(|_| SceneError::RasterFailure)?;
    let mut coverage = vec![0; w * 5];
    for (i, c) in text.bytes().enumerate() {
        for (y, row) in pattern(c)
            .ok_or(SceneError::RasterFailure)?
            .into_iter()
            .enumerate()
        {
            for x in 0..3 {
                if row & (1 << (2 - x)) != 0 {
                    coverage[y * w + i * 4 + x] = 255;
                }
            }
        }
    }
    Ok(TextMask {
        extent: e,
        coverage,
    })
}
#[derive(Default)]
pub struct MidnightGlyphs {
    pub seen: Vec<String>,
}
impl TextRasterizer for MidnightGlyphs {
    fn rasterize(
        &mut self,
        font: u64,
        size_px: u32,
        text: &str,
    ) -> Result<Option<TextMask>, SceneError> {
        if font != 7 || size_px != 5 {
            return Err(SceneError::RasterFailure);
        }
        self.seen.push(text.into());
        if text.is_empty() {
            return Ok(None);
        }
        bitmap(text).map(Some)
    }
}
fn expected(clock: &str, date: &str) -> Vec<u8> {
    let mut frame = vec![0; extent().byte_len()];
    for (text, offset, color) in [(clock, 0, CLOCK_COLOR), (date, 5, DATE_COLOR)] {
        for (i, c) in text.bytes().enumerate() {
            for (y, row) in pattern(c).unwrap().into_iter().enumerate() {
                for x in 0..3 {
                    if row & (1 << (2 - x)) != 0 {
                        let pos = ((offset + y) * 40 + i * 4 + x) * 4;
                        frame[pos..pos + 4].copy_from_slice(&color);
                    }
                }
            }
        }
    }
    frame
}
fn strings(scene: &Scene) -> Vec<String> {
    scene
        .render_plan()
        .unwrap()
        .items()
        .filter_map(|item| match item {
            RenderItem::Text(layer) => match &layer.content {
                Content::Text { text, .. } => Some(text.clone()),
                _ => None,
            },
            _ => None,
        })
        .collect()
}
pub struct MidnightFixture {
    pub scene: Scene,
    session: SceneScriptSession,
    stream: FrameStream,
    glyphs: MidnightGlyphs,
    cancel: AtomicBool,
    old: Option<FramePermit>,
}
impl MidnightFixture {
    pub fn new() -> Self {
        let mut scene = Scene::new(
            Manifest {
                version: VERSION,
                extent: extent(),
                layers: vec![
                    Layer {
                        id: 1,
                        x: 0,
                        y: 0,
                        opacity: 255,
                        content: Content::Text {
                            font: 7,
                            size_px: 5,
                            color: CLOCK_COLOR,
                            text: String::new(),
                        },
                    },
                    Layer {
                        id: 2,
                        x: 0,
                        y: 5,
                        opacity: 255,
                        content: Content::Text {
                            font: 7,
                            size_px: 5,
                            color: DATE_COLOR,
                            text: String::new(),
                        },
                    },
                ],
                bindings: vec![],
            },
            vec![],
        )
        .unwrap();
        let targets = [
            PatchTarget {
                layer: 1,
                property: PatchProperty::Text,
            },
            PatchTarget {
                layer: 2,
                property: PatchProperty::Text,
            },
        ];
        let grant = scene.grant_patches(&targets, 32).unwrap();
        let source = r#"
        let calls=0;
        function pad(n){return String(n).padStart(2,'0');}
        export function update(){
          let d=new Date();let sec=d.getHours()*3600+d.getMinutes()*60+d.getSeconds();
          if(Math.abs(engine.timeOfDay-sec/86400)>0.0000000001||engine.runtime!==0||engine.frametime!==0||d.getUTCDate()!==26)throw Error('clock witness');
          calls++;
          if((calls===1&&d.getDate()!==26)||(calls===2&&d.getDate()!==27)||calls>2)throw Error('hidden callback or wrong local date');
          return {actions:[
            {kind:'text',layer:'1',value:[pad(d.getHours()),pad(d.getMinutes()),pad(d.getSeconds())].join(':')},
            {kind:'text',layer:'2',value:[String(d.getFullYear()),pad(d.getMonth()+1),pad(d.getDate())].join('-')}
          ]};
        }
        "#;
        let cancel = AtomicBool::new(false);
        prepare_scene_script_backend(&cancel).unwrap();
        let config = SceneScriptConfig {
            runtime: RuntimeBudget {
                properties: 1,
                key_bytes: 32,
                text_bytes: 32,
                host_events: 1,
                audio_bands: 16,
                timers: 0,
                callbacks_per_frame: 5,
                actions_per_frame: 4,
            },
            sandbox: SceneScriptBudget {
                wasm_memory_bytes: 8 * 1024 * 1024,
                heap_bytes: 4 * 1024 * 1024,
                stack_bytes: 256 * 1024,
                input_bytes: 4096,
                output_bytes: 4096,
                fuel: 100_000_000,
                timeout: Duration::from_secs(2),
            },
            binding: None,
            seed: 1,
        };
        let session = SceneScriptSession::new(
            &scene,
            grant,
            BTreeMap::new(),
            source,
            sample(0),
            config,
            &cancel,
        )
        .unwrap();
        let stream = FrameStream::new(
            StreamSource { id: 1, revision: 1 },
            StreamSize {
                serial: 1,
                extent: extent(),
            },
            StreamBudget {
                frame_bytes: extent().byte_len(),
            },
        )
        .unwrap();
        Self {
            scene,
            session,
            stream,
            glyphs: MidnightGlyphs::default(),
            cancel,
            old: None,
        }
    }
    fn publish(&mut self, p: &FramePermit, clock: &str, date: &str) -> Vec<u8> {
        assert_eq!(strings(&self.scene), [clock, date]);
        let frame = self.scene.render(&mut self.glyphs).unwrap();
        assert_eq!(frame.pixels, expected(clock, date));
        self.stream.offer(p, 1, &frame.pixels).unwrap();
        let lease = self.stream.acquire().unwrap().unwrap();
        assert_eq!(lease.pixels(), frame.pixels);
        assert_eq!(
            self.stream.observe(lease.acknowledge().unwrap()),
            ReceiptObservation::FirstPresented
        );
        frame.pixels
    }
    pub fn first(&mut self) -> Vec<u8> {
        let (_, r) = self
            .session
            .advance(&mut self.scene, sample(0), Tick::Frame, &[], &self.cancel)
            .unwrap();
        assert_eq!(r.committed_patches, 2);
        self.stream.set_visible(true).unwrap();
        let p = self.stream.permit().unwrap();
        let pixels = self.publish(&p, CLOCK_BEFORE, DATE_BEFORE);
        self.old = Some(p);
        pixels
    }
    pub fn hide(&mut self) {
        let (_, r) = self
            .session
            .advance(&mut self.scene, sample(0), Tick::Pause, &[], &self.cancel)
            .unwrap();
        assert!(r.paused);
        assert_eq!(r.callbacks, 0);
        assert_eq!(self.glyphs.seen, [CLOCK_BEFORE, DATE_BEFORE]);
        self.stream.set_visible(false).unwrap();
        assert!(matches!(self.stream.acquire(), Err(StreamError::Hidden)));
    }
    pub fn reveal(&mut self) -> Vec<u8> {
        let (timing, r) = self
            .session
            .advance(
                &mut self.scene,
                sample(4000),
                Tick::Resume,
                &[],
                &self.cancel,
            )
            .unwrap();
        assert_eq!(timing.running, Duration::ZERO);
        assert_eq!(r.callbacks, 1);
        assert_eq!(r.committed_patches, 2);
        self.stream.set_visible(true).unwrap();
        assert!(matches!(
            self.stream
                .offer(self.old.as_ref().unwrap(), 2, &vec![0; extent().byte_len()]),
            Err(StreamError::StalePermit)
        ));
        let p = self.stream.permit().unwrap();
        let pixels = self.publish(&p, CLOCK_AFTER, DATE_AFTER);
        assert_eq!(
            self.glyphs.seen,
            [CLOCK_BEFORE, DATE_BEFORE, CLOCK_AFTER, DATE_AFTER]
        );
        pixels
    }
}
impl Default for MidnightFixture {
    fn default() -> Self {
        Self::new()
    }
}
