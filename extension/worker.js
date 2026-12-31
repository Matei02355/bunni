"use strict";
importScripts("policy.js");
const policy = new WebAssembly.Instance(
  new WebAssembly.Module(
    Uint8Array.from(atob(globalThis.bunniPolicy), (c) => c.charCodeAt(0)),
  ),
).exports;
delete globalThis.bunniPolicy;

const HOST = "io.bunni";
const PREFIX = "capture:";
const ALARM = "bunni-recovery";
const REFRESH = "bunni-local-update";
const DEFAULTS = { enabled: true, review: true };
const busy = new Set();
let requests = 0;
const wait = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const web = (raw) => {
  try {
    const url = new URL(raw);
    if (
      /^https?:$/.test(url.protocol) &&
      !url.username &&
      !url.password &&
      url.href.length <= 16384
    )
      return url.href;
  } catch {}
  return "";
};

function notify(message) {
  return chrome.notifications
    .create("bunni-status", {
      type: "basic",
      title: "Bunni",
      message,
      iconUrl: "icons/128.png",
    })
    .catch(() => {});
}

// One port per handoff. Chrome keeps the worker alive while a native port is
// open. The next worker can recover using an ID alone if Chrome restarts.
function host() {
  const port = chrome.runtime.connectNative(HOST);
  let lost = false;
  let finish;
  port.onDisconnect.addListener(() => {
    void chrome.runtime.lastError;
    lost = true;
    finish?.("offline");
  });
  port.onMessage.addListener((reply) => finish?.(reply?.state || "offline"));
  return {
    close() {
      try {
        port.disconnect();
      } catch {}
    },
    ask(message) {
      if (lost) return Promise.resolve("offline");
      return new Promise((resolve) => {
        const timeout = setTimeout(() => {
          lost = true;
          finish("offline");
          try {
            port.disconnect();
          } catch {}
        }, 14000);
        finish = (state) => {
          clearTimeout(timeout);
          finish = null;
          resolve(state);
        };
        try {
          port.postMessage(message);
        } catch {
          finish("offline");
        }
      });
    },
  };
}

async function once(message) {
  const channel = host();
  requests++;
  try {
    return await channel.ask(message);
  } finally {
    channel.close();
    requests--;
  }
}

// Keep the Rust effect names in the same order as browser/handoff.rs.
const steps = [
  "done",
  "ping",
  "checkOriginal",
  "saveResume",
  "pause",
  "checkPaused",
  "saveWaiting",
  "capture",
  "wait",
  "inspect",
  "status",
  "abort",
  "reconnect",
  "saveCancel",
  "restore",
  "inspectOriginal",
  "cancel",
  "resume",
  "checkCancelled",
  "erase",
  "forget",
];
const replies = ["other", "installed", "pending", "accepted", "offline"];
function flags(item) {
  if (!item) return 0;
  return (
    (item.state === "in_progress" ? 1 : 0) |
    (item.paused ? 2 : 0) |
    (item.incognito ? 4 : 0) |
    (item.byExtensionId ? 8 : 0) |
    (item.danger && !["safe", "deepScannedSafe"].includes(item.danger)
      ? 16
      : 0) |
    (web(item.finalUrl || item.url) ? 32 : 0) |
    (item.state === "interrupted" && item.error === "USER_CANCELED" ? 64 : 0)
  );
}

function suggestedName(path) {
  const name = (path || "").split(/[/\\]/).pop().slice(0, 512);
  // Chromium can expose its temporary GUID before the final name is known.
  if (
    /\.crdownload$/i.test(name) ||
    /^[a-f\d]{8}-(?:[a-f\d]{4}-){3}[a-f\d]{12}$/i.test(name)
  )
    return "";
  return name;
}

async function current(id) {
  return (await chrome.downloads.search({ id }))[0];
}
function save(record) {
  return chrome.storage.local.set({ [PREFIX + record.download]: record });
}

async function forget(record) {
  await chrome.storage.local.remove(PREFIX + record.download);
}

// Each transaction owns its port and durable identifier. Recovery and new
// downloads use the same Rust policy, including the final cancellation check.
async function transfer(download, record, options, step) {
  if (!step || busy.has(download)) return;
  busy.add(download);
  let channel,
    item,
    offline = false;
  try {
    while (step) {
      let reply;
      switch (steps[step]) {
        case "ping":
        case "abort":
        case "status":
          channel ??= host();
          reply = await channel.ask({ action: steps[step], id: record?.id });
          break;
        case "checkOriginal":
        case "checkPaused":
        case "inspect":
        case "inspectOriginal":
        case "checkCancelled":
          item = await current(download);
          break;
        case "saveResume":
          record = {
            id: crypto.randomUUID(),
            download,
            deadline: Date.now() + 195000,
            decision: "resume",
          };
          await save(record);
          await chrome.alarms.create(ALARM, { periodInMinutes: 0.5 });
          break;
        case "saveWaiting":
        case "saveCancel":
        case "restore":
          record.decision = {
            saveWaiting: "waiting",
            saveCancel: "cancel",
            restore: "resume",
          }[steps[step]];
          await save(record);
          break;
        case "pause":
          await chrome.downloads.pause(download);
          break;
        case "capture":
          reply = await channel.ask({
            action: "capture",
            id: record.id,
            url: web(item.finalUrl || item.url),
            name: suggestedName(item.filename),
            size: item.totalBytes > 0 ? item.totalBytes : null,
            browser: true,
            automatic: !options.review,
          });
          break;
        case "wait":
          await wait(650);
          break;
        case "reconnect":
          reply = await once({ action: "abort", id: record.id }).catch(
            () => "offline",
          );
          offline = reply === "offline";
          break;
        case "cancel":
          await chrome.downloads.cancel(download);
          break;
        case "resume":
          await chrome.downloads.resume(download);
          break;
        case "erase":
          await chrome.downloads.erase({ id: download }).catch(() => {});
          break;
        case "forget":
          await forget(record);
          break;
        default:
          throw Error("Unknown Bunni transfer step");
      }
      step = policy.advance(
        step,
        flags(item),
        Math.max(0, replies.indexOf(reply)),
        Date.now() >= record?.deadline,
        record?.decision === "cancel",
      );
    }
    if (offline)
      await notify("Bunni stopped responding. Your browser kept the download.");
  } catch {
    // A saved waiting/cancel decision must survive API errors until recovery.
    if (record?.decision === "resume") {
      try {
        const original = await current(download);
        if (original?.state === "in_progress" && original.paused)
          await chrome.downloads.resume(download);
        await forget(record);
      } catch {}
    }
  } finally {
    channel?.close();
    busy.delete(download);
  }
}
async function handoff(item) {
  if (!policy.begin(flags(item), true)) return;
  const options = await chrome.storage.local.get(DEFAULTS);
  return transfer(
    item.id,
    null,
    options,
    policy.begin(flags(item), options.enabled),
  );
}
async function recover() {
  const all = await chrome.storage.local.get(null);
  const records = Object.entries(all).filter(([key]) => key.startsWith(PREFIX));
  if (!records.length && !busy.size) return chrome.alarms.clear(ALARM);
  if (records.length)
    await chrome.alarms.create(ALARM, { periodInMinutes: 0.5 });
  await Promise.allSettled(
    records.map(([, record]) =>
      transfer(
        record.download,
        record,
        null,
        policy.recover(record.decision === "waiting"),
      ),
    ),
  );
}

async function send(raw) {
  const url = web(raw);
  if (!url) return "invalid";
  return once({
    action: "capture",
    id: crypto.randomUUID(),
    url,
    browser: false,
  });
}

async function badge() {
  const { enabled } = await chrome.storage.local.get(DEFAULTS);
  await chrome.action.setBadgeText({ text: enabled ? "" : "OFF" });
  await chrome.action.setBadgeBackgroundColor({ color: "#575962" });
}

// The signed desktop installer refreshes this directory. Read only our own
// local manifest, and leave the worker alone while it owns a download.
async function refreshBundle() {
  const active = chrome.runtime.getManifest();
  if (active.update_url || busy.size || requests) return;
  const response = await fetch(chrome.runtime.getURL("manifest.json"), {
    cache: "no-store",
  });
  if (!response.ok) return;
  const disk = await response.json();
  if (disk.key !== active.key || !/^\d+\.\d+\.\d+$/.test(disk.version)) return;
  const running = active.version.split(".").map(Number);
  const newer = disk.version.split(".").map(Number);
  if (
    !policy.should_reload(...running, ...newer, busy.size > 0 || requests > 0)
  )
    return;
  if (chrome.runtime.getContexts) {
    const views = await chrome.runtime.getContexts({
      contextTypes: ["POPUP", "TAB"],
    });
    if (views.length) return;
  }
  const saved = await chrome.storage.local.get(null);
  if (
    busy.size ||
    requests ||
    Object.keys(saved).some((key) => key.startsWith(PREFIX))
  )
    return;
  chrome.runtime.reload();
}

chrome.runtime.onInstalled.addListener(async (event) => {
  await chrome.alarms.create(REFRESH, { periodInMinutes: 30 });
  await chrome.contextMenus.removeAll();
  const patterns = ["http://*/*", "https://*/*"];
  chrome.contextMenus.create({
    id: "link",
    title: "Download link with Bunni",
    contexts: ["link"],
    targetUrlPatterns: patterns,
  });
  chrome.contextMenus.create({
    id: "media",
    title: "Download with Bunni",
    contexts: ["audio", "video", "image"],
    targetUrlPatterns: patterns,
  });
  if (event.reason === "install")
    await once({ action: "installed" }).catch(() => {});
});
chrome.contextMenus.onClicked.addListener(async (info, tab) => {
  if (tab?.incognito) return;
  const state = await send(
    info.menuItemId === "link" ? info.linkUrl : info.srcUrl,
  ).catch(() => "offline");
  if (state !== "pending")
    await notify(
      state === "invalid"
        ? "Choose a direct HTTP or HTTPS link."
        : "Open Bunni for Windows and try again.",
    );
});
chrome.runtime.onMessage.addListener((message, sender, respond) => {
  if (sender.id !== chrome.runtime.id || sender.tab?.incognito) return;
  const request =
    message.action === "send"
      ? send(message.url)
      : ["open", "ping"].includes(message.action)
        ? once({ action: message.action })
        : null;
  if (!request) return;
  request.then(respond, () => respond("offline"));
  return true;
});
chrome.downloads.onCreated.addListener((item) => {
  void handoff(item);
});
chrome.storage.onChanged.addListener((changes) => {
  if (changes.enabled) void badge();
});
chrome.alarms.onAlarm.addListener((alarm) => {
  if (alarm.name === ALARM) void recover();
  if (alarm.name === REFRESH) void refreshBundle().catch(() => {});
});
chrome.runtime.onStartup.addListener(() => {
  void chrome.alarms.create(REFRESH, { periodInMinutes: 30 });
  void refreshBundle().catch(() => {});
  void recover();
});
void badge();
void recover();
