# Platform status / extraction roadmap

The kernel is an independent implementation; integrating any existing application is a future task.

| Component | Status |
| --- | --- |
| Standard-library surface lifecycle | Implemented; see tests |
| CPU Cover/Contain/Stretch/Native and fixed-point alignment | Implemented; synthetic golden pixel tests and exhaustive small-dimension oracle |
| CPU brightness, contrast, saturation | Implemented; synthetic golden tests and native-to-Canvas graded frame |
| Native Windows renderer | Future host adapter. WebView2/WGC are possible routes; this prototype does not capture |
| Native Linux renderer | Future adapter. Platform-specific surface production and sandbox/IPC must be designed and benchmarked. No native claims |
| Browser | Reference 2D Canvas presenter, checked local raster and separate muted VP8 WebM snapshot/direct WebGL2 adapters; isolated Chromium synthetic package tests, not production IPC or WASM |
| Standalone image/video/scene/web format decoders | Not included; browser adapters use runtime native decoding of admitted local Blobs only |
| Steam Workshop catalog/download/credentials | Deliberately separate, not included |

Keep the Windows actor and native shared-buffer release acknowledgement semantics in an OS-specific adapter. Do not copy application window/IPC and auth state into this kernel.

Native validation: Rust 1.100.1 x86-64 Windows and Linux (native ELF execution on Linux), 29 portable tests, Clippy, and synthetic crop/resize frame example. Windows Chromium validates synthetic exact opaque Canvas pixel readback, native lease acknowledgements, a once-graded frame, stale permits and context-failure handling. The separate local Linux QA environment lacked Chromium; the public GitHub Actions Linux browser job ran the transport and package/video software-WebGL Chromium fixtures successfully. These do not assert WGC/Wayland/X11/Workshop rendering support. The previous public local-video snapshot package was qualified in Windows Chromium and Linux CI Chromium with explicit software GL and an original silent procedural clip, and a separate isolated Windows native WebView2 ANGLE D3D11 lifecycle/pixel test. The new direct mode is an additional explicit browser texture path: native qualification of that public mode remains pending. Native Linux WebKitGTK/Wayland/X11 and macOS WKWebView remain unqualified. A macOS ARM Rust/Chromium CI entry is added as a distinct gate, not evidence that native WebKit or macOS hardware rendering works.

Next milestones: (1) review and stabilize host surface protocol with additional tests, (2) build a separate neutral host-facing frame transport library/adapters and make cross-adapter behavioral parity tests, (3) attach the trusted Windows capture/renderer and verify WGC/fallback, GPU/CPU/frame budgets and process shutdown, (4) independent Linux renderer; choose Wayland/X11/isolated browser or offscreen renderer according to real tested functionality, (5) production embeddable host transport adapters, including a security boundary and buffer ownership, (6) optional catalog and explicit authorization in isolated app-specific integration. Only claim Wallpaper Engine compatibility for concrete supported project types verified on relevant hosts.




A separate private offscreen WGPU probe verified synthetic RGBA8 hardware draw/readback and center-cover + brightness parity on Windows Vulkan and DX12, and exact parity on existing WSL llvmpipe software Vulkan. It is not part of this package, and is not proof of hardware Linux or full Wallpaper Engine render support. Native Linux graphics in Wayland/X11 and macOS remain unverified.
