// Called from the Rust test so both sides use an isolated temporary directory.
import { chromium } from "playwright";
import { createServer } from "node:http";
import { resolve, join } from "node:path";
import { mkdir, readFile, writeFile } from "node:fs/promises";
import assert from "node:assert/strict";
import { setTimeout as delay } from "node:timers/promises";
const root = process.argv[2];
const profile = join(root, "profile");
const directory = resolve("../extension");
const manifest = JSON.parse(await readFile("host/io.bunni.json"));
const base = manifest.allowed_origins[0];
manifest.path = join(root, "bunni-host");
await mkdir(join(profile, "NativeMessagingHosts"), { recursive: true });
await writeFile(
  join(profile, "NativeMessagingHosts", "io.bunni.json"),
  JSON.stringify(manifest),
);
const data = Buffer.alloc(2700031);
for (let i = 0; i < data.length; i++) data[i] = i % 231;
const calls = [];
const server = createServer((req, res) => {
  if (req.url === "/")
    return res
      .writeHead(200, { "Content-Type": "text/html" })
      .end('<a href="/kit.zip">kit</a><a href="/private.zip">private</a>');
  if (!["/kit.zip", "/private.zip"].includes(req.url))
    return res.writeHead(404).end();
  const native = req.headers["user-agent"]?.startsWith("Bunni/");
  calls.push([req.url, native, req.headers.range]);
  if (native && req.url === "/private.zip") {
    res.writeHead(200, { "Content-Type": "text/html" });
    res.end("Login required");
    return;
  }
  let body = data;
  const r = req.headers.range?.match(/^bytes=(\d+)-(\d+)$/);
  if (r) {
    res.statusCode = 206;
    body = data.subarray(+r[1], +r[2] + 1);
    res.setHeader("Content-Range", `bytes ${r[1]}-${r[2]}/${data.length}`);
  }
  res.setHeader("Content-Length", body.length);
  res.setHeader("Content-Type", "application/zip");
  res.setHeader(
    "Content-Disposition",
    "attachment; filename=" + req.url.slice(1),
  );
  res.setHeader("ETag", '"example"');
  if (native) return res.end(body);
  res.write(body.subarray(0, 512));
  setTimeout(() => res.end(body.subarray(512)), 2200).unref();
});
await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
const context = await chromium.launchPersistentContext(profile, {
  channel: "chromium",
  headless: true,
  downloadsPath: join(root, "browser-files"),
  args: [
    "--disable-extensions-except=" + directory,
    "--load-extension=" + directory,
  ],
});
try {
  const worker =
    context.serviceWorkers()[0] ||
    (await context.waitForEvent("serviceworker"));
  assert.equal(worker.url(), base + "worker.js");
  const popup = await context.newPage();
  await popup.goto(base + "popup.html");
  await popup.locator("#status.good, #status.error").waitFor();
  assert.equal(
    await popup.locator("#status").textContent(),
    "Desktop app ready",
  );
  await popup.uncheck("#review");
  await popup.waitForFunction(
    async () => (await chrome.storage.local.get("review")).review === false,
  );
  const page = await context.newPage();
  await page.goto("http://127.0.0.1:" + server.address().port);
  const click = async (text) => {
    const d = page.waitForEvent("download", { timeout: 8000 });
    await page.getByText(text, { exact: true }).click();
    return d;
  };
  const download = await click("kit");
  const error = await download.failure();
  const list = () =>
    readFile(join(root, "queue.json"), "utf8").then(JSON.parse);
  const queue = await list();
  assert.equal(queue.jobs.length, 1, JSON.stringify({ calls, queue }));
  assert.equal(queue.jobs[0].status, "done");
  assert.equal(queue.jobs[0].name, "kit.zip");
  assert(error, "Original should have been cancelled");
  assert(
    (await readFile(join(root, "downloads", queue.jobs[0].name))).equals(data),
  );
  assert.equal(calls.filter(([, native]) => native).length, 4);
  await click("private");
  let item;
  for (let i = 0; i < 45; i++) {
    item = await worker.evaluate(async () =>
      (await chrome.downloads.search({})).find((d) =>
        d.url.endsWith("/private.zip"),
      ),
    );
    if (item?.state === "complete" || item?.state === "interrupted") break;
    await delay(120);
  }
  assert.equal(item?.state, "complete");
  const path = item.filename;
  assert(path.startsWith(join(root, "browser-files")));
  assert(
    (await readFile(path)).equals(data),
    "Browser did not finish login-bound file",
  );
  assert(calls.some(([url, native]) => native && url === "/private.zip"));
  assert.equal((await list()).jobs.length, 1);
  await delay(100);
  assert(
    !Object.keys(
      await worker.evaluate(() => chrome.storage.local.get(null)),
    ).some((key) => key.startsWith("capture:")),
  );
  console.log(
    "Chromium → native host → Rust handoff and login fallback both verified byte for byte.",
  );
} finally {
  server.closeAllConnections();
  server.close();
  await context.close();
}
