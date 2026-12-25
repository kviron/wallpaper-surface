# Public-repository review gate

The owner selected Apache-2.0 with copyright attribution to kviron; the exact official license text is included in LICENSE, with attribution in NOTICE. The public source repository is kviron/wallpaper-surface. Before every source release, verify each file's ownership, review exact repository contents and third-party notices, and approve the clean commit. Registry publication remains deliberately disabled.

No license inference about another application is made here. Keep upstream-specific source and licensing audits separate from the public package. No third-party implementations or notices were copied. Validate obligations for any future helper (including corresponding source or redistributable terms), renderer libraries and assets independently. Do not include proprietary Wallpaper Engine binaries/library, Workshop-downloaded content, Steam tokens/auth records, user-specific settings or profile paths.

Explicit source allowlist in Cargo.toml limits future package contents; build output and local secrets are excluded. Review packaging output, run tests on Windows and Linux, inspect dependencies and native linking assumptions before making the public repository. Keep source-only, no app build, no other application private configuration/credentials/identifiers, no generated media. No Git history from the private applications is needed in this repository. Do not publish or change the crate's publish=false field until this review is complete.

## Exact initial public-repository allowlist (final source review pending)

- .gitignore (ignores /target/)
- Cargo.toml (publish = false)
- Cargo.lock
- package.json (private: true; distinct root Git dependency entry point)
- README.md
- LICENSE
- NOTICE
- src/lib.rs
- src/render.rs
- src/color.rs
- src/blur.rs
- src/playback.rs
- tests/lifecycle.rs
- tests/render.rs
- tests/color.rs
- tests/blur.rs
- tests/playback.rs
- tests/canvas.html
- tests/browser-bridge.test.mjs
- examples/synthetic.rs
- examples/stdio_probe.rs
- examples/canvas.html
- web/canvas-presenter.mjs
- docs/transport.md
- docs/color.md
- docs/image-blur.md
- docs/playback.md
- docs/capabilities-and-backends.md
- docs/platform.md
- docs/prepublication.md
- .github/workflows/test.yml
- packages/browser-webgl/package.json
- packages/browser-webgl/README.md
- packages/browser-webgl/LICENSE
- packages/browser-webgl/NOTICE
- packages/browser-webgl/index.d.ts
- packages/browser-webgl/index.mjs
- packages/browser-webgl/renderer.mjs
- packages/browser-webgl/video.mjs
- examples/browser-webgl/README.md
- examples/browser-webgl/index.html
- examples/browser-webgl/entry.mjs
- examples/browser-webgl/demo.mjs
- examples/browser-webgl/server.mjs
- examples/browser-webgl/test.html
- examples/browser-webgl/test-client.mjs
- examples/browser-webgl/package.test.mjs
- examples/browser-webgl/video-test.html
- examples/browser-webgl/video-test-client.mjs
- examples/browser-webgl/video.test.mjs

Do not stage target/ or anything not explicitly listed. The Cargo source-package generator also synthesizes Cargo.toml.orig and, in a Git checkout, .cargo_vcs_info.json; these are not separate source files to commit. The approved Apache-2.0 LICENSE and NOTICE must be present in both source packages; the package-local copies must match the root files byte-for-byte. The canonical license text is from https://www.apache.org/licenses/LICENSE-2.0.txt. Keep Cargo publish=false and both npm packages private=true; source publication does not enable registry publication. The root npm archive includes its package.json, root LICENSE/NOTICE/README, the canonical nested index.d.ts, index.mjs, renderer.mjs and video.mjs, and the nested public LICENSE/NOTICE/README that npm automatically includes for the nested package. No other source or private files belong in the archive. The separate nested npm archive contains its own manifest, README, LICENSE/NOTICE, and those same source files.



The standalone probes/wgpu experiment and its independent dependency lock/build outputs are not part of this allowlist; require dependency, licensing and release review before adding them.
