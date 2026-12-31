// Run from a clean release checkout on the machine holding the updater key.
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";

const repo = "Matei02355/bunni";
const { version } = JSON.parse(readFileSync("package.json", "utf8"));
const tag = "v" + version;
const win = process.platform === "win32";
const read = (...args) =>
  execFileSync("git", args, { encoding: "utf8" }).trim();
const run = (cmd, ...args) =>
  execFileSync(cmd, args, { stdio: "inherit", shell: win && cmd === "npm" });
const commit = read("rev-parse", "HEAD");
if (process.argv[2] !== commit || read("status", "--porcelain"))
  throw Error("Pass the full release commit SHA and use a clean checkout.");
if (!/^\d+\.\d+\.\d+$/.test(version)) throw Error("Expected a stable version.");
const key = process.env.TAURI_SIGNING_PRIVATE_KEY_PATH ||
  join(homedir(), ".tauri", "bunni", "updater.key");
if (!existsSync(key)) throw Error("Local Bunni updater key is missing.");
if (process.env.BUNNI_STAGED_RELEASE)
  throw Error("Unset BUNNI_STAGED_RELEASE before verifying the live feed.");
run("gh", "auth", "status", "--hostname", "github.com");
run("npm", "ci");
run("npm", "test");
run("npm", "run", "test:rust");
run("npm", "exec", "--", "playwright", "install", "chromium");
run("npm", "run", "test:ui");
run("npm", "run", "test:browser");
const cross = ["--runner", "cargo-xwin", "--target", "x86_64-pc-windows-msvc"];
run("npm", "run", "build", "--", ...(win ? [] : cross), "--ci");
if (read("rev-parse", "HEAD") !== commit || read("status", "--porcelain", "--untracked-files=no"))
  throw Error("Tracked files or HEAD changed during build.");
run("npm", "run", "release:prepare");
const setup = "Bunni-Setup-" + version + "-x64.exe";
const assets = [
  setup, setup + ".sig", "Bunni-Extension-" + version + ".zip",
  "latest.json", "SHA256SUMS.txt",
].map((file) => join("release", tag, file));
run("gh", "release", "create", tag, "--repo", repo, "--target", commit,
  "--title", "Bunni " + version + " for Windows", "--generate-notes",
  "--latest", ...assets);
run("npm", "run", "release:verify");
