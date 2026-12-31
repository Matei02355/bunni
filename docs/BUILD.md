# Building Bunni

Use a Windows x64 development machine with stable Rust MSVC, the Visual Studio C++ build tools and Windows SDK, WebView2, and Node.js 24 or newer. The distribution build uses Tauri 2 and NSIS. See the [Tauri Windows build guide](https://v2.tauri.app/distribute/windows-installer/).

```powershell
rustup target add wasm32-unknown-unknown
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
- `src-tauri/host/install.nsh` registers Bunni in the current user's [Windows Run key](https://learn.microsoft.com/en-us/windows/win32/setupapi/run-and-runonce-registry-keys) with the fixed `--tray` argument. The installer remembers its original command so a subsequent update can distinguish an opt-out from a new install. `src-tauri/src/startup.rs` reads and changes only the installed Bunni entry. The Tauri window begins hidden. An explicit launch or tray click restores it.
- `src-tauri/src/updates.rs` uses the [Tauri updater](https://v2.tauri.app/plugin/updater/) to fetch stable Windows x64 releases, verify the signature and signed version, and start NSIS in passive mode. The webview never supplies a URL, key, path or executable. Automatic checks run only in installed Windows release builds.
- `src-tauri/host` builds a small Rust standard-library helper, the native messaging manifest and per-user installer hooks. The helper is compiled by `build.rs`, uses length-prefixed messages and launches only the sibling app. `src-tauri/src/bridge.rs` receives those messages through a local Windows named pipe.
- `desktop/src` is the Rust desktop controller and view renderer. It compiles to WebAssembly. Run `npm run desktop` to refresh the local bundle when editing Rust views. The dev, UI test and build commands run this step automatically. Use `cargo test --locked --manifest-path desktop/Cargo.toml` for the controller tests.
- `ui` contains the DOM adapter, layout and style assets. `extension` is the loadable Manifest V3 extension. Both work without a frontend bundler. Regenerate icons with `npm run icons` after changing `assets/bunni.svg`.
- `browser/handoff.rs` decides when the extension may pause, transfer, restore or cancel a browser download. Run `npm run policy` before loading an unpacked development copy. The installed extension includes the compiled local module.
- `extension/manifest.json` contains a fixed public key for a consistent unpacked extension ID. The corresponding origin must match `src-tauri/host/io.bunni.json`. A future store listing may need a different public key and allowed origin. Never commit signing keys.

## Verification

The Node tests cover extension decisions and recovery. The Rust suite uses local HTTP fixtures, including broken range responses, changed validators, 403, 429, network interruption, cancellation and restart. `npm run test:ui` exercises desktop controls against a local test fixture and writes screenshots under `release/screens`. `npm run test:browser` loads the extension into an isolated Chromium profile.

On macOS, `npm run test:handoff` runs the Chromium extension and native host against the Rust engine, using a temporary Unix socket for the test. It checks the contents of both the segmented file and the browser fallback. This test is run separately from the Rust unit tests because it needs a browser and Node.

The [Windows workflow](../.github/workflows/windows.yml) includes an installed-app smoke test in a disposable Windows runner. It checks the per-user startup command, launches the app in tray mode, checks for a hidden window, then reopens it via Chromium and a normal launch. It drives WebView2, checks downloaded bytes and browser cleanup, and confirms that running the installer with `/UPDATE` respects an opt-out. The test uses a second installer with WebView2 debugging enabled on a temporary loopback port. The release artifacts come from the first build and do not include the test configuration.

For an x64 Windows cross-build from a Mac, run `rustup target add wasm32-unknown-unknown` and install the Rust `x86_64-pc-windows-msvc` target, LLVM tools, LLD, `cargo-xwin` and NSIS. Follow the [Tauri cross-compilation notes](https://v2.tauri.app/distribute/windows-installer/#cross-compiling-limitations-and-caveats).

```sh
npm run build -- --runner cargo-xwin --target x86_64-pc-windows-msvc --ci
```

The cross-build output is under `src-tauri/target/x86_64-pc-windows-msvc/release/bundle/nsis`.

## Shipping an update

The public key in `src-tauri/tauri.conf.json` is part of every installed client. Keep the corresponding private key off GitHub and back it up securely. The release script looks for `~/.tauri/bunni/updater.key` or `TAURI_SIGNING_PRIVATE_KEY_PATH`. For an encrypted key set `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`. Losing the key breaks the update path for existing installations.

1. Bump the stable version in `package.json`, `package-lock.json`, `extension/manifest.json`, `src-tauri/tauri.conf.json` and `src-tauri/Cargo.toml`. Refresh `src-tauri/Cargo.lock` with `cargo check --manifest-path src-tauri/Cargo.toml`. Test, commit and push the release commit.
2. Build the installer from that commit with the Windows or cross-build command above. If you use Authenticode, apply it before the updater signature. CI artifacts alone have no updater signature.
3. Run `npm run release:prepare` locally. This signs the installer with the release version, writes the platform manifest and checksums, and packages the committed extension. The Rust updater verifies the staged assets and tests rejection of changed bytes and a mismatched version.
4. Publish all five files together on the stable GitHub release. The feed is [latest.json](https://github.com/Matei02355/bunni/releases/latest/download/latest.json). Keep its filename and the versioned installer naming scheme intact. A prerelease does not advance this feed.

```powershell
$version = (Get-Content package.json -Raw | ConvertFrom-Json).version
$files = (Get-ChildItem "release/v$version" -File).FullName
gh release create "v$version" --target (git rev-parse HEAD) --title "Bunni $version for Windows" --generate-notes --latest $files
npm run release:verify
```

The final command uses the actual public feed and downloads the new installer as an older client would. It checks the signature and version without launching the installer, then confirms that a client already on this version will skip it.
