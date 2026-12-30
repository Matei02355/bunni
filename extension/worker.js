"use strict";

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

function eligible(item) {
  return (
    item?.state === "in_progress" &&
    !item.incognito &&
    !item.byExtensionId &&
    (!item.danger || ["safe", "deepScannedSafe"].includes(item.danger)) &&
    web(item.finalUrl || item.url)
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

// Persist the decision before touching the browser. A failed cancel must never
// turn into a resume after a browser restart, or the user gets two copies.
async function resolveOriginal(record, accepted) {
  const id = record.download;
  record.decision = accepted ? "cancel" : "resume";
  await save(record);
  const item = await current(id);
  if (item?.state === "in_progress") {
    if (accepted) {
      await chrome.downloads.cancel(id);
      // Only remove the interrupted entry created by our own cancellation.
      const closed = await current(id);
      if (closed?.state === "interrupted" && closed.error === "USER_CANCELED") {
        await chrome.downloads.erase({ id }).catch(() => {});
      }
    } else if (item.paused) {
      await chrome.downloads.resume(id);
    }
  }
  await forget(record);
}

async function follow(record, channel, state) {
  while (state === "pending") {
    await wait(650);
    const item = await current(record.download);
    if (
      !item ||
      item.state !== "in_progress" ||
      !item.paused ||
      !eligible(item) ||
      Date.now() >= record.deadline
    ) {
      state = await channel.ask({ action: "abort", id: record.id });
      break;
    }
    state = await channel.ask({ action: "status", id: record.id });
  }
  if (state === "offline") {
    // The app may have taken ownership just before a port broke.
    state = await once({ action: "abort", id: record.id }).catch(
      () => "offline",
    );
  }
  await resolveOriginal(record, state === "accepted");
  if (state === "offline")
    await notify("Bunni stopped responding. Your browser kept the download.");
}

async function handoff(item) {
  if (!eligible(item) || item.paused || busy.has(item.id)) return;
  busy.add(item.id);
  let channel, record;
  try {
    const options = await chrome.storage.local.get(DEFAULTS);
    if (!options.enabled) return;
    channel = host();
    // Never pause if the desktop companion is missing.
    if ((await channel.ask({ action: "ping" })) !== "installed") return;
    const before = await current(item.id);
    if (!eligible(before) || before.paused) return;
    record = {
      id: crypto.randomUUID(),
      download: item.id,
      deadline: Date.now() + 195000,
      decision: "resume",
    };
    await save(record);
    await chrome.alarms.create(ALARM, { periodInMinutes: 0.5 });
    await chrome.downloads.pause(item.id);
    const paused = await current(item.id);
    if (!eligible(paused) || !paused.paused)
      return await resolveOriginal(record, false);
    record.decision = "waiting";
    await save(record);
    const state = await channel.ask({
      action: "capture",
      id: record.id,
      url: web(paused.finalUrl || paused.url),
      name: suggestedName(paused.filename),
      size: paused.totalBytes > 0 ? paused.totalBytes : null,
      browser: true,
      automatic: !options.review,
    });
    await follow(record, channel, state);
  } catch {
    // A Chrome API failure after pause is recoverable via this durable intent.
    if (record && record.decision === "resume") {
      await resolveOriginal(record, false).catch(async () => {
        await chrome.downloads.resume(item.id).catch(() => {});
      });
    }
  } finally {
    channel?.close();
    busy.delete(item.id);
  }
}

async function recover() {
  const all = await chrome.storage.local.get(null);
  const records = Object.entries(all).filter(([key]) => key.startsWith(PREFIX));
  if (!records.length && !busy.size) {
    await chrome.alarms.clear(ALARM);
    return;
  }
  if (records.length)
    await chrome.alarms.create(ALARM, { periodInMinutes: 0.5 });
  await Promise.allSettled(
    records.map(async ([, record]) => {
      if (busy.has(record.download)) return;
      busy.add(record.download);
      let channel;
      try {
        if (record.decision === "waiting") {
          channel = host();
          const state = await channel.ask({ action: "status", id: record.id });
          await follow(record, channel, state);
        } else {
          await resolveOriginal(record, record.decision === "cancel");
        }
      } finally {
        channel?.close();
        busy.delete(record.download);
      }
    }),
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
  const first = newer.findIndex((component, i) => component !== running[i]);
  if (first < 0 || newer[first] < running[first]) return;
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
