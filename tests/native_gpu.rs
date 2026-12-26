#![cfg(all(feature = "native-gpu", not(target_arch = "wasm32")))]
use std::{
    future::Future,
    pin::pin,
    sync::{Arc, mpsc},
    task::{Context, Poll, Wake, Waker},
    thread,
    time::Duration,
};
use wallpaper_surface_sdk::{
    Extent,
    dynamics::{ClockInput, Tick},
    native_gpu::{GpuBudget, GpuError, GpuFrame, NativeRenderer, wgpu},
    scene::*,
    texture::*,
};
struct ThreadWake(thread::Thread);
impl Wake for ThreadWake {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }
}
fn block_on<F: Future>(future: F) -> F::Output {
    let waker = Waker::from(Arc::new(ThreadWake(thread::current())));
    let mut context = Context::from_waker(&waker);
    let mut future = pin!(future);
    loop {
        match future.as_mut().poll(&mut context) {
            Poll::Ready(v) => return v,
            Poll::Pending => thread::park_timeout(Duration::from_millis(10)),
        }
    }
}
struct NoText;
impl TextRasterizer for NoText {
    fn rasterize(&mut self, _: u64, _: u32, _: &str) -> Result<Option<TextMask>, SceneError> {
        panic!("no text")
    }
}
fn sprite_fixture() -> Vec<u8> {
    let mut b = b"TEXV0005\0TEXI0001\0".to_vec();
    for word in [0u32, 5, 4, 1, 4, 1, 0] {
        b.extend_from_slice(&word.to_le_bytes());
    }
    b.extend_from_slice(b"TEXB0001\0");
    for word in [1u32, 1, 4, 1, 16] {
        b.extend_from_slice(&word.to_le_bytes());
    }
    b.extend_from_slice(&[
        200, 30, 0, 255, 0, 160, 20, 128, 0, 0, 250, 255, 230, 200, 50, 128,
    ]);
    b.extend_from_slice(b"TEXS0001\0");
    b.extend_from_slice(&2u32.to_le_bytes());
    for x in [0u32, 2] {
        for word in [0, 0.5f32.to_bits(), x, 0, 2, 0, 0, 1] {
            b.extend_from_slice(&word.to_le_bytes());
        }
    }
    b
}
fn readback(frame: GpuFrame<'_>) -> Vec<u8> {
    let width = frame.extent.width();
    let height = frame.extent.height();
    let row = width * 4;
    let padded =
        row.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let buffer = frame.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("synthetic GPU proof readback only"),
        size: u64::from(padded) * u64::from(height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = frame.device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: frame.texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    let sub = frame.queue.submit([encoder.finish()]);
    let slice = buffer.slice(..);
    let (tx, rx) = mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| tx.send(r).unwrap());
    let _ = frame
        .device
        .poll(wgpu::Maintain::WaitForSubmissionIndex(sub));
    rx.recv_timeout(Duration::from_secs(5)).unwrap().unwrap();
    let mapped = slice.get_mapped_range();
    let mut out = Vec::new();
    for y in 0..height as usize {
        let offset = y * padded as usize;
        out.extend_from_slice(&mapped[offset..offset + row as usize]);
    }
    drop(mapped);
    buffer.unmap();
    out
}
fn clock(ms: u64) -> ClockInput {
    ClockInput {
        utc_millis: ms as i64,
        offset_minutes: 0,
        monotonic: Duration::from_millis(ms),
    }
}
#[test]
#[ignore = "requires explicit native GPU probe on a host with a real adapter"]
fn real_headless_gpu_same_scene_plan_pixel_equivalence_and_reuse() {
    block_on(async {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::PRIMARY,
            ..Default::default()
        });
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: None,
                force_fallback_adapter: false,
            })
            .await
            .expect("native GPU adapter");
        let info = adapter.get_info();
        println!(
            "native adapter {:?} {:?} {} vendor={:#x}",
            info.backend, info.device_type, info.name, info.vendor
        );
        assert_ne!(
            info.device_type,
            wgpu::DeviceType::Cpu,
            "not a software-only proof"
        );
        let (device, queue) = adapter
            .request_device(
                &wgpu::DeviceDescriptor {
                    label: Some("wallpaper synthetic headless only"),
                    required_features: wgpu::Features::empty(),
                    required_limits: wgpu::Limits::default(),
                    memory_hints: Default::default(),
                },
                None,
            )
            .await
            .unwrap();
        {
            use wallpaper_surface_sdk::native_gpu::compressed::{
                BcUploadBudget, BcUploadError, NativeBcTexture,
            };
            let bytes = bc_mip_fixture(7, &[bc_block(7, 0), bc_block(7, 1), bc_block(7, 2)]);
            let chain = TextureMipChain::parse(
                &bytes,
                MipBudget {
                    levels: 3,
                    texture: TextureBudget { rgba_bytes: 64 },
                },
            )
            .unwrap();
            assert!(matches!(
                NativeBcTexture::upload_display_encoded_unorm(
                    &device,
                    &queue,
                    &chain,
                    BcUploadBudget {
                        mip_levels: 3,
                        block_bytes: 24
                    }
                )
                .await,
                Err(BcUploadError::UnsupportedDevice)
            ));
        }
        let mut gpu = NativeRenderer::new(
            device,
            queue,
            GpuBudget {
                slots: 2,
                source_bytes: 1024,
                work_bytes: 32768,
                layers: 12,
                pixel_blends: 4096,
            },
        )
        .await
        .unwrap();
        let sprite_bytes = sprite_fixture();
        let sheet = SpriteSheet::parse(
            &sprite_bytes,
            SpriteBudget {
                texture: TextureBudget { rgba_bytes: 16 },
                frames: 2,
                table_bytes: 64,
            },
        )
        .unwrap();
        let image = ImageResource {
            id: 1,
            extent: Extent::new(2, 2).unwrap(),
            pixels: vec![
                255, 0, 0, 255, 0, 200, 0, 128, 0, 0, 255, 64, 255, 255, 255, 0,
            ],
        };
        let sprite = sheet.to_resource(2).unwrap();
        let extent = Extent::new(6, 4).unwrap();
        let manifest = Manifest {
            version: VERSION,
            extent,
            layers: vec![
                Layer {
                    id: 1,
                    x: -1,
                    y: 0,
                    opacity: 255,
                    content: Content::Image { resource: 1 },
                },
                Layer {
                    id: 2,
                    x: 1,
                    y: 1,
                    opacity: 170,
                    content: Content::Image { resource: 1 },
                },
                Layer {
                    id: 3,
                    x: 3,
                    y: 0,
                    opacity: 255,
                    content: Content::Image { resource: 2 },
                },
                Layer {
                    id: 4,
                    x: 4,
                    y: 2,
                    opacity: 200,
                    content: Content::Image { resource: 2 },
                },
            ],
            bindings: vec![],
        };
        let placements = [
            ImagePlacement {
                layer: 1,
                scaled_extent: Extent::new(4, 4).unwrap(),
                quarter_turns: 0,
                sampling: ImageSampling::Nearest,
                tint: [255; 3],
            },
            ImagePlacement {
                layer: 2,
                scaled_extent: Extent::new(3, 2).unwrap(),
                quarter_turns: 1,
                sampling: ImageSampling::Linear,
                tint: [128, 200, 255],
            },
            ImagePlacement {
                layer: 4,
                scaled_extent: Extent::new(3, 2).unwrap(),
                quarter_turns: 2,
                sampling: ImageSampling::Linear,
                tint: [255, 128, 255],
            },
        ];
        let mut scene = Scene::new_with_sprite_assets(
            manifest,
            vec![image, sprite],
            &placements,
            &[SpriteAssetBinding {
                resource: 2,
                timeline: sheet.timeline(),
            }],
        )
        .unwrap();
        for (i, t) in [0, 500, 700, 1100].into_iter().enumerate() {
            scene.tick(clock(t), Tick::Frame).unwrap();
            if i == 3 {
                scene.resize(Extent::new(7, 5).unwrap()).unwrap();
            }
            let expected = scene.render(&mut NoText).unwrap();
            let pixels = readback(gpu.render(&scene.render_plan().unwrap()).await.unwrap());
            assert_eq!(pixels, expected.pixels, "exact GPU reference frame {i}");
        }
        let stats = gpu.stats();
        println!("native proof counters {stats:?}");
        assert_eq!(
            (
                stats.submitted_frames,
                stats.source_uploads,
                stats.uploaded_source_bytes,
                stats.frame_slot_allocations
            ),
            (4, 2, 32, 4)
        );
        assert_eq!(stats.retained_source_bytes, 32);
        assert!(stats.layer_dispatches >= 12 && stats.slot_waits >= 2);
        // Owner identity differs even if resource ID is reused; old cache must not leak.
        let replacement = Scene::new(
            Manifest {
                version: VERSION,
                extent: Extent::new(1, 1).unwrap(),
                layers: vec![Layer {
                    id: 1,
                    x: 0,
                    y: 0,
                    opacity: 255,
                    content: Content::Image { resource: 1 },
                }],
                bindings: vec![],
            },
            vec![ImageResource {
                id: 1,
                extent: Extent::new(1, 1).unwrap(),
                pixels: vec![5, 7, 9, 255],
            }],
        )
        .unwrap();
        assert_eq!(
            readback(
                gpu.render(&replacement.render_plan().unwrap())
                    .await
                    .unwrap()
            ),
            [5, 7, 9, 255]
        );
        assert_eq!(gpu.stats().source_uploads, 3);
        let text = Scene::new(
            Manifest {
                version: VERSION,
                extent: Extent::new(1, 1).unwrap(),
                layers: vec![Layer {
                    id: 1,
                    x: 0,
                    y: 0,
                    opacity: 255,
                    content: Content::Text {
                        font: 0,
                        size_px: 1,
                        color: [255; 4],
                        text: "A".into(),
                    },
                }],
                bindings: vec![],
            },
            vec![],
        )
        .unwrap();
        assert!(matches!(
            gpu.render(&text.render_plan().unwrap()).await,
            Err(GpuError::UnsupportedText)
        ));
        assert_eq!(gpu.stats().source_uploads, 3);
        gpu.close();
        assert_eq!(gpu.stats().retained_source_bytes, 0);
        assert_eq!(gpu.stats().retained_work_bytes, 0);
        assert!(matches!(
            gpu.render(&replacement.render_plan().unwrap()).await,
            Err(GpuError::Closed)
        ));
    })
}

struct ClockFont {
    calls: u64,
}
impl TextRasterizer for ClockFont {
    fn rasterize(
        &mut self,
        font: u64,
        size: u32,
        text: &str,
    ) -> Result<Option<TextMask>, SceneError> {
        assert_eq!((font, size), (77, 1));
        self.calls += 1;
        let mut coverage = Vec::new();
        for c in text.chars() {
            coverage.extend_from_slice(match c {
                '0' => &[255, 64, 255],
                '1' => &[0, 128, 255],
                ':' => &[0, 255, 0],
                _ => return Err(SceneError::RasterFailure),
            });
        }
        Ok(Some(TextMask {
            extent: Extent::new(coverage.len() as u32, 1).unwrap(),
            coverage,
        }))
    }
}
#[test]
#[ignore = "requires explicit native GPU probe on a host with a real adapter"]
fn real_headless_gpu_clock_text_rgba_exact_and_cached_r8_masks() {
    block_on(async {
        use wallpaper_surface_sdk::{
            dynamics::{Binding, TextFormat},
            native_gpu::GpuTextBudget,
        };
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::PRIMARY,
            ..Default::default()
        });
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: None,
                force_fallback_adapter: false,
            })
            .await
            .expect("native GPU adapter");
        let info = adapter.get_info();
        println!(
            "native glyph adapter {:?} {:?} {}",
            info.backend, info.device_type, info.name
        );
        assert_ne!(info.device_type, wgpu::DeviceType::Cpu);
        let (device, queue) = adapter
            .request_device(
                &wgpu::DeviceDescriptor {
                    label: Some("wallpaper synthetic clock"),
                    required_features: wgpu::Features::empty(),
                    required_limits: wgpu::Limits::default(),
                    memory_hints: Default::default(),
                },
                None,
            )
            .await
            .unwrap();
        let mut gpu = NativeRenderer::new(
            device,
            queue,
            GpuBudget {
                slots: 2,
                source_bytes: 64,
                work_bytes: 32768,
                layers: 4,
                pixel_blends: 4096,
            },
        )
        .await
        .unwrap();
        let extent = Extent::new(26, 2).unwrap();
        let manifest = Manifest {
            version: VERSION,
            extent,
            layers: vec![
                Layer {
                    id: 1,
                    x: 0,
                    y: 0,
                    opacity: 255,
                    content: Content::Image { resource: 1 },
                },
                Layer {
                    id: 2,
                    x: 1,
                    y: 0,
                    opacity: 155,
                    content: Content::Text {
                        font: 77,
                        size_px: 1,
                        color: [255, 0, 0, 200],
                        text: "00:00:00".into(),
                    },
                },
                Layer {
                    id: 3,
                    x: 0,
                    y: 1,
                    opacity: 211,
                    content: Content::Text {
                        font: 77,
                        size_px: 1,
                        color: [0, 200, 255, 179],
                        text: "00:00:00".into(),
                    },
                },
            ],
            bindings: vec![
                Binding::Text {
                    layer: 2,
                    format: TextFormat::Clock24 { seconds: true },
                },
                Binding::Text {
                    layer: 3,
                    format: TextFormat::Clock24 { seconds: true },
                },
            ],
        };
        let mut scene = Scene::new_with_image_placements(
            manifest,
            vec![ImageResource {
                id: 1,
                extent: Extent::new(1, 1).unwrap(),
                pixels: vec![10, 20, 30, 255],
            }],
            &[ImagePlacement {
                layer: 1,
                scaled_extent: extent,
                quarter_turns: 0,
                sampling: ImageSampling::Nearest,
                tint: [255; 3],
            }],
        )
        .unwrap();
        let b = GpuTextBudget {
            entries: 2,
            coverage_bytes: 48,
            key_bytes: 16,
            frame_key_bytes: 16,
        };
        let mut font = ClockFont { calls: 0 };
        for (mono, utc, revision) in [(0, 0, 1), (1000, 1000, 1), (2000, 0, 1), (3000, 0, 2)] {
            scene
                .tick(
                    ClockInput {
                        utc_millis: utc,
                        offset_minutes: 0,
                        monotonic: Duration::from_millis(mono),
                    },
                    Tick::Frame,
                )
                .unwrap();
            let expected = scene.render(&mut ClockFont { calls: 0 }).unwrap();
            let out = readback(
                gpu.render_with_text(&scene.render_plan().unwrap(), &mut font, revision, b)
                    .await
                    .unwrap(),
            );
            assert_eq!(out, expected.pixels, "clock glyph RGBA exact mono {mono}");
        }
        let stats = gpu.stats();
        println!("native R8 glyph counters {stats:?}");
        assert_eq!(
            (
                font.calls,
                stats.glyph_rasterizations,
                stats.glyph_cache_hits,
                stats.glyph_uploads,
                stats.uploaded_glyph_bytes,
                stats.glyph_evictions,
                stats.retained_glyph_entries,
                stats.retained_glyph_bytes,
                stats.retained_glyph_key_bytes
            ),
            (3, 3, 5, 3, 72, 2, 1, 24, 8)
        );
        assert_eq!(
            (
                stats.source_uploads,
                stats.uploaded_source_bytes,
                stats.retained_source_bytes
            ),
            (1, 4, 4)
        );
        assert!(matches!(
            gpu.render_with_text(
                &scene.render_plan().unwrap(),
                &mut font,
                2,
                GpuTextBudget { entries: 0, ..b }
            )
            .await,
            Err(GpuError::Budget)
        ));
        assert_eq!(gpu.stats(), stats);
        gpu.close();
        assert_eq!(
            (
                gpu.stats().retained_glyph_entries,
                gpu.stats().retained_glyph_bytes,
                gpu.stats().retained_source_bytes
            ),
            (0, 0, 0)
        );
    })
}
#[test]
#[ignore = "requires explicit native GPU probe on a host with a real adapter"]
fn real_headless_gpu_solid_particle_playhead_overlay_exact_no_texture_uploads() {
    use wallpaper_surface_sdk::{native_gpu::GpuParticleOverlay, particles::*};
    block_on(async {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::PRIMARY,
            ..Default::default()
        });
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: None,
                force_fallback_adapter: false,
            })
            .await
            .unwrap();
        let info = adapter.get_info();
        assert_ne!(info.device_type, wgpu::DeviceType::Cpu);
        eprintln!(
            "native particle adapter {:?} {:?} {}",
            info.backend, info.device_type, info.name
        );
        let (device, queue) = adapter
            .request_device(
                &wgpu::DeviceDescriptor {
                    label: Some("synthetic particle proof"),
                    required_features: wgpu::Features::empty(),
                    required_limits: wgpu::Limits::default(),
                    memory_hints: Default::default(),
                },
                None,
            )
            .await
            .unwrap();
        let budget = GpuBudget {
            slots: 2,
            source_bytes: 64,
            work_bytes: 32768,
            layers: 12,
            pixel_blends: 512,
        };
        let mut gpu = NativeRenderer::new(device.clone(), queue.clone(), budget)
            .await
            .unwrap();
        let extent = Extent::new(4, 4).unwrap();
        let scene = Scene::new(
            Manifest {
                version: VERSION,
                extent,
                layers: vec![Layer {
                    id: 1,
                    x: 0,
                    y: 0,
                    opacity: 255,
                    content: Content::Image { resource: 1 },
                }],
                bindings: vec![],
            },
            vec![ImageResource {
                id: 1,
                extent,
                pixels: [23, 31, 37, 96].repeat(16),
            }],
        )
        .unwrap();
        let sampler_program = ParticleProgram::new(Emitter {
            seed: 73,
            rate_per_second: 2,
            max_count: 4,
            lifetime: Duration::from_secs(2),
            prewarm: Duration::ZERO,
            origin: [0.5, 1.5],
            half_extent: [0., 0.],
            velocity_min: [1., 0.],
            velocity_max: [1., 0.],
            gravity: [0., 0.],
            size_px: 3,
            color: [210, 90, 20, 128],
            fade_in_permille: 0,
            fade_out_start_permille: 500,
        })
        .unwrap();
        let mut sampler = ParticleSampler::new(sampler_program);
        let mut painter = ParticlePainter::default();
        let base = scene.render(&mut NoText).unwrap();
        let plan = scene.render_plan().unwrap();
        let mut prior = None;
        let mut baseline_frames = Vec::new();
        for (i, t) in [0, 500, 1000, 1000, 500, 4000].into_iter().enumerate() {
            let frame = sampler.sample(Duration::from_millis(t), 4).unwrap();
            let expected = painter
                .render(
                    extent,
                    &base.pixels,
                    frame.particles,
                    ParticlePaintBudget {
                        rgba_bytes: 64,
                        pixel_blends: 512,
                    },
                )
                .unwrap();
            let got = readback(
                gpu.render_with_particles(
                    &plan,
                    GpuParticleOverlay {
                        particles: frame.particles,
                        live_particles: 4,
                    },
                )
                .await
                .unwrap(),
            );
            assert_eq!(got, expected.pixels, "particle frame {i}");
            if i == 3 {
                assert_eq!(Some(&got), prior.as_ref());
            }
            baseline_frames.push(got.clone());
            prior = Some(got);
        }
        let stats = gpu.stats();
        let cpu = painter.stats();
        println!(
            "native particle counters {stats:?}, CPU {cpu:?}, sample {:?}",
            sampler.stats()
        );
        assert_eq!(stats.submitted_frames, 6);
        assert_eq!(
            (
                stats.particle_dispatches as u128,
                stats.particle_pixel_visits
            ),
            (cpu.sprites_drawn, cpu.pixels_blended)
        );
        assert!(stats.particle_dispatches > 0);
        assert_eq!(
            (
                stats.source_uploads,
                stats.uploaded_source_bytes,
                stats.retained_source_bytes
            ),
            (1, 64, 64)
        );
        assert!(sampler.stats().unchanged_playhead_hits >= 1);
        let sample = sampler.sample(Duration::from_millis(1000), 4).unwrap();
        assert!(matches!(
            gpu.render_with_particles(
                &plan,
                GpuParticleOverlay {
                    particles: sample.particles,
                    live_particles: 0
                }
            )
            .await,
            Err(GpuError::Budget)
        ));
        assert_eq!(gpu.stats(), stats);
        let invalid = [Particle {
            id: 0,
            center: [f64::NAN, 0.],
            age_seconds: 0.,
            size_px: 1,
            color: [0; 4],
        }];
        assert!(matches!(
            gpu.render_with_particles(
                &plan,
                GpuParticleOverlay {
                    particles: &invalid,
                    live_particles: 1
                }
            )
            .await,
            Err(GpuError::Particle(ParticleError::InvalidParticle))
        ));
        assert_eq!(gpu.stats(), stats);
        gpu.close();
        assert_eq!(gpu.stats().retained_source_bytes, 0);
        assert!(matches!(
            NativeRenderer::new_with_parameter_reserve(
                device.clone(),
                queue.clone(),
                GpuBudget {
                    work_bytes: 1,
                    ..budget
                },
                5
            )
            .await,
            Err(GpuError::Budget)
        ));
        assert!(matches!(
            NativeRenderer::new_with_parameter_reserve(device.clone(), queue.clone(), budget, 13)
                .await,
            Err(GpuError::Budget)
        ));
        let mut reserved = NativeRenderer::new_with_parameter_reserve(device, queue, budget, 5)
            .await
            .unwrap();
        let mut sampler = ParticleSampler::new(sampler_program);
        for (i, t) in [0, 500, 1000, 1000, 500, 4000].into_iter().enumerate() {
            let frame = sampler.sample(Duration::from_millis(t), 4).unwrap();
            let got = readback(
                reserved
                    .render_with_particles(
                        &plan,
                        GpuParticleOverlay {
                            particles: frame.particles,
                            live_particles: 4,
                        },
                    )
                    .await
                    .unwrap(),
            );
            assert_eq!(got, baseline_frames[i], "capacity A/B same frame {i}");
        }
        let reserve_stats = reserved.stats();
        println!(
            "native parameter reserve A/B incremental allocations={} bytes={} reserved allocations={} bytes={}",
            stats.parameter_allocations,
            stats.retained_work_bytes,
            reserve_stats.parameter_allocations,
            reserve_stats.retained_work_bytes
        );
        assert_eq!(
            (
                stats.parameter_allocations,
                reserve_stats.parameter_allocations
            ),
            (6, 2)
        );
        assert_eq!(
            (stats.retained_work_bytes, reserve_stats.retained_work_bytes),
            (2816, 3328)
        );
        assert_eq!(
            (
                stats.particle_dispatches,
                stats.particle_pixel_visits,
                stats.uploaded_source_bytes
            ),
            (
                reserve_stats.particle_dispatches,
                reserve_stats.particle_pixel_visits,
                reserve_stats.uploaded_source_bytes
            )
        );
        reserved.close();
    });
}
fn bc_block(format: u32, pattern: u8) -> Vec<u8> {
    let mut b = Vec::new();
    if format == 6 {
        b.extend_from_slice(&[0x8f, 0x80, 0x8f, 0x80, 0x8f, 0x80, 0x8f, 0x80]);
    }
    if format == 4 {
        b.extend_from_slice(&[0, 255]);
        let mut bits = 0u64;
        for i in 0..16 {
            bits |= u64::from([0u8, 1, 6, 7][(i + pattern as usize) % 4]) << (3 * i);
        }
        b.extend_from_slice(&bits.to_le_bytes()[..6]);
    }
    let (a, c) = if format == 7 {
        (0x001fu16, 0xf800u16)
    } else {
        (0xf800u16, 0x001fu16)
    };
    b.extend_from_slice(&a.to_le_bytes());
    b.extend_from_slice(&c.to_le_bytes());
    let idx = if format == 7 {
        [0u8, 1, 3, 3]
    } else {
        [0u8, 1, 0, 1]
    };
    let mut bits = 0u32;
    for i in 0..16 {
        bits |= u32::from(idx[(i + pattern as usize) % 4]) << (i * 2);
    }
    b.extend_from_slice(&bits.to_le_bytes());
    b
}
fn bc_mip_fixture(format: u32, blocks: &[Vec<u8>]) -> Vec<u8> {
    let mut b = b"TEXV0005\0TEXI0001\0".to_vec();
    for w in [format, 0, 4, 4, 4, 4, 0] {
        b.extend_from_slice(&w.to_le_bytes());
    }
    b.extend_from_slice(b"TEXB0001\0");
    for w in [1u32, blocks.len() as u32] {
        b.extend_from_slice(&w.to_le_bytes());
    }
    for (i, p) in blocks.iter().enumerate() {
        let n = 4u32 >> i;
        for w in [n, n, p.len() as u32] {
            b.extend_from_slice(&w.to_le_bytes());
        }
        b.extend_from_slice(p);
    }
    b
}
#[test]
#[ignore = "requires explicit native BC capable GPU probe"]
fn real_headless_native_bc_mips_endpoints_alpha_and_payload_sizes() {
    use wallpaper_surface_sdk::native_gpu::compressed::*;
    block_on(async {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::PRIMARY,
            ..Default::default()
        });
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: None,
                force_fallback_adapter: false,
            })
            .await
            .unwrap();
        let info = adapter.get_info();
        assert_ne!(info.device_type, wgpu::DeviceType::Cpu);
        assert!(
            adapter
                .features()
                .contains(wgpu::Features::TEXTURE_COMPRESSION_BC),
            "test requires capable actual GPU"
        );
        eprintln!(
            "native BC adapter {:?} {:?} {}",
            info.backend, info.device_type, info.name
        );
        let (device, queue) = adapter
            .request_device(
                &wgpu::DeviceDescriptor {
                    label: Some("synthetic BC proof"),
                    required_features: wgpu::Features::TEXTURE_COMPRESSION_BC,
                    required_limits: wgpu::Limits::default(),
                    memory_hints: Default::default(),
                },
                None,
            )
            .await
            .unwrap();
        let shader=device.create_shader_module(wgpu::ShaderModuleDescriptor{label:Some("BC mip synthetic observation only"),source:wgpu::ShaderSource::Wgsl(r#"
@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var<storage,read_write> output:array<u32>;
@compute @workgroup_size(32) fn main(@builtin(global_invocation_id) id:vec3<u32>){
    let i=id.x;if i>=21u{return;}
    var level=0u;var x=i%4u;var y=i/4u;
    if i>=16u { level=1u;x=(i-16u)%2u;y=(i-16u)/2u; }
    if i==20u {level=2u;x=0u;y=0u;}
    let s=vec4<u32>(round(clamp(textureLoad(source,vec2<i32>(i32(x),i32(y)),i32(level)),vec4<f32>(0.0),vec4<f32>(1.0))*255.0));
    output[i]=s.r|(s.g<<8u)|(s.b<<16u)|(s.a<<24u);
}
"#.into())});
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("test BC textureLoad"),
            layout: None,
            module: &shader,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
        let buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("test observed texels"),
            size: 84,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let read = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("test readback only"),
            size: 84,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let canvas = Extent::new(6, 4).unwrap();
        let base = ImageResource {
            id: 1,
            extent: canvas,
            pixels: [31, 41, 53, 112].repeat(24),
        };
        let base_layer = Layer {
            id: 1,
            x: 0,
            y: 0,
            opacity: 255,
            content: Content::Image { resource: 1 },
        };
        let base_scene = Scene::new(
            Manifest {
                version: VERSION,
                extent: canvas,
                layers: vec![base_layer.clone()],
                bindings: vec![],
            },
            vec![base.clone()],
        )
        .unwrap();
        let gpu_budget = GpuBudget {
            slots: 2,
            source_bytes: 144,
            work_bytes: 32768,
            layers: 8,
            pixel_blends: 512,
        };
        let mut renderer = NativeRenderer::new(device.clone(), queue.clone(), gpu_budget)
            .await
            .unwrap();
        let mut first_bc = None;
        for format in [7, 6, 4] {
            let bytes = bc_mip_fixture(
                format,
                &[
                    bc_block(format, 0),
                    bc_block(format, 1),
                    bc_block(format, 2),
                ],
            );
            let chain = TextureMipChain::parse(
                &bytes,
                MipBudget {
                    levels: 3,
                    texture: TextureBudget { rgba_bytes: 64 },
                },
            )
            .unwrap();
            let block_bytes = if format == 7 { 24 } else { 48 };
            let b = BcUploadBudget {
                mip_levels: 3,
                block_bytes,
            };
            assert!(matches!(
                NativeBcTexture::upload_display_encoded_unorm(
                    &device,
                    &queue,
                    &chain,
                    BcUploadBudget {
                        block_bytes: block_bytes - 1,
                        ..b
                    }
                )
                .await,
                Err(BcUploadError::Budget)
            ));
            assert!(matches!(
                NativeBcTexture::upload_display_encoded_unorm(
                    &device,
                    &queue,
                    &chain,
                    BcUploadBudget { mip_levels: 2, ..b }
                )
                .await,
                Err(BcUploadError::Budget)
            ));
            let asset = NativeBcTexture::upload_display_encoded_unorm(&device, &queue, &chain, b)
                .await
                .unwrap();
            assert_eq!(asset.uploaded_block_bytes(), block_bytes);
            assert_eq!(asset.mip_levels(), 3);
            let view = asset.texture().create_view(&Default::default());
            let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("test BC mip view"),
                layout: &pipeline.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: buf.as_entire_binding(),
                    },
                ],
            });
            let mut encoder = device.create_command_encoder(&Default::default());
            {
                let mut pass = encoder.begin_compute_pass(&Default::default());
                pass.set_pipeline(&pipeline);
                pass.set_bind_group(0, &bind, &[]);
                pass.dispatch_workgroups(1, 1, 1);
            }
            encoder.copy_buffer_to_buffer(&buf, 0, &read, 0, 84);
            let sub = queue.submit([encoder.finish()]);
            let slice = read.slice(..);
            let (tx, rx) = mpsc::channel();
            slice.map_async(wgpu::MapMode::Read, move |r| tx.send(r).unwrap());
            let _ = device.poll(wgpu::Maintain::WaitForSubmissionIndex(sub));
            rx.recv_timeout(Duration::from_secs(5)).unwrap().unwrap();
            let mapped = slice.get_mapped_range();
            let actual = mapped.to_vec();
            drop(mapped);
            read.unmap();
            let mut expected = Vec::new();
            for level in chain.levels() {
                expected.extend(level.to_resource(1).unwrap().pixels);
            }
            assert_eq!(
                actual, expected,
                "BC format {format} all three logical mips exact endpoint/alpha bytes"
            );
            assert_eq!(actual.len(), 84);
            let before = renderer.stats();
            for x in [-1, 0] {
                let layer_desc = [(0u32, x, 0, 255u8), (1, 2, 1, 128), (2, 3, 2, 173)];
                let bc: Vec<_> = layer_desc
                    .iter()
                    .map(|&(mip_level, x, y, opacity)| {
                        wallpaper_surface_sdk::native_gpu::GpuBcLayer {
                            texture: &asset,
                            mip_level,
                            x,
                            y,
                            opacity,
                        }
                    })
                    .collect();
                let mut layers = vec![base_layer.clone()];
                let mut images = vec![base.clone()];
                for (i, &(mip, x, y, opacity)) in layer_desc.iter().enumerate() {
                    let id = i as u64 + 2;
                    layers.push(Layer {
                        id,
                        x,
                        y,
                        opacity,
                        content: Content::Image { resource: id },
                    });
                    images.push(chain.levels()[mip as usize].to_resource(id).unwrap());
                }
                let reference = Scene::new(
                    Manifest {
                        version: VERSION,
                        extent: canvas,
                        layers,
                        bindings: vec![],
                    },
                    images,
                )
                .unwrap();
                let expected = reference.render(&mut NoText).unwrap();
                let got = readback(
                    renderer
                        .render_with_bc_layers(&base_scene.render_plan().unwrap(), &bc)
                        .await
                        .unwrap(),
                );
                assert_eq!(
                    got, expected.pixels,
                    "native BC composited layer bytes format {format} x{x}"
                );
            }
            let stats = renderer.stats();
            assert_eq!(stats.bc_dispatches - before.bc_dispatches, 6);
            assert_eq!(stats.bc_pixel_visits - before.bc_pixel_visits, 38);
            assert_eq!(
                (stats.borrowed_bc_textures, stats.borrowed_bc_bytes),
                (1, block_bytes)
            );
            assert_eq!(
                (
                    stats.source_uploads,
                    stats.uploaded_source_bytes,
                    stats.retained_source_bytes
                ),
                (1, 96, 96)
            );
            let bad = [wallpaper_surface_sdk::native_gpu::GpuBcLayer {
                texture: &asset,
                mip_level: 3,
                x: 0,
                y: 0,
                opacity: 255,
            }];
            assert!(matches!(
                renderer
                    .render_with_bc_layers(&base_scene.render_plan().unwrap(), &bad)
                    .await,
                Err(GpuError::InvalidMip)
            ));
            assert_eq!(renderer.stats(), stats);
            if let Some(first) = &first_bc {
                let too_large = [
                    wallpaper_surface_sdk::native_gpu::GpuBcLayer {
                        texture: first,
                        mip_level: 0,
                        x: 0,
                        y: 0,
                        opacity: 255,
                    },
                    wallpaper_surface_sdk::native_gpu::GpuBcLayer {
                        texture: &asset,
                        mip_level: 1,
                        x: 0,
                        y: 0,
                        opacity: 255,
                    },
                ];
                assert!(matches!(
                    renderer
                        .render_with_bc_layers(&base_scene.render_plan().unwrap(), &too_large)
                        .await,
                    Err(GpuError::Budget)
                ));
                assert_eq!(renderer.stats(), stats);
            }
            println!(
                "native BC format {format}: {} block bytes, {} RGBA reference bytes, 3 mips exact",
                asset.uploaded_block_bytes(),
                actual.len()
            );
            if format == 7 {
                first_bc = Some(asset);
            }
        }
        let final_stats = renderer.stats();
        println!("native BC composited counters {final_stats:?}");
        assert_eq!(
            (
                final_stats.submitted_frames,
                final_stats.bc_dispatches,
                final_stats.bc_pixel_visits
            ),
            (6, 18, 114)
        );
        renderer.close();
        assert_eq!(
            (
                renderer.stats().borrowed_bc_bytes,
                renderer.stats().retained_source_bytes
            ),
            (0, 0)
        );
    });
}
#[test]
#[ignore = "requires explicit native GPU probe on a host with a real adapter"]
fn real_headless_gpu_typed_effect_dag_grade_mix_opacity_and_target_pool() {
    use wallpaper_surface_sdk::{
        ImageGrade,
        effects::{EffectExecutor, EffectPlan, Input, Node, Operation},
        native_gpu::effects::*,
    };
    block_on(async {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::PRIMARY,
            ..Default::default()
        });
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: None,
                force_fallback_adapter: false,
            })
            .await
            .unwrap();
        let info = adapter.get_info();
        assert_ne!(info.device_type, wgpu::DeviceType::Cpu);
        println!(
            "native effect adapter {:?} {:?} {}",
            info.backend, info.device_type, info.name
        );
        let (device, queue) = adapter
            .request_device(
                &wgpu::DeviceDescriptor {
                    label: Some("synthetic effect proof"),
                    required_features: wgpu::Features::empty(),
                    required_limits: wgpu::Limits::default(),
                    memory_hints: Default::default(),
                },
                None,
            )
            .await
            .unwrap();
        let mut renderer = NativeRenderer::new(
            device.clone(),
            queue.clone(),
            GpuBudget {
                slots: 2,
                source_bytes: 4096,
                work_bytes: 32768,
                layers: 2,
                pixel_blends: 4096,
            },
        )
        .await
        .unwrap();
        let mut executor = NativeEffectExecutor::new(device, queue).await.unwrap();
        let extent = Extent::new(16, 16).unwrap();
        let pixels: Vec<u8> = (0..=255u8)
            .flat_map(|i| {
                [
                    i,
                    i.wrapping_mul(37),
                    i.wrapping_mul(91),
                    i.wrapping_mul(13),
                ]
            })
            .collect();
        let mut scene = Scene::new(
            Manifest {
                version: VERSION,
                extent,
                layers: vec![Layer {
                    id: 1,
                    x: 0,
                    y: 0,
                    opacity: 255,
                    content: Content::Image { resource: 1 },
                }],
                bindings: vec![],
            },
            vec![ImageResource {
                id: 1,
                extent,
                pixels,
            }],
        )
        .unwrap();
        let mut cpu = EffectExecutor::default();
        let budget = GpuEffectBudget {
            work_bytes: 32768,
            passes: 8,
            pixel_visits: 4096,
        };
        for (i, (brightness, contrast, saturation)) in [
            (-240, 1300, 1800),
            (0, 65535, 65535),
            (999, 32768, 32000),
            (-999, 60000, 1),
        ]
        .into_iter()
        .enumerate()
        {
            if i == 3 {
                scene.resize(Extent::new(17, 16).unwrap()).unwrap();
            }
            let grade = ImageGrade::new(brightness, contrast, saturation).unwrap();
            let nodes = [
                Node {
                    id: 1,
                    operation: Operation::Grade {
                        input: Input::Source,
                        grade,
                    },
                },
                Node {
                    id: 2,
                    operation: Operation::Opacity {
                        input: Input::Source,
                        opacity: 111,
                    },
                },
                Node {
                    id: 3,
                    operation: Operation::Mix {
                        from: Input::Node(1),
                        to: Input::Node(2),
                        incoming_permille: 413,
                    },
                },
                Node {
                    id: 4,
                    operation: Operation::Grade {
                        input: Input::Node(3),
                        grade: ImageGrade::new(90, 900, 1200).unwrap(),
                    },
                },
                Node {
                    id: 5,
                    operation: Operation::Opacity {
                        input: Input::Node(4),
                        opacity: 255,
                    },
                },
                Node {
                    id: 6,
                    operation: Operation::Blur {
                        input: Input::Source,
                        radius: 1,
                    },
                },
            ];
            let plan = EffectPlan::compile(&nodes, Input::Node(5), 6).unwrap();
            assert_eq!(
                (
                    plan.stats().live_passes,
                    plan.stats().peak_targets,
                    plan.stats().identity_aliases,
                    plan.stats().unreachable_passes
                ),
                (4, 3, 1, 1)
            );
            let reference = scene.render(&mut NoText).unwrap();
            let expected = cpu
                .run(&plan, reference.extent, &reference.pixels, 32768)
                .unwrap();
            let source = renderer
                .render(&scene.render_plan().unwrap())
                .await
                .unwrap();
            let old = executor.stats();
            assert!(matches!(
                executor
                    .run(
                        &source,
                        &plan,
                        GpuEffectBudget {
                            work_bytes: 1,
                            ..budget
                        }
                    )
                    .await,
                Err(GpuEffectError::Budget)
            ));
            assert_eq!(executor.stats(), old);
            let got = readback(executor.run(&source, &plan, budget).await.unwrap());
            assert_eq!(got, expected.pixels, "effect graph frame {i} exact bytes");
        }
        let stats = executor.stats();
        println!("native effect counters {stats:?} CPU {:?}", cpu.stats());
        assert_eq!(
            (
                stats.frames,
                stats.passes,
                stats.pixel_visits,
                stats.target_allocations,
                stats.parameter_allocations,
                stats.retained_targets
            ),
            (4, 16, 4160, 6, 1, 3)
        );
        assert_eq!(renderer.stats().source_uploads, 1);
        let source = renderer
            .render(&scene.render_plan().unwrap())
            .await
            .unwrap();
        let unsupported = EffectPlan::compile(
            &[Node {
                id: 1,
                operation: Operation::Blur {
                    input: Input::Source,
                    radius: 1,
                },
            }],
            Input::Node(1),
            1,
        )
        .unwrap();
        assert!(matches!(
            executor
                .run(
                    &source,
                    &unsupported,
                    GpuEffectBudget {
                        pixel_visits: 1,
                        ..budget
                    }
                )
                .await,
            Err(GpuEffectError::Budget)
        ));
        assert_eq!(executor.stats(), stats);
        let identity = EffectPlan::compile(
            &[Node {
                id: 1,
                operation: Operation::Blur {
                    input: Input::Source,
                    radius: 0,
                },
            }],
            Input::Node(1),
            1,
        )
        .unwrap();
        let output = executor
            .run(
                &source,
                &identity,
                GpuEffectBudget {
                    work_bytes: 0,
                    passes: 0,
                    pixel_visits: 0,
                },
            )
            .await
            .unwrap();
        assert_eq!(output.texture, source.texture);
        assert_eq!(
            (
                executor.stats().identity_frames,
                executor.stats().retained_targets,
                executor.stats().retained_work_bytes
            ),
            (1, 0, 0)
        );
        executor.close();
    });
}
#[test]
#[ignore = "requires explicit native GPU probe on a host with a real adapter"]
fn real_headless_gpu_rolling_alpha_blur_radius_and_scratch_exact() {
    use wallpaper_surface_sdk::{
        effects::{EffectExecutor, EffectPlan, Input, Node, Operation},
        native_gpu::effects::*,
    };
    block_on(async {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::PRIMARY,
            ..Default::default()
        });
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: None,
                force_fallback_adapter: false,
            })
            .await
            .unwrap();
        let info = adapter.get_info();
        assert_ne!(info.device_type, wgpu::DeviceType::Cpu);
        println!(
            "native rolling blur adapter {:?} {:?} {}",
            info.backend, info.device_type, info.name
        );
        let (device, queue) = adapter
            .request_device(
                &wgpu::DeviceDescriptor {
                    label: Some("synthetic rolling blur proof"),
                    required_features: wgpu::Features::empty(),
                    required_limits: wgpu::Limits::default(),
                    memory_hints: Default::default(),
                },
                None,
            )
            .await
            .unwrap();
        let mut renderer = NativeRenderer::new(
            device.clone(),
            queue.clone(),
            GpuBudget {
                slots: 2,
                source_bytes: 300000,
                work_bytes: 2000000,
                layers: 2,
                pixel_blends: 100000,
            },
        )
        .await
        .unwrap();
        let mut executor = NativeEffectExecutor::new(device, queue).await.unwrap();
        let extent = Extent::new(7, 5).unwrap();
        let pixels: Vec<u8> = (0..35u8)
            .flat_map(|i| {
                [
                    i.wrapping_mul(17),
                    i.wrapping_mul(49),
                    i.wrapping_mul(83),
                    if i < 8 || i % 4 == 0 {
                        0
                    } else {
                        i.wrapping_mul(19)
                    },
                ]
            })
            .collect();
        let mut scene = Scene::new(
            Manifest {
                version: VERSION,
                extent,
                layers: vec![Layer {
                    id: 1,
                    x: 0,
                    y: 0,
                    opacity: 255,
                    content: Content::Image { resource: 1 },
                }],
                bindings: vec![],
            },
            vec![ImageResource {
                id: 1,
                extent,
                pixels,
            }],
        )
        .unwrap();
        let mut cpu = EffectExecutor::default();
        let budget = GpuEffectBudget {
            work_bytes: 32768,
            passes: 3,
            pixel_visits: 512,
        };
        for (i, radius) in [1, 3, u32::MAX, 2].into_iter().enumerate() {
            if i == 3 {
                scene.resize(Extent::new(1, 1).unwrap()).unwrap();
            }
            let nodes = [
                Node {
                    id: 1,
                    operation: Operation::Blur {
                        input: Input::Source,
                        radius,
                    },
                },
                Node {
                    id: 2,
                    operation: Operation::Blur {
                        input: Input::Node(1),
                        radius: 2,
                    },
                },
                Node {
                    id: 3,
                    operation: Operation::Mix {
                        from: Input::Source,
                        to: Input::Node(2),
                        incoming_permille: 731,
                    },
                },
            ];
            let plan = EffectPlan::compile(&nodes, Input::Node(3), 3).unwrap();
            assert_eq!(plan.stats().peak_targets, 2);
            let reference = scene.render(&mut NoText).unwrap();
            let expected = cpu
                .run(&plan, reference.extent, &reference.pixels, 32768)
                .unwrap();
            let source = renderer
                .render(&scene.render_plan().unwrap())
                .await
                .unwrap();
            let before = executor.stats();
            assert!(matches!(
                executor
                    .run(
                        &source,
                        &plan,
                        GpuEffectBudget {
                            work_bytes: source.extent.byte_len(),
                            ..budget
                        }
                    )
                    .await,
                Err(GpuEffectError::Budget)
            ));
            assert_eq!(executor.stats(), before);
            let got = readback(executor.run(&source, &plan, budget).await.unwrap());
            assert_eq!(
                got, expected.pixels,
                "rolling blur radius {radius} full RGBA"
            );
        }
        let stats = executor.stats();
        println!(
            "native rolling blur counters {stats:?} CPU {:?}",
            cpu.stats()
        );
        assert_eq!(
            (
                stats.frames,
                stats.passes,
                stats.blur_dispatches,
                stats.pixel_visits,
                stats.target_allocations,
                stats.blur_scratch_allocations,
                stats.parameter_allocations,
                stats.retained_blur_scratch_bytes
            ),
            (4, 12, 16, 530, 4, 2, 1, 16)
        );
        assert_eq!(renderer.stats().source_uploads, 1);
        // 258*258*255*255 > u32::MAX: exercise actual carry in vertical
        // weighted sums without a large/stress workload or external asset.
        let large = Extent::new(258, 258).unwrap();
        let pixels = [255, 253, 251, 255].repeat(258 * 258);
        assert!(258u64 * 258 * 255 * 255 > u64::from(u32::MAX));
        let large_scene = Scene::new(
            Manifest {
                version: VERSION,
                extent: large,
                layers: vec![Layer {
                    id: 1,
                    x: 0,
                    y: 0,
                    opacity: 255,
                    content: Content::Image { resource: 1 },
                }],
                bindings: vec![],
            },
            vec![ImageResource {
                id: 1,
                extent: large,
                pixels,
            }],
        )
        .unwrap();
        let plan = EffectPlan::compile(
            &[Node {
                id: 1,
                operation: Operation::Blur {
                    input: Input::Source,
                    radius: u32::MAX,
                },
            }],
            Input::Node(1),
            1,
        )
        .unwrap();
        let reference = large_scene.render(&mut NoText).unwrap();
        let expected = cpu.run(&plan, large, &reference.pixels, 2_000_000).unwrap();
        let source = renderer
            .render(&large_scene.render_plan().unwrap())
            .await
            .unwrap();
        let got = readback(
            executor
                .run(
                    &source,
                    &plan,
                    GpuEffectBudget {
                        work_bytes: 2_000_000,
                        passes: 1,
                        pixel_visits: 133128,
                    },
                )
                .await
                .unwrap(),
        );
        assert_eq!(got, expected.pixels);
        println!(
            "native rolling blur actual u64 carry fixture {} pixels {} retained scratch bytes",
            large.byte_len() / 4,
            executor.stats().retained_blur_scratch_bytes
        );
        assert_eq!(executor.stats().retained_blur_scratch_bytes, 258 * 258 * 16);
        executor.close();
        assert_eq!(
            (
                executor.stats().retained_targets,
                executor.stats().retained_blur_scratch_bytes,
                executor.stats().retained_work_bytes
            ),
            (0, 0, 0)
        );
    });
}
#[cfg(feature = "font-raster")]
mod font_fixture;
#[cfg(feature = "font-raster")]
#[test]
#[ignore = "requires explicit native GPU probe on a host with a real adapter"]
fn real_headless_gpu_host_granted_outline_clock_pixels_and_revision() {
    use wallpaper_surface_sdk::{
        dynamics::{Binding, TextFormat},
        font::{FontBudget, FontRasterizer},
        native_gpu::GpuTextBudget,
    };
    block_on(async {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::PRIMARY,
            ..Default::default()
        });
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: None,
                force_fallback_adapter: false,
            })
            .await
            .unwrap();
        let info = adapter.get_info();
        assert_ne!(info.device_type, wgpu::DeviceType::Cpu);
        println!(
            "native host outline adapter {:?} {:?} {}",
            info.backend, info.device_type, info.name
        );
        let (device, queue) = adapter
            .request_device(
                &wgpu::DeviceDescriptor {
                    label: Some("self-authored outline clock proof"),
                    required_features: wgpu::Features::empty(),
                    required_limits: wgpu::Limits::default(),
                    memory_hints: Default::default(),
                },
                None,
            )
            .await
            .unwrap();
        let mut renderer = NativeRenderer::new(
            device,
            queue,
            GpuBudget {
                slots: 2,
                source_bytes: 4480,
                work_bytes: 100000,
                layers: 2,
                pixel_blends: 4480,
            },
        )
        .await
        .unwrap();
        let budget = FontBudget {
            fonts: 1,
            font_bytes: 4096,
            glyphs_per_run: 8,
            size_px: 20,
            width: 112,
            height: 20,
            working_bytes: 32768,
        };
        let mut fonts = FontRasterizer::new(budget);
        fonts
            .set_font(7, font_fixture::synthetic_ttf(false))
            .unwrap();
        let mut scene = Scene::new(
            Manifest {
                version: VERSION,
                extent: Extent::new(112, 40).unwrap(),
                layers: vec![
                    Layer {
                        id: 1,
                        x: 0,
                        y: 0,
                        opacity: 255,
                        content: Content::Text {
                            font: 7,
                            size_px: 20,
                            color: [200, 50, 100, 255],
                            text: String::new(),
                        },
                    },
                    Layer {
                        id: 2,
                        x: 0,
                        y: 20,
                        opacity: 155,
                        content: Content::Text {
                            font: 7,
                            size_px: 20,
                            color: [20, 180, 90, 220],
                            text: String::new(),
                        },
                    },
                ],
                bindings: vec![
                    Binding::Text {
                        layer: 1,
                        format: TextFormat::Clock24 { seconds: true },
                    },
                    Binding::Text {
                        layer: 2,
                        format: TextFormat::Clock24 { seconds: true },
                    },
                ],
            },
            vec![],
        )
        .unwrap();
        let glyph_budget = GpuTextBudget {
            entries: 2,
            coverage_bytes: 4480,
            key_bytes: 16,
            frame_key_bytes: 16,
        };
        let mut prior = None;
        for (i, (mono, utc)) in [
            (0, 0),
            (1000, 1000),
            (2000, 1000),
            (3000, 1000),
            (4000, 1000),
        ]
        .into_iter()
        .enumerate()
        {
            if i == 3 {
                fonts
                    .set_font(7, font_fixture::synthetic_ttf(true))
                    .unwrap();
            } else if i == 4 {
                let previous = fonts.revision();
                fonts = FontRasterizer::new(budget);
                fonts
                    .set_font(7, font_fixture::synthetic_ttf(false))
                    .unwrap();
                assert_ne!(fonts.revision(), previous);
            }
            scene
                .tick(
                    ClockInput {
                        utc_millis: utc,
                        offset_minutes: 0,
                        monotonic: Duration::from_millis(mono),
                    },
                    Tick::Frame,
                )
                .unwrap();
            let expected = scene.render(&mut fonts).unwrap();
            let revision = fonts.revision();
            let got = readback(
                renderer
                    .render_with_text(
                        &scene.render_plan().unwrap(),
                        &mut fonts,
                        revision,
                        glyph_budget,
                    )
                    .await
                    .unwrap(),
            );
            assert_eq!(got, expected.pixels, "actual outline clock whole frame {i}");
            if let Some(p) = &prior {
                if i == 2 {
                    assert_eq!(p, &got);
                } else {
                    assert!(p != &got, "expected changed outline frame {i}");
                }
            }
            prior = Some(got);
        }
        let stats = renderer.stats();
        println!("native host outline counters {stats:?}");
        assert_eq!(
            (
                stats.submitted_frames,
                stats.glyph_rasterizations,
                stats.glyph_cache_hits,
                stats.glyph_uploads,
                stats.uploaded_glyph_bytes,
                stats.retained_glyph_entries,
                stats.retained_glyph_bytes,
                stats.source_uploads
            ),
            (5, 4, 6, 4, 8960, 1, 2240, 0)
        );
        renderer.close();
    });
}
#[cfg(all(feature = "font-raster", feature = "image-decode"))]
#[allow(dead_code)]
mod media_fixture;
#[cfg(all(feature = "font-raster", feature = "image-decode"))]
#[test]
#[ignore = "requires explicit native GPU probe on a host with a real adapter"]
fn real_headless_gpu_decoded_images_outline_clock_and_shared_effect_pipeline() {
    use wallpaper_surface_sdk::{
        ImageGrade,
        dynamics::{Binding, TextFormat},
        effects::{EffectExecutor, EffectPlan, Input, Node, Operation},
        font::{FontBudget, FontRasterizer},
        media_image::*,
        native_gpu::{
            GpuTextBudget,
            effects::{GpuEffectBudget, NativeEffectExecutor},
        },
    };
    block_on(async {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::PRIMARY,
            ..Default::default()
        });
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: None,
                force_fallback_adapter: false,
            })
            .await
            .unwrap();
        let info = adapter.get_info();
        assert_ne!(info.device_type, wgpu::DeviceType::Cpu);
        println!(
            "native decoded media clock/effect adapter {:?} {:?} {}",
            info.backend, info.device_type, info.name
        );
        let (device, queue) = adapter
            .request_device(
                &wgpu::DeviceDescriptor {
                    label: Some("synthetic decoded media clock effect proof"),
                    required_features: wgpu::Features::empty(),
                    required_limits: wgpu::Limits::default(),
                    memory_hints: Default::default(),
                },
                None,
            )
            .await
            .unwrap();
        let mut renderer = NativeRenderer::new(
            device.clone(),
            queue.clone(),
            GpuBudget {
                slots: 2,
                source_bytes: 4576,
                work_bytes: 100000,
                layers: 4,
                pixel_blends: 4096,
            },
        )
        .await
        .unwrap();
        let mut effects = NativeEffectExecutor::new(device, queue).await.unwrap();
        let decode_budget = ImageDecodeBudget {
            encoded_bytes: 4096,
            width: 8,
            height: 8,
            work_bytes: 1024,
            decoder_alloc_bytes: 1_048_576,
        };
        let images = vec![
            decode_display_encoded(
                &media_fixture::png_rgba(),
                StaticImageFormat::Png,
                1,
                decode_budget,
            )
            .unwrap(),
            decode_display_encoded(
                &media_fixture::webp_rgba(),
                StaticImageFormat::WebP,
                2,
                decode_budget,
            )
            .unwrap(),
            decode_display_encoded(
                &media_fixture::jpeg_gray(),
                StaticImageFormat::Jpeg,
                3,
                decode_budget,
            )
            .unwrap(),
        ];
        let mut layers: Vec<Layer> = [(1, 0), (2, 2), (3, 4)]
            .into_iter()
            .map(|(id, x)| Layer {
                id,
                x,
                y: 0,
                opacity: 255,
                content: Content::Image { resource: id },
            })
            .collect();
        layers.push(Layer {
            id: 4,
            x: 0,
            y: 4,
            opacity: 200,
            content: Content::Text {
                font: 7,
                size_px: 20,
                color: [200, 50, 100, 255],
                text: String::new(),
            },
        });
        let mut scene = Scene::new(
            Manifest {
                version: VERSION,
                extent: Extent::new(112, 24).unwrap(),
                layers,
                bindings: vec![Binding::Text {
                    layer: 4,
                    format: TextFormat::Clock24 { seconds: true },
                }],
            },
            images,
        )
        .unwrap();
        let mut fonts = FontRasterizer::new(FontBudget {
            fonts: 1,
            font_bytes: 4096,
            glyphs_per_run: 8,
            size_px: 20,
            width: 112,
            height: 20,
            working_bytes: 32768,
        });
        fonts
            .set_font(7, font_fixture::synthetic_ttf(false))
            .unwrap();
        let plan = EffectPlan::compile(
            &[
                Node {
                    id: 1,
                    operation: Operation::Grade {
                        input: Input::Source,
                        grade: ImageGrade::new(-150, 1200, 850).unwrap(),
                    },
                },
                Node {
                    id: 2,
                    operation: Operation::Blur {
                        input: Input::Node(1),
                        radius: 1,
                    },
                },
            ],
            Input::Node(2),
            2,
        )
        .unwrap();
        let mut cpu = EffectExecutor::default();
        let gb = GpuTextBudget {
            entries: 2,
            coverage_bytes: 4480,
            key_bytes: 16,
            frame_key_bytes: 8,
        };
        let eb = GpuEffectBudget {
            work_bytes: 128000,
            passes: 2,
            pixel_visits: 10000,
        };
        let mut prior = None;
        for t in [0, 1000, 2000] {
            scene
                .tick(
                    ClockInput {
                        utc_millis: t.min(1000),
                        offset_minutes: 0,
                        monotonic: Duration::from_millis(t as u64),
                    },
                    Tick::Frame,
                )
                .unwrap();
            let reference = scene.render(&mut fonts).unwrap();
            let expected = cpu
                .run(&plan, reference.extent, &reference.pixels, 128000)
                .unwrap();
            let revision = fonts.revision();
            let source = renderer
                .render_with_text(&scene.render_plan().unwrap(), &mut fonts, revision, gb)
                .await
                .unwrap();
            let got = readback(effects.run(&source, &plan, eb).await.unwrap());
            assert!(
                got == expected.pixels,
                "decoded image + outline clock + typed effects whole RGBA at {t}"
            );
            if let Some(p) = &prior {
                assert_eq!(p == &got, t == 2000);
            }
            prior = Some(got);
        }
        let rs = renderer.stats();
        let es = effects.stats();
        println!("native integrated media {rs:?}; effects {es:?}");
        assert_eq!(
            (
                rs.source_uploads,
                rs.uploaded_source_bytes,
                rs.glyph_uploads,
                rs.glyph_cache_hits
            ),
            (3, 96, 2, 1)
        );
        assert_eq!(
            (
                es.frames,
                es.target_allocations,
                es.blur_scratch_allocations,
                es.parameter_allocations
            ),
            (3, 2, 1, 1)
        );
        effects.close();
        renderer.close();
    });
}
#[path = "sprite_fixture.rs"]
mod modern_sprite_fixture;
#[test]
#[ignore = "requires explicit native GPU probe on a host with a real adapter"]
fn real_headless_gpu_modern_sprite_tables_exact_shared_atlas() {
    block_on(async {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::PRIMARY,
            ..Default::default()
        });
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: None,
                force_fallback_adapter: false,
            })
            .await
            .unwrap();
        let info = adapter.get_info();
        assert_ne!(info.device_type, wgpu::DeviceType::Cpu);
        println!(
            "native modern sprite adapter {:?} {:?} {}",
            info.backend, info.device_type, info.name
        );
        let (device, queue) = adapter
            .request_device(
                &wgpu::DeviceDescriptor {
                    label: Some("synthetic modern sprite proof"),
                    required_features: wgpu::Features::empty(),
                    required_limits: wgpu::Limits::default(),
                    memory_hints: Default::default(),
                },
                None,
            )
            .await
            .unwrap();
        let mut renderer = NativeRenderer::new(
            device,
            queue,
            GpuBudget {
                slots: 2,
                source_bytes: 16,
                work_bytes: 8192,
                layers: 2,
                pixel_blends: 4,
            },
        )
        .await
        .unwrap();
        let legacy = sprite_fixture();
        for (i, v) in [2, 3].into_iter().enumerate() {
            let bytes = modern_sprite_fixture::modernize_v1(&legacy, v, 2, 1);
            let sheet = SpriteSheet::parse(
                &bytes,
                SpriteBudget {
                    texture: TextureBudget { rgba_bytes: 16 },
                    frames: 2,
                    table_bytes: if v == 2 { 64 } else { 72 },
                },
            )
            .unwrap();
            let image = sheet.to_resource(1).unwrap();
            let mut scene = Scene::new_with_sprite_assets(
                Manifest {
                    version: VERSION,
                    extent: Extent::new(4, 1).unwrap(),
                    layers: vec![
                        Layer {
                            id: 1,
                            x: 0,
                            y: 0,
                            opacity: 255,
                            content: Content::Image { resource: 1 },
                        },
                        Layer {
                            id: 2,
                            x: 2,
                            y: 0,
                            opacity: 255,
                            content: Content::Image { resource: 1 },
                        },
                    ],
                    bindings: vec![],
                },
                vec![image],
                &[],
                &[SpriteAssetBinding {
                    resource: 1,
                    timeline: sheet.timeline(),
                }],
            )
            .unwrap();
            let mut prior = None;
            for t in [0, 500, 700, 1100] {
                scene.tick(clock(t), Tick::Frame).unwrap();
                let expected = scene.render(&mut NoText).unwrap();
                let got = readback(
                    renderer
                        .render(&scene.render_plan().unwrap())
                        .await
                        .unwrap(),
                );
                assert!(got == expected.pixels, "modern sprite {v} playhead {t}");
                if let Some(p) = &prior {
                    assert_eq!(p == &got, t == 700);
                }
                prior = Some(got);
            }
            assert_eq!(renderer.stats().source_uploads, i as u64 + 1);
            assert_eq!(renderer.stats().retained_source_bytes, 16);
        }
        let stats = renderer.stats();
        println!("native modern sprite counters {stats:?}");
        assert_eq!(
            (
                stats.submitted_frames,
                stats.source_uploads,
                stats.uploaded_source_bytes,
                stats.layer_dispatches,
                stats.visited_pixels
            ),
            (8, 2, 32, 16, 32)
        );
        renderer.close();
    });
}

#[cfg(feature = "animated-image")]
mod animated_fixture;

#[cfg(feature = "animated-image")]
#[test]
#[ignore = "requires explicit native GPU probe on a host with a real adapter"]
fn real_headless_gpu_animated_local_samples_exact() {
    use animated_fixture::*;
    use wallpaper_surface_sdk::animated_image::*;
    use wallpaper_surface_sdk::frame_stream::*;
    block_on(async {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::PRIMARY,
            ..Default::default()
        });
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: None,
                force_fallback_adapter: false,
            })
            .await
            .unwrap();
        let info = adapter.get_info();
        assert_ne!(info.device_type, wgpu::DeviceType::Cpu);
        println!(
            "native local animated samples {:?} {:?} {}",
            info.backend, info.device_type, info.name
        );
        let (device, queue) = adapter
            .request_device(
                &wgpu::DeviceDescriptor {
                    label: Some("synthetic decoded animation proof"),
                    required_features: wgpu::Features::empty(),
                    required_limits: wgpu::Limits::default(),
                    memory_hints: Default::default(),
                },
                None,
            )
            .await
            .unwrap();
        let mut gpu = NativeRenderer::new(
            device,
            queue,
            GpuBudget {
                slots: 2,
                source_bytes: 16,
                work_bytes: 8192,
                layers: 1,
                pixel_blends: 4,
            },
        )
        .await
        .unwrap();
        let budget = AnimationBudget {
            encoded_bytes: 4096,
            max_width: 4,
            max_height: 1,
            max_frames: 3,
            retained_bytes: 48,
            max_cycle: Duration::from_millis(600),
            decoder_alloc_bytes: 1_048_576,
            zero_delay: None,
            webp_background: CLEAR,
        };
        let _still = static_png(2, RED);
        let mut uploads = 0;
        for (i, (bytes, format)) in [
            (gif(), AnimatedFormat::Gif),
            (apng(1), AnimatedFormat::Apng),
            (animated_webp(), AnimatedFormat::WebP),
        ]
        .into_iter()
        .enumerate()
        {
            let animation = decode_animated(&bytes, format, budget).unwrap();
            let extent = animation.extent();
            let source = StreamSource {
                id: i as u64 + 1,
                revision: 1,
            };
            let size = StreamSize { serial: 1, extent };
            let mut stream =
                FrameStream::new(source, size, StreamBudget { frame_bytes: 16 }).unwrap();
            stream.set_visible(true).unwrap();
            let permit = stream.permit().unwrap();
            for (index, t) in [0, 100, 300].into_iter().enumerate() {
                let elapsed = Duration::from_millis(t);
                let (_, sample_index) = animation
                    .offer_at(
                        &mut stream,
                        &permit,
                        index as u64 + 1,
                        elapsed,
                        Repeat::Once,
                    )
                    .unwrap();
                assert_eq!(sample_index, index);
                let lease = stream.acquire().unwrap().unwrap();
                // Explicit trusted CPU-to-native resource transfer, no zero-copy claim.
                let scene = Scene::new(
                    Manifest {
                        version: VERSION,
                        extent,
                        layers: vec![Layer {
                            id: 1,
                            x: 0,
                            y: 0,
                            opacity: 255,
                            content: Content::Image { resource: 1 },
                        }],
                        bindings: vec![],
                    },
                    vec![ImageResource {
                        id: 1,
                        extent,
                        pixels: lease.pixels().to_vec(),
                    }],
                )
                .unwrap();
                let expected = scene.render(&mut NoText).unwrap();
                let actual = readback(gpu.render(&scene.render_plan().unwrap()).await.unwrap());
                assert_eq!(
                    actual, expected.pixels,
                    "decoded animation {format:?} at {t}"
                );
                uploads += 1;
                assert_eq!(gpu.stats().source_uploads, uploads);
                let again = readback(gpu.render(&scene.render_plan().unwrap()).await.unwrap());
                assert_eq!(again, actual);
                assert_eq!(gpu.stats().source_uploads, uploads);
                assert_eq!(
                    stream.observe(lease.acknowledge().unwrap()),
                    if index == 0 {
                        ReceiptObservation::FirstPresented
                    } else {
                        ReceiptObservation::Presented
                    }
                );
            }
            stream.close().unwrap();
        }
        println!("native animation 9 decoded resource uploads, 9 repeated draws hit same resource");
    });
}

#[cfg(feature = "external-video")]
mod external_video_fixture;
#[cfg(feature = "external-video")]
#[test]
#[ignore = "requires explicit host FFmpeg tools and native physical adapter"]
fn real_headless_gpu_external_video_exact_local_frames() {
    use external_video_fixture::*;
    use std::sync::atomic::AtomicBool;
    use wallpaper_surface_sdk::{external_video::*, frame_stream::*};
    block_on(async {
        let (ff, tools) = tools();
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::PRIMARY,
            ..Default::default()
        });
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: None,
                force_fallback_adapter: false,
            })
            .await
            .unwrap();
        let info = adapter.get_info();
        assert_ne!(info.device_type, wgpu::DeviceType::Cpu);
        println!(
            "native external video {:?} {:?} {}",
            info.backend, info.device_type, info.name
        );
        let (device, queue) = adapter
            .request_device(
                &wgpu::DeviceDescriptor {
                    label: Some("original silent decoded video proof"),
                    required_features: wgpu::Features::empty(),
                    required_limits: wgpu::Limits::default(),
                    memory_hints: Default::default(),
                },
                None,
            )
            .await
            .unwrap();
        let e = extent();
        let mut gpu = NativeRenderer::new(
            device,
            queue,
            GpuBudget {
                slots: 2,
                source_bytes: 32,
                work_bytes: 8192,
                layers: 1,
                pixel_blends: 8,
            },
        )
        .await
        .unwrap();
        let budget = ExternalVideoBudget {
            encoded_bytes: 16384,
            extent: e,
            fps: 2,
            max_frames: 3,
            decoded_bytes: 96,
            max_diagnostic_bytes: 8192,
            max_alloc_bytes: 64 * 1024 * 1024,
            timeout: Duration::from_secs(8),
        };
        let cancel = AtomicBool::new(false);
        let mut uploads = 0;
        for (i, format) in [VideoFormat::MatroskaVp8, VideoFormat::PipeMp4H264]
            .into_iter()
            .enumerate()
        {
            let clip = tools
                .decode(&fixture(&ff, format), format, budget, &cancel)
                .unwrap();
            let original = expected(format);
            let mut stream = FrameStream::new(
                StreamSource {
                    id: i as u64 + 1,
                    revision: 1,
                },
                StreamSize {
                    serial: 1,
                    extent: e,
                },
                StreamBudget { frame_bytes: 32 },
            )
            .unwrap();
            stream.set_visible(true).unwrap();
            let permit = stream.permit().unwrap();
            for (index, t) in [0, 500, 1000].into_iter().enumerate() {
                clip.offer_at(
                    &mut stream,
                    &permit,
                    index as u64 + 1,
                    Duration::from_millis(t),
                    VideoRepeat::Once,
                )
                .unwrap();
                let lease = stream.acquire().unwrap().unwrap();
                assert_eq!(lease.pixels(), original[index]);
                let scene = Scene::new(
                    Manifest {
                        version: VERSION,
                        extent: e,
                        layers: vec![Layer {
                            id: 1,
                            x: 0,
                            y: 0,
                            opacity: 255,
                            content: Content::Image { resource: 1 },
                        }],
                        bindings: vec![],
                    },
                    vec![ImageResource {
                        id: 1,
                        extent: e,
                        pixels: lease.pixels().to_vec(),
                    }],
                )
                .unwrap();
                let actual = readback(gpu.render(&scene.render_plan().unwrap()).await.unwrap());
                assert_eq!(actual, original[index]);
                uploads += 1;
                assert_eq!(gpu.stats().source_uploads, uploads);
                assert_eq!(
                    stream.observe(lease.acknowledge().unwrap()),
                    if index == 0 {
                        ReceiptObservation::FirstPresented
                    } else {
                        ReceiptObservation::Presented
                    }
                );
            }
            stream.close().unwrap();
        }
        println!(
            "native external video 6 exact decoded resource frames, 6 uploads; no realtime claim"
        );
    });
}

#[cfg(feature = "scene-script")]
mod scene_script_fixture;
#[cfg(feature = "scene-script")]
#[test]
#[ignore = "requires explicit physical native GPU probe"]
fn real_headless_gpu_scenescript_moscow_midnight_clock_calendar_exact() {
    use scene_script_fixture::*;
    use wallpaper_surface_sdk::native_gpu::GpuTextBudget;
    block_on(async {
        let mut fixture = MidnightFixture::new();
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::PRIMARY,
            ..Default::default()
        });
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: None,
                force_fallback_adapter: false,
            })
            .await
            .unwrap();
        let info = adapter.get_info();
        assert_ne!(info.device_type, wgpu::DeviceType::Cpu);
        println!(
            "native SceneScript midnight {:?} {:?} {}",
            info.backend, info.device_type, info.name
        );
        let (device, queue) = adapter
            .request_device(
                &wgpu::DeviceDescriptor {
                    label: Some("original midnight clock/date synthetic proof"),
                    required_features: wgpu::Features::empty(),
                    required_limits: wgpu::Limits::default(),
                    memory_hints: Default::default(),
                },
                None,
            )
            .await
            .unwrap();
        let mut gpu = NativeRenderer::new(
            device,
            queue,
            GpuBudget {
                slots: 2,
                source_bytes: 2048,
                work_bytes: 100000,
                layers: 2,
                pixel_blends: 800,
            },
        )
        .await
        .unwrap();
        let mut glyphs = MidnightGlyphs::default();
        let budget = GpuTextBudget {
            entries: 8,
            coverage_bytes: 2048,
            key_bytes: 256,
            frame_key_bytes: 64,
        };
        let before = fixture.first();
        assert_eq!(
            readback(
                gpu.render_with_text(
                    &fixture.scene.render_plan().unwrap(),
                    &mut glyphs,
                    1,
                    budget
                )
                .await
                .unwrap()
            ),
            before
        );
        assert_eq!(gpu.stats().submitted_frames, 1);
        assert_eq!(gpu.stats().glyph_uploads, 2);
        fixture.hide();
        assert_eq!(gpu.stats().submitted_frames, 1);
        assert_eq!(glyphs.seen.len(), 2);
        let after = fixture.reveal();
        assert_eq!(
            readback(
                gpu.render_with_text(
                    &fixture.scene.render_plan().unwrap(),
                    &mut glyphs,
                    1,
                    budget
                )
                .await
                .unwrap()
            ),
            after
        );
        assert_eq!(gpu.stats().submitted_frames, 2);
        assert_eq!(gpu.stats().glyph_uploads, 4);
        assert_eq!(
            glyphs.seen,
            ["23:59:58", "2026-12-26", "00:00:02", "2026-12-27"]
        );
        println!(
            "native midnight 2 exact visible frames, no hidden draw, 4 original glyph uploads"
        );
    });
}
