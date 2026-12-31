import test from "node:test";
import assert from "node:assert/strict";
import { createHash, randomUUID } from "node:crypto";
import { readFileSync } from "node:fs";
import vm from "node:vm";

const source = readFileSync("extension/worker.js", "utf8");
const step = () => new Promise((resolve) => setImmediate(resolve));

test("unpacked extension ID matches the installed native host and needs no site permissions", () => {
  const manifest = JSON.parse(readFileSync("extension/manifest.json"));
  const native = JSON.parse(readFileSync("src-tauri/host/io.bunni.json"));
  const bytes = createHash("sha256")
    .update(Buffer.from(manifest.key, "base64"))
    .digest("hex")
    .slice(0, 32);
  const id = Array.from(bytes, (c) =>
    String.fromCharCode(97 + parseInt(c, 16)),
  ).join("");
  assert.deepEqual(native.allowed_origins, ["chrome-extension://" + id + "/"]);
  assert(
    !manifest.permissions.includes("cookies") && !manifest.host_permissions,
  );
  assert(manifest.permissions.includes("nativeMessaging"));
});

async function environment(overrides = {}) {
  const events = () => ({
    addListener(fn) {
      this.fn = fn;
    },
  });
  const item = {
    id: 37,
    url: "https://cdn.example.org/archive?token=secret",
    filename: "C:\\Users\\Me\\Downloads\\kit.zip",
    danger: "safe",
    state: "in_progress",
    paused: false,
    totalBytes: 9000000,
    ...overrides.item,
  };
  const calls = [],
    messages = [],
    stored = { ...overrides.storage };
  const chrome = {
    notifications: { create: async () => {} },
    action: {
      setBadgeText: async () => {},
      setBadgeBackgroundColor: async () => {},
    },
    alarms: {
      onAlarm: events(),
      clear: async () => {},
      create: async () => {},
    },
    contextMenus: {
      onClicked: events(),
      removeAll: async () => {},
      create() {},
    },
    downloads: {
      onCreated: events(),
      search: async () => [{ ...item }],
      pause: async () => {
        calls.push("pause");
        item.paused = true;
      },
      resume: async () => {
        calls.push("resume");
        item.paused = false;
      },
      cancel: async () => {
        calls.push("cancel");
        if (overrides.failCancel) throw Error("closing");
        item.state = "interrupted";
        item.error = "USER_CANCELED";
      },
      erase: async () => {
        calls.push("erase");
      },
    },
    storage: {
      onChanged: events(),
      local: {
        get: async (defaults) => structuredClone({ ...defaults, ...stored }),
        set: async (changes) => {
          assert(!JSON.stringify(changes).includes("secret"));
          Object.assign(stored, structuredClone(changes));
        },
        remove: async (key) => {
          delete stored[key];
        },
      },
    },
    runtime: {
      getManifest: () => ({ key: "test", version: "2.9.9" }),
      getURL: (name) => "chrome-extension://test/" + name,
      reload: () => calls.push("reload"),
      onInstalled: events(),
      onMessage: events(),
      onStartup: events(),
      connectNative(name) {
        assert.equal(name, "io.bunni");
        const port = {
          onMessage: events(),
          onDisconnect: events(),
          disconnect() {},
          postMessage(message) {
            messages.push(message);
            calls.push(message.action);
            const state =
              overrides.answer?.(message, item) ??
              {
                ping: "installed",
                capture: "pending",
                status: "accepted",
                abort: "browser",
              }[message.action];
            queueMicrotask(() => port.onMessage.fn({ state }));
          },
        };
        return port;
      },
    },
  };
  const ctx = vm.createContext({
    atob,
    importScripts: (name) => {
      assert.equal(name, "policy.js");
      vm.runInContext(readFileSync("extension/policy.js", "utf8"), ctx);
    },
    chrome,
    fetch: async (url, options) => {
      assert.equal(url, "chrome-extension://test/manifest.json");
      assert.equal(options.cache, "no-store");
      return {
        ok: true,
        json: async () => ({ key: "test", ...overrides.disk }),
      };
    },
    console,
    URL,
    crypto: { randomUUID },
    setTimeout: (fn, delay) => setTimeout(fn, delay === 650 ? 0 : delay),
    clearTimeout,
  });
  vm.runInContext(source, ctx);
  await step();
  return { ctx, item, calls, messages, stored, run: () => ctx.handoff(item) };
}

test("the bundled extension reloads only newer local versions with the same ID while idle", async () => {
  for (const disk of [
    { version: "2.9.9" },
    { version: "2.9.8" },
    { version: "2.10.0", key: "other" },
    { version: "broken" },
    { version: "2.10.0" },
  ]) {
    const env = await environment({ disk });
    env.stored["capture:37"] = {};
    await env.ctx.refreshBundle();
    assert.deepEqual(env.calls, []);
    delete env.stored["capture:37"];
    await env.ctx.refreshBundle();
    assert.deepEqual(
      env.calls,
      disk.version === "2.10.0" && !disk.key ? ["reload"] : [],
    );
  }
});

test("original remains paused until accepted, filename stays local to the download", async () => {
  const env = await environment();
  await env.run();
  assert.deepEqual(env.calls, [
    "ping",
    "pause",
    "capture",
    "status",
    "cancel",
    "erase",
  ]);
  const capture = env.messages.find((m) => m.action === "capture");
  assert.equal(capture.name, "kit.zip");
  assert.equal(capture.automatic, false);
  assert.equal(capture.size, 9000000);
  assert.deepEqual(env.stored, {});
});

test("if the app is absent no browser action occurs", async () => {
  const env = await environment({ answer: () => "offline" });
  await env.run();
  assert.deepEqual(env.calls, ["ping"]);
});

test("review off requests automatic transfer, rejection resumes once", async () => {
  const env = await environment({
    storage: { review: false },
    answer: (m) => (m.action === "status" ? "browser" : undefined),
  });
  await env.run();
  assert(env.messages.find((m) => m.action === "capture").automatic);
  assert.deepEqual(env.calls, ["ping", "pause", "capture", "status", "resume"]);
  assert.deepEqual(env.stored, { review: false });
});

test("private, non-web, paused, extension-created, unsafe and completed files stay with Chrome", async () => {
  for (const item of [
    { incognito: true },
    { url: "blob:https://example.org/1" },
    { paused: true },
    { byExtensionId: "test" },
    { danger: "content" },
    { state: "complete" },
  ]) {
    const env = await environment({ item });
    await env.run();
    assert.deepEqual(env.calls, []);
  }
  const disabled = await environment({ storage: { enabled: false } });
  await disabled.run();
  assert.deepEqual(disabled.calls, []);
});

test("manual resume cancels the outstanding review", async () => {
  const env = await environment({
    answer: (m, item) => {
      if (m.action === "capture") item.paused = false;
    },
  });
  await env.run();
  assert.deepEqual(env.calls, ["ping", "pause", "capture", "abort"]);
  assert.deepEqual(env.stored, {});
});

test("lost port checks the final decision before restoring the browser", async () => {
  const env = await environment({
    answer: (m) =>
      m.action === "status"
        ? "offline"
        : m.action === "abort"
          ? "accepted"
          : undefined,
  });
  await env.run();
  assert.deepEqual(env.calls, [
    "ping",
    "pause",
    "capture",
    "status",
    "abort",
    "cancel",
    "erase",
  ]);
});

test("failed cancellation cannot turn into a second copy after restart", async () => {
  const env = await environment({ failCancel: true });
  await env.run();
  assert.equal(env.stored["capture:37"].decision, "cancel");
  const next = await environment({
    storage: env.stored,
    item: { paused: true },
  });
  await step();
  assert.deepEqual(next.calls, ["cancel", "erase"]);
  assert.deepEqual(next.stored, {});
});

test("interrupted browser handoff before a capture ID was sent restores the paused original", async () => {
  const env = await environment({
    item: { paused: true },
    storage: { "capture:37": { decision: "resume", download: 37 } },
  });
  await step();
  assert.deepEqual(env.calls, ["resume"]);
  assert.deepEqual(env.stored, {});
});

test("the browser's temporary GUID does not hide the server filename", async () => {
  for (const filename of ["Unconfirmed 1234.crdownload", randomUUID()]) {
    const env = await environment({ item: { filename } });
    await env.run();
    assert.equal(env.messages.find((m) => m.action === "capture").name, "");
  }
});
