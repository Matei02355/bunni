// Disposable Windows CI only. This test installs the bundle for the runner user,
// exercises the real browser and native host, then uninstalls it.
import { chromium } from "playwright";
import { createServer } from "node:http";
import { randomUUID } from "node:crypto";
import { join, resolve } from "node:path";
import { readFile, access, rm, readdir } from "node:fs/promises";
import { execFileSync, spawn } from "node:child_process";
import assert from "node:assert/strict";
import { setTimeout as delay } from "node:timers/promises";
if (process.platform !== "win32" || process.env.GITHUB_ACTIONS !== "true")
  throw Error("Run only on a fresh Windows Actions VM.");
const installer = resolve(process.argv[2]);
const dir = join(process.env.RUNNER_TEMP, "Bunni Smoke Test");
const extension = join(dir, "extension");
const extensionId = JSON.parse(await readFile("src-tauri/host/io.bunni.json"))
  .allowed_origins[0];
const name = "Bunni-" + randomUUID() + ".zip";
const bytes = Buffer.alloc(2700031, 0x4b);
const downloads = join(process.env.USERPROFILE, "Downloads");
const file = join(downloads, name);
const requests = [];
const server = createServer((req, res) => {
  if (req.url === "/")
    return res
      .writeHead(200, { "Content-Type": "text/html" })
      .end('<a href="/file.zip">Download</a>');
  if (req.url !== "/file.zip") return res.writeHead(404).end();
  const native = req.headers["user-agent"]?.startsWith("Bunni/");
  requests.push([native, req.headers.range]);
  const range = req.headers.range?.match(/^bytes=(\d+)-(\d+)$/);
  let body = bytes;
  if (range) {
    body = bytes.subarray(+range[1], +range[2] + 1);
    res.statusCode = 206;
    res.setHeader(
      "Content-Range",
      `bytes ${range[1]}-${range[2]}/${bytes.length}`,
    );
  }
  res.setHeader("ETag", '"bunni-fixture"');
  res.setHeader("Content-Length", body.length);
  res.setHeader("Content-Type", "application/zip");
  res.setHeader("Content-Disposition", `attachment; filename="${name}"`);
  res.flushHeaders();
  // Keep the browser's original request in progress long enough to pause.
  if (!native) {
    res.write(body.subarray(0, 512));
    setTimeout(() => res.end(body.subarray(512)), 12000).unref();
  } else res.end(body);
});
await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
const url = "http://127.0.0.1:" + server.address().port;
const data = join(process.env.LOCALAPPDATA, "io.github.matei02355.bunni");
let context, webview, desktop;
const executable = join(dir, "bunni.exe");
const startup = () => {
  try {
    return execFileSync(
      "reg",
      [
        "query",
        "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run",
        "/v",
        "Bunni",
      ],
      { encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] },
    )
      .trim()
      .split(/REG_SZ\s+/)
      .pop();
  } catch (error) {
    if (error.status === 1) return null;
    throw error;
  }
};
// The single-instance plugin creates a WS_VISIBLE, zero-sized "-siw"
// helper. MainWindowHandle may pick that instead of the real WebView.
// Inspect every top-level window and require a matching Bunni window even
// for the hidden case, so an absent or crashed app cannot pass this check.
function visible() {
  const script = `
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class BunniWindows {
  private delegate bool Visitor(IntPtr hwnd, IntPtr data);
  [DllImport("user32.dll")] private static extern bool EnumWindows(Visitor visit, IntPtr data);
  [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] private static extern int GetWindowText(IntPtr hwnd, StringBuilder title, int limit);
  [DllImport("user32.dll")] private static extern bool IsWindowVisible(IntPtr hwnd);
  public static string State(uint pid) {
    string state = "missing";
    EnumWindows(delegate(IntPtr hwnd, IntPtr unused) {
      uint owner;
      GetWindowThreadProcessId(hwnd, out owner);
      if (owner != pid) return true;
      var title = new StringBuilder(256);
      GetWindowText(hwnd, title, title.Capacity);
      if (title.ToString() != "Bunni") return true;
      state = IsWindowVisible(hwnd) ? "visible" : "hidden";
      return state != "visible";
    }, IntPtr.Zero);
    return state;
  }
}
'@
[BunniWindows]::State(${desktop.pid})
`;
  const state = execFileSync(
    "powershell.exe",
    ["-NoProfile", "-NonInteractive", "-Command", script],
    { encoding: "utf8", timeout: 15000 },
  ).trim();
  assert(["hidden", "visible"].includes(state), "Bunni window state: " + state);
  return state === "visible";
}
// Only the second, test-only NSIS bundle listens on this loopback port.
const debugPort = Number(process.env.BUNNI_CI_PORT);
assert(Number.isInteger(debugPort) && debugPort > 0 && debugPort <= 65535);
const endpoint = "http://127.0.0.1:" + debugPort;
const env = {
  ...process.env,
  WEBVIEW2_USER_DATA_FOLDER: join(
    process.env.RUNNER_TEMP,
    "Bunni-WebView-" + randomUUID(),
  ),
};
async function until(check, label) {
  let last;
  for (let i = 0; i < 160; i++) {
    if (desktop?.exitCode != null && label !== "quitting Bunni")
      throw Error("Bunni exited with " + desktop.exitCode + " during " + label);
    try {
      const value = await check();
      if (value) return value;
    } catch (err) {
      last = err;
    }
    await delay(250);
  }
  throw Error("Timed out waiting for " + label, { cause: last });
}
try {
  execFileSync(installer, ["/S", "/D=" + dir], {
    timeout: 180000,
    windowsVerbatimArguments: true,
  });
  for (const name of [
    "bunni.exe",
    "bunni-host.exe",
    "io.bunni.json",
    "extension/manifest.json",
  ]) {
    await access(join(dir, name));
  }
  for (const vendor of ["Google\\Chrome", "Microsoft\\Edge"]) {
    const value = execFileSync(
      "reg",
      [
        "query",
        "HKCU\\Software\\" + vendor + "\\NativeMessagingHosts\\io.bunni",
        "/ve",
      ],
      { encoding: "utf8" },
    );
    assert(value.includes(join(dir, "io.bunni.json")));
  }
  assert.equal(startup(), '"' + executable + '" --tray');
  desktop = spawn(executable, ["--tray"], { env, stdio: "inherit" });
  await until(
    async () =>
      /^[a-f0-9]{32}$/.test(await readFile(join(data, "channel"), "utf8")),
    "tray native messaging listener",
  );
  assert.equal(visible(), false, "sign-in showed the main window");
  execFileSync(executable, ["--tray"], { timeout: 10000 });
  assert.equal(visible(), false, "duplicate sign-in showed the main window");
  context = await chromium.launchPersistentContext("", {
    channel: "chromium",
    headless: true,
    args: [
      "--disable-extensions-except=" + extension,
      "--load-extension=" + extension,
    ],
  });
  const worker =
    context.serviceWorkers()[0] ||
    (await context.waitForEvent("serviceworker"));
  assert.equal(worker.url(), extensionId + "worker.js");
  const popup = await context.newPage();
  await popup.goto(extensionId + "popup.html");
  await popup.waitForSelector("#status.good", { timeout: 12000 });
  await popup.click("#open");
  await until(visible, "showing the tray window from Chromium");
  const browserInfo = execFileSync(
    "powershell.exe",
    [
      "-NoProfile",
      "-NonInteractive",
      "-Command",
      "Get-CimInstance Win32_Process -Filter 'Name = \"msedgewebview2.exe\"' | Where-Object ParentProcessId -eq " +
        desktop.pid +
        " | ForEach-Object { if ($_.CommandLine -match '--remote-debugging-port=([0-9]+)') { $Matches[1] } }",
    ],
    { encoding: "utf8" },
  ).trim();
  console.log("Test WebView2 port", browserInfo || "unreported");
  await until(
    async () => (await fetch(endpoint + "/json/list")).ok,
    "WebView2 after restore",
  );
  webview = await chromium.connectOverCDP(endpoint);
  const app = await until(
    () =>
      webview
        .contexts()
        .flatMap((c) => c.pages())
        .find((p) => p.url().includes("tauri.localhost")),
    "desktop controls",
  );
  await app.waitForSelector("#empty:not([hidden])");
  await app.click("#settings");
  await app.waitForSelector("#startup:checked");
  await app.locator("#startup").uncheck();
  assert.equal(await app.isChecked("#autoUpdate"), true);
  assert.equal(
    await app.isEnabled("#autoUpdate"),
    true,
    "installed build must recognize NSIS",
  );
  await app.locator("#autoUpdate").uncheck();
  await app.click("#prefs .primary");
  await until(() => startup() === null, "startup opt-out");
  await until(
    async () =>
      JSON.parse(await readFile(join(data, "queue.json"))).settings
        .autoUpdate === false,
    "updater preference persistence",
  );
  await app.click("#mini");
  await until(
    async () => await app.evaluate(() => innerWidth <= 450),
    "compact mode",
  );
  await app.click("#mini");
  await app.click("#close");
  await until(() => !visible(), "close to tray");
  execFileSync(executable, [], { timeout: 10000 });
  await until(visible, "reopen the same window");
  const browser = await context.newPage();
  await browser.goto(url);
  await browser.click("a");
  await app.waitForSelector("#new[open]", { timeout: 20000 });
  await app.fill("#name", name);
  await app.click("#new button[value=start]");
  await app.waitForSelector(".row.done", { timeout: 20000 });
  const item = await until(async () => {
    const queue = JSON.parse(await readFile(join(data, "queue.json")));
    return queue.jobs.find((j) => j.name === name && j.status === "done");
  }, "download persistence");
  const actual = await readFile(join(item.folder, name));
  assert(actual.equals(bytes), "installed app saved incorrect bytes");
  assert(
    requests.filter(([native]) => native).length >= 4,
    "expected multiple ranges",
  );
  await until(
    async () =>
      await worker.evaluate(async () => {
        const all = await chrome.storage.local.get(null);
        const active = await chrome.downloads.search({ state: "in_progress" });
        return (
          !active.length &&
          !Object.keys(all).some((key) => key.startsWith("capture:"))
        );
      }),
    "Chrome handoff cleanup",
  );
  await app.screenshot({ path: "release/screens/windows.png" });
  await app.click("#settings");
  await app.waitForSelector("#startup:enabled");
  assert.equal(await app.isChecked("#startup"), false);
  await app.locator("#tray").uncheck();
  await app.click("#prefs .primary");
  await app.waitForSelector("#prefs", { state: "hidden" });
  console.log(
    "Installed, checked tray-only sign-in and restore, captured a browser download and verified all bytes.",
  );
  await app.click("#close").catch(() => {});
  await until(() => desktop.exitCode !== null, "quitting Bunni");
  execFileSync(installer, ["/S", "/UPDATE", "/D=" + dir], {
    timeout: 180000,
    windowsVerbatimArguments: true,
  });
  assert.equal(startup(), null, "an update reversed the startup opt-out");
} finally {
  if (desktop?.exitCode === null) desktop.kill();
  await context?.close().catch(() => {});
  await webview?.close().catch(() => {});
  server.closeAllConnections();
  server.close();
  await rm(file, { force: true });
  console.log("Server requests", requests);
  console.log("Installation contents", await readdir(dir).catch(() => []));
  try {
    execFileSync(join(dir, "uninstall.exe"), ["/S"], { timeout: 30000 });
  } catch {}
}
