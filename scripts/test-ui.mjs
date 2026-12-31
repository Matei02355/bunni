import { chromium } from "playwright";
import { resolve, join } from "node:path";
import { pathToFileURL } from "node:url";
import { mkdir } from "node:fs/promises";
import assert from "node:assert/strict";

const output = process.env.SHOTS || "release/screens";
await mkdir(output, { recursive: true });
const browser = await chromium.launch();
const page = await browser.newPage({
  viewport: { width: 660, height: 566 },
  deviceScaleFactor: 2,
});
const errors = [];
page.on("pageerror", (e) => errors.push(String(e)));
const shot = async (name) => {
  await page.evaluate(() => document.fonts.ready);
  await page.waitForTimeout(300);
  await page.screenshot({
    path: join(output, name + ".png"),
    animations: "disabled",
  });
};
try {
  await page.clock.install();
  await page.addInitScript(() => {
    const folder = "C:\\Users\\Alex\\Downloads";
    const state = (window.demo = {
      jobs: [],
      reviews: [],
      settings: {
        folder,
        connections: 6,
        concurrent: 3,
        tray: true,
        notify: true,
        autoUpdate: true,
      },
      extension: "C:\\Users\\Alex\\AppData\\Local\\Bunni\\extension",
      version: "2.2.1",
      update: { phase: "idle" },
    });
    window.startup = true;
    const run = async (name, { request: r, automatic, enabled } = {}) => {
      if (name === "snapshot") return structuredClone(state);
      if (name === "windows_startup") {
        if (typeof enabled === "boolean") window.startup = enabled;
        return window.startup;
      }
      if (name === "check_update") {
        state.update = { phase: "current" };
        return;
      }
      if (name === "install_update") {
        window.installs ??= [];
        window.installs.push(automatic);
        state.update = { phase: "installing" };
        window.changed();
        return;
      }
      if (name === "choose_folder") return "D:\\Media";
      if (name !== "action") throw Error("Unexpected command");
      window.last = r;
      if (r.action === "settings") state.settings = r.settings;
      if (r.action === "accept" || r.action === "decline")
        state.reviews.shift();
      if (r.action === "add")
        for (const url of r.urls)
          state.jobs.push({
            id: crypto.randomUUID(),
            name: r.name || url.split("/").pop(),
            url,
            status: r.paused ? "paused" : "queued",
            folder,
            speed: 0,
          });
    };
    window.__TAURI__ = {
      core: { invoke: run },
      event: { listen: async (_, fn) => (window.changed = fn) },
      window: {
        getCurrentWindow: () => ({
          close: () => {
            window.lastWindowAction = "close";
          },
          minimize: () => {
            window.lastWindowAction = "minimize";
          },
        }),
      },
    };
  });
  await page.goto(pathToFileURL(resolve("ui/index.html")).href);
  await page.waitForSelector("#empty:not([hidden])");
  await shot("welcome");
  await page.click("#setup");
  await shot("setup");
  await page.keyboard.press("Escape");
  await page.click("#add");
  await page.fill(
    "#links",
    "https://example.org/a.zip\nhttps://example.org/b.mp3",
  );
  assert.equal(await page.locator("#fileName").isVisible(), false);
  await page.click("button[value=later]");
  await page.waitForSelector(".row.paused");
  assert.equal(await page.locator(".row").count(), 2);
  await page.click("#settings");
  assert.equal(await page.inputValue("#connections"), "6");
  await page.selectOption("#connections", "32");
  await page.click("#defaultDest");
  await page.click("#checkUpdate");
  await page.waitForSelector("#updateStatus[data-phase=current]");
  assert.equal(await page.isChecked("#startup"), true);
  assert.equal(await page.isChecked("#tray"), true);
  await shot("preferences");
  await page.locator("#startup").uncheck();
  await page.locator("#autoUpdate").uncheck();
  await page.click("#prefs .primary");
  assert.equal(await page.evaluate(() => demo.settings.connections), 32);
  assert.equal(await page.evaluate(() => demo.settings.autoUpdate), false);
  assert.equal(await page.evaluate(() => window.startup), false);
  await page.click("#min");
  assert.equal(await page.evaluate(() => window.lastWindowAction), "close");
  await page.click("#settings");
  assert.equal(await page.isChecked("#startup"), false);
  await page.locator("#startup").check();
  await page.keyboard.press("Escape");
  assert.equal(await page.evaluate(() => window.startup), false);
  await page.click("#settings");
  await page.locator("#startup").check();
  await page.locator("#tray").uncheck();
  await page.click("#prefs .primary");
  assert.equal(await page.evaluate(() => window.startup), true);
  await page.click("#min");
  assert.equal(await page.evaluate(() => window.lastWindowAction), "minimize");
  assert.equal(
    await page.evaluate(() => window.demo.settings.folder),
    "D:\\Media",
  );
  await page.evaluate(() => {
    document.querySelector("#toast").hidden = true;
    const mb = 2 ** 20;
    const job = (name, host, status, received, total, speed = 0) => ({
      id: crypto.randomUUID(),
      name,
      url: "https://" + host + "/" + name,
      folder: demo.settings.folder,
      status,
      received: Math.round(received * mb),
      total: Math.round(total * mb),
      speed: Math.round(speed * mb),
      connections: 6,
    });
    demo.connected = true;
    demo.jobs = [
      job("Inter-4.1.zip", "github.com", "done", 31.4, 31.4),
      job("Studio references.pdf", "files.example.org", "done", 6.8, 6.8),
      job("Night Drive.flac", "music.example.org", "paused", 14.2, 38.5),
      job(
        "Alpine Sunrise • 4K.mp4",
        "media.example.org",
        "downloading",
        739,
        2522,
        12.7,
      ),
      job(
        "Blender 5.0.0 Windows x64.msi",
        "download.blender.org",
        "downloading",
        245.2,
        357.8,
        18.3,
      ),
    ];
    const active = demo.jobs.at(-1);
    active.parts = [82, 71, 66, 65, 60, 67].map((n) => [n, 100]);
    historyPoints.push(
      4,
      8,
      7,
      9,
      10,
      6,
      11,
      13,
      16,
      10,
      14,
      10,
      20,
      19,
      21,
      22,
      18,
      16,
      22,
      17,
      18,
      13,
      11,
      17,
      23,
      24,
      17,
      19,
      20,
      25,
      22,
      26,
      23,
      28,
      25,
    );
    for (let i = 0; i < historyPoints.length; i++) historyPoints[i] *= mb;
    animateStats();
    changed();
  });
  await page.waitForSelector(".row.done");
  await page.setViewportSize({ width: 660, height: 620 });
  await shot("queue");
  await page.locator(".row").first().locator(".filename").click();
  assert.equal(await page.locator("#parts progress").count(), 6);
  await shot("details");
  await page.keyboard.press("Escape");
  await page.locator(".row").first().locator(".more").click();
  await page.getByText("Cancel download", { exact: true }).click();
  await page.waitForSelector("#confirm[open]");
  await page.keyboard.press("Escape");
  await page.click("#search");
  await page.fill("#query", "blend");
  assert.equal(await page.locator(".row").count(), 1);
  await page.keyboard.press("Escape");
  await page.click("[data-filter=paused]");
  await page.click(".quick");
  assert.equal(await page.evaluate(() => last.action), "resume");
  await page.click("[data-filter=all]");
  await page.setViewportSize({ width: 440, height: 400 });
  await shot("compact");
  await page.evaluate(() => {
    demo.jobs.push({
      ...demo.jobs[0],
      id: "bad",
      name: "<svg onload=alert(1)> extremely long text " + "A".repeat(256),
      status: "failed",
      error: "The server declined this request.",
    });
    changed();
  });
  await page.waitForSelector(".row.failed");
  assert.equal(await page.locator(".filename svg").count(), 0);
  await page.setViewportSize({ width: 414, height: 388 });
  assert.equal(
    await page.evaluate(() => document.documentElement.scrollWidth),
    414,
  );
  await page.evaluate(() => {
    demo.reviews.push({
      id: "test",
      url: "https://downloads.example.org/sample.zip",
      name: "sample.zip",
      browser: true,
      size: 2800000,
    });
    changed();
  });
  await page.waitForSelector("#new[open]");
  await shot("review");
  await page.click("#back");
  assert.equal(await page.evaluate(() => last.action), "decline");
  await page.click("#add");
  await page.fill("#links", "file:///test.exe");
  await page.click("#new .primary");
  await page.waitForSelector("#new .error:not([hidden])");
  await page.keyboard.press("Escape");
  await page.evaluate(async () => {
    demo.update = { phase: "ready", version: "2.3.0" };
    await refresh();
  });
  await page.waitForSelector("#updateBanner:not([hidden])");
  assert.equal(await page.isDisabled("#restart"), true);
  await page.clock.fastForward(65000);
  assert.equal(await page.evaluate(() => window.installs), undefined);
  await page.evaluate(async () => {
    demo.jobs.forEach((j) => (j.status = "paused"));
    await refresh();
  });
  await page.clock.fastForward(65000);
  assert.equal(await page.evaluate(() => window.installs), undefined);
  await page.click("#settings");
  await page.locator("#autoUpdate").check();
  await page.click("#prefs .primary");
  await page.waitForFunction(() =>
    document.querySelector("#restartHint").textContent.includes("Restarting"),
  );
  await shot("update");
  assert.equal(
    await page.evaluate(() => document.documentElement.scrollWidth),
    414,
  );
  await page.click("#snooze");
  await page.clock.fastForward(65000);
  assert.equal(await page.evaluate(() => window.installs), undefined);
  await page.click("#settings");
  await page.click("#checkUpdate");
  await page.waitForFunction(() => window.installs?.length);
  assert.deepEqual(await page.evaluate(() => window.installs), [false]);
  // Simulate the next launch with automatic updating enabled.
  await page.reload();
  await page.waitForSelector("#empty:not([hidden])");
  await page.evaluate(async () => {
    demo.update = { phase: "ready", version: "2.3.0" };
    await refresh();
  });
  await page.click("#add");
  await page.clock.fastForward(65000);
  assert.equal(await page.evaluate(() => window.installs), undefined);
  await page.keyboard.press("Escape");
  await page.clock.fastForward(1500);
  await page.clock.fastForward(45000);
  await page.keyboard.press("ArrowRight");
  await page.clock.fastForward(30000);
  assert.equal(await page.evaluate(() => window.installs), undefined);
  await page.clock.fastForward(61000);
  assert.deepEqual(await page.evaluate(() => window.installs), [true]);
  assert.deepEqual(errors, []);
  console.log(
    "Desktop controls, startup switch, tray behavior, review, compact layout, batch and update checks passed.",
  );
} finally {
  await browser.close();
}
