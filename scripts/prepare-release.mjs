// Run locally on the release machine. Signing keys never belong in the repository.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { copyFileSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { join, resolve } from "node:path";

const json = (file) => JSON.parse(readFileSync(file, "utf8"));
const { version } = json("package.json");
if (
  !/^\d+\.\d+\.\d+$/.test(version) ||
  [
    json("src-tauri/tauri.conf.json").version,
    json("extension/manifest.json").version,
    json("package-lock.json").version,
  ].some((v) => v !== version)
)
  throw Error("Set matching stable app and extension versions before signing.");
const target = process.platform === "win32" ? "" : "x86_64-pc-windows-msvc";
const installer = `Bunni-Setup-${version}-x64.exe`;
const extension = `Bunni-Extension-${version}.zip`;
const input = join(
  "src-tauri",
  "target",
  target,
  "release",
  "bundle",
  "nsis",
  `Bunni_${version}_x64-setup.exe`,
);
const dir = resolve("release", "v" + version);
const asset = (name) => join(dir, name);
const key =
  process.env.TAURI_SIGNING_PRIVATE_KEY_PATH ||
  join(homedir(), ".tauri", "bunni", "updater.key");
const dirty = execFileSync(
  "git",
  ["status", "--porcelain", "--", "extension"],
  { encoding: "utf8" },
);
if (dirty)
  throw Error(
    "Commit the extension changes so the zip matches the bundled files.",
  );
mkdirSync(dir, { recursive: true });
copyFileSync(input, asset(installer));
execFileSync("git", [
  "archive",
  "--format=zip",
  "--output=" + asset(extension),
  "--add-file=extension/policy.js",
  "HEAD:extension",
]);
execFileSync(
  process.execPath,
  [
    "node_modules/@tauri-apps/cli/tauri.js",
    "signer",
    "sign",
    "--app-version",
    version,
    asset(installer),
  ],
  {
    stdio: ["ignore", "ignore", "inherit"],
    env: {
      ...process.env,
      TAURI_SIGNING_PRIVATE_KEY_PATH: key,
      TAURI_SIGNING_PRIVATE_KEY_PASSWORD:
        process.env.TAURI_SIGNING_PRIVATE_KEY_PASSWORD ?? "",
    },
  },
);
const manifest = {
  version,
  pub_date: new Date().toISOString(),
  platforms: {
    "windows-x86_64": {
      url: `https://github.com/Matei02355/bunni/releases/download/v${version}/${installer}`,
      signature: readFileSync(asset(installer + ".sig"), "utf8").trim(),
    },
  },
};
writeFileSync(asset("latest.json"), JSON.stringify(manifest, null, 2) + "\n");
execFileSync(
  "cargo",
  [
    "test",
    "--manifest-path",
    "src-tauri/Cargo.toml",
    "--locked",
    "signed_release_roundtrip",
    "--",
    "--ignored",
  ],
  {
    stdio: "inherit",
    env: { ...process.env, BUNNI_STAGED_RELEASE: dir },
  },
);
const names = [installer, installer + ".sig", extension, "latest.json"];
const sums = names.map(
  (name) =>
    createHash("sha256")
      .update(readFileSync(asset(name)))
      .digest("hex") +
    "  " +
    name,
);
writeFileSync(asset("SHA256SUMS.txt"), sums.join("\n") + "\n");
console.log("Prepared and verified Bunni " + version + " in " + dir);
