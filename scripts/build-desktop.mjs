import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
execFileSync(
  "cargo",
  [
    "build",
    "--locked",
    "--release",
    "--manifest-path",
    "desktop/Cargo.toml",
    "--target-dir",
    "desktop/target",
    "--target",
    "wasm32-unknown-unknown",
  ],
  { stdio: "inherit" },
);
const bytes = readFileSync(
  "desktop/target/wasm32-unknown-unknown/release/bunni_desktop.wasm",
);
writeFileSync(
  "ui/desktop.js",
  'window.bunniWasm="' + bytes.toString("base64") + '";\n',
);
