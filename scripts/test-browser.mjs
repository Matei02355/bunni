import { chromium } from "playwright";
import { join } from "node:path";
import { tmpdir } from "node:os";
import { readFile, mkdir, mkdtemp, cp, rm, writeFile } from "node:fs/promises";
import assert from "node:assert/strict";

const directory = await mkdtemp(join(tmpdir(), "bunni-extension-"));
await cp("extension", directory, { recursive: true });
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
  // --load-extension bypasses the initial UI. As in the unpacked setup,
  // Developer mode must be on for Chromium to allow a subsequent reload.
  await page.goto("chrome://extensions/");
  const toggle = page.locator("extensions-toolbar #devMode");
  if (
    (await toggle.getAttribute("aria-pressed")) !== "true" &&
    (await toggle.getAttribute("aria-checked")) !== "true"
  )
    await toggle.click();
  await page.close();
  const path = join(directory, "manifest.json");
  const upgraded = JSON.parse(await readFile(path));
  upgraded.version = "9999.0.0";
  await writeFile(path, JSON.stringify(upgraded));
  // Exercise an on-disk bundle upgrade in an isolated unpacked extension.
  await worker.evaluate(async () => {
    await chrome.storage.local.set({ review: false });
    await chrome.alarms.create("bunni-local-update", {
      when: Date.now() + 500,
    });
  });
  const replacement = await context.waitForEvent("serviceworker", {
    timeout: 15000,
  });
  assert.equal(replacement.url(), worker.url());
  assert.deepEqual(
    await replacement.evaluate(async () => [
      chrome.runtime.getManifest().version,
      (await chrome.storage.local.get("review")).review,
    ]),
    [upgraded.version, false],
  );
  console.log(
    "Chromium loaded the extension, reloaded updated local files and preserved its ID and settings.",
  );
} finally {
  await context.close();
  await rm(directory, { recursive: true, force: true });
}
