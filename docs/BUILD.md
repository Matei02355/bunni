# Building Bunni

Use a Windows x64 development machine with stable Rust MSVC, the Visual Studio C++ build tools and Windows SDK, WebView2, and Node.js 24 or newer. The distribution build uses Tauri 2 and NSIS. See the [Tauri Windows build guide](https://v2.tauri.app/distribute/windows-installer/).

```powershell
npm ci
npx playwright install chromium
npm test
npm run test:rust
npm run test:ui
npm run test:browser
npm run build -- --ci
```

Run `npm run dev` to use the desktop window in development. To test browser wake-up on Windows, install a release build. The NSIS build registers the helper at install time. The installer is under `src-tauri/target/release/bundle/nsis`.

## Layout

- `src-tauri/src/transfer.rs` validates ranges, streams responses into one writer and saves per-range offsets. `files.rs` handles naming and collision-free publishing.
- `src-tauri/src/queue.rs` manages scheduling, review decisions, disk state and tray actions.
- `src-tauri/host` builds a small Rust standard-library helper, the native messaging manifest and per-user installer hooks. The helper is compiled by `build.rs`, uses length-prefixed messages and launches only the sibling app. `src-tauri/src/bridge.rs` receives those messages through a local Windows named pipe.
- `ui` contains static desktop assets. `extension` is the loadable Manifest V3 extension. Both work without a frontend bundler. Regenerate icons with `npm run icons` after changing `assets/bunni.svg`.
- `extension/manifest.json` contains a fixed public key for a consistent unpacked extension ID. The corresponding origin must match `src-tauri/host/io.bunni.json`. A future store listing may need a different public key and allowed origin. Never commit signing keys.

## Verification

The Node tests cover extension decisions and recovery. The Rust suite uses local HTTP fixtures, including broken range responses, changed validators, 403, 429, network interruption, cancellation and restart. `npm run test:ui` exercises desktop controls against a local test fixture and writes screenshots under `release/screens`. `npm run test:browser` loads the extension into an isolated Chromium profile.

On macOS, `npm run test:handoff` runs the Chromium extension and native host against the Rust engine, using a temporary Unix socket for the test. It checks the contents of both the segmented file and the browser fallback. This test is run separately from the Rust unit tests because it needs a browser and Node.

The [Windows workflow](../.github/workflows/windows.yml) includes an installed-app smoke test in a disposable Windows runner. It checks the per-user registry entries, loads the bundled extension in Chromium, drives the actual WebView2 controls, downloads a local fixture, compares bytes and verifies that the browser's paused copy is cleared. The test only enables WebView2 debugging within the CI process tree.

For an x64 Windows cross-build from a Mac, install the Rust `x86_64-pc-windows-msvc` target, LLVM tools, LLD, `cargo-xwin` and NSIS. Follow the [Tauri cross-compilation notes](https://v2.tauri.app/distribute/windows-installer/#cross-compiling-limitations-and-caveats).

```sh
npm run build -- --runner cargo-xwin --target x86_64-pc-windows-msvc --ci
```

The cross-build output is under `src-tauri/target/x86_64-pc-windows-msvc/release/bundle/nsis`. To distribute, package the contents of `extension` with `manifest.json` at the archive root and publish a SHA-256 checksum for each file.
