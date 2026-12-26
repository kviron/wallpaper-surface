# Standalone browser WebGL2 example (no application dependencies)

From the SDK checkout, run `node examples/browser-webgl/server.mjs` and open its printed local loopback URL in an already installed browser. The server serves an exact allowlist of example and package modules, not request-selected filesystem paths. The page imports the public `@wallpaper-surface/browser-webgl` factory through an import map, creates its own tiny procedural PNG, and demonstrates accepting matching frames, explicit visibility, resizing, replacing the source, disposal and fallback after a deliberate dimension mismatch. No arbitrary image URLs, external assets, provider, installer or filesystem browsing. The ordinary CSS fallback stays visible until a matching frame is acknowledged.

For the dependency-free test, set `CHROMIUM_PATH` to an existing Chrome/Chromium executable and run:

```sh
node --test examples/browser-webgl/package.test.mjs
```

The test uses Node built-ins, the installed npm CLI only to pack offline (no scripts/install/publish), and `tar` to extract verified regular files to a disposable unique directory. It verifies exact package archive members and integrity, checks the bare ESM export from the extracted package, and serves the same extraction to a private headless browser profile. It tests a real procedural `createImageBitmap` source, dim pixels, idle visibility, resize, replacement, disposal and dimension-error fallback. No embedding application fixture or project files are required. If a browser executable or WebGL2 is unavailable, the test fails explicitly rather than silently skipping; optional `CHROMIUM_SOFTWARE_GL=1` requests Chrome's explicit software ANGLE/SwiftShader path only for this trusted synthetic test. It is not a production permission or hardware acceleration claim. This is logical browser presentation, not physical display FPS.

The demo/test are checkout-level examples excluded from the private npm package and Rust crate. The npm package remains marked private and unpublished; its source license is Apache-2.0 as specified in LICENSE and NOTICE. No registry publication is implied.
