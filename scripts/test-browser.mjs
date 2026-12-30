import { chromium } from "playwright";
import { resolve, join } from "node:path";
import { readFile, mkdir } from "node:fs/promises";
import assert from "node:assert/strict";

const directory = resolve("extension");
const manifest = JSON.parse(await readFile("src-tauri/host/io.bunni.json"));
const base = manifest.allowed_origins[0];
const context = await chromium.launchPersistentContext("", {
  channel: "chromium",
  headless: true,
  args: [
    "--disable-extensions-except=" + directory,
    "--load-extension=" + directory,
  ],
});
try {
  const worker =
    context.serviceWorkers()[0] ||
    (await context.waitForEvent("serviceworker", { timeout: 15000 }));
  assert.equal(worker.url(), base + "worker.js");
  const page = await context.newPage();
  const errors = [];
  page.on("pageerror", (error) => errors.push(String(error)));
  await page.goto(base + "popup.html");
  await page.locator("#status.good, #status.error").waitFor();
  assert(await page.isChecked("#enabled"));
  assert(await page.isChecked("#review"));
  await page.click("#enabled");
  assert(await page.isDisabled("#review"));
  await page.reload();
  await page.locator("#review:disabled").waitFor();
  await page.click("#enabled");
  await page.locator("#review:enabled").waitFor();
  await page.fill("#url", "file:///local.bin");
  await page.click("#send");
  await page.getByText("Use a complete HTTP or HTTPS link.").waitFor();
  await page.fill("#url", "");
  assert.deepEqual(errors, []);
  const out = process.env.SHOTS || "release/screens";
  await mkdir(out, { recursive: true });
  await page.locator("body").screenshot({ path: join(out, "popup.png") });
  console.log(
    "Chromium loaded the fixed-ID unpacked extension, worker and popup. Toggle persisted across reload.",
  );
} finally {
  await context.close();
}
