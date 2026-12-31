import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync, mkdirSync } from "node:fs";
mkdirSync("desktop/target", { recursive: true });
const source = "browser/handoff.rs";
const wasm = "desktop/target/handoff.wasm";
const test =
  "desktop/target/handoff-tests" + (process.platform === "win32" ? ".exe" : "");
const rustc = (...args) =>
  execFileSync("rustc", ["--edition=2024", source, ...args], {
    stdio: "inherit",
  });
rustc("--test", "-o", test);
execFileSync(test, [], { stdio: "inherit" });
rustc(
  "--target",
  "wasm32-unknown-unknown",
  "-C",
  "strip=symbols",
  "-C",
  "opt-level=s",
  "-C",
  "panic=abort",
  "-o",
  wasm,
);
writeFileSync(
  "extension/policy.js",
  'globalThis.bunniPolicy="' + readFileSync(wasm).toString("base64") + '";\n',
);
