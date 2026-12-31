"use strict";

const $ = (selector) => document.querySelector(selector);
const $$ = (selector) => [...document.querySelectorAll(selector)];
const paths = {
  mini: '<rect x="3" y="4" width="18" height="16" rx="3"/><rect x="11" y="10" width="7" height="7" rx="1"/>',
  gear: '<circle cx="12" cy="12" r="3.3"/><path d="m9 4 1-2h4l1 2 2 1 2-.2 2.3 3.8-1.6 2v2.8l1.6 2-2.3 3.8-2-.2-2 1-1 2h-4l-1-2-2-1-2 .2-2.3-3.8 1.6-2v-2.8l-1.6-2L5 4.8 7 5z"/>',
  minus: '<path d="M5 12h14"/>',
  square: '<rect x="5" y="5" width="14" height="14" rx="2"/>',
  close: '<path d="m5 5 14 14M19 5 5 19"/>',
  search: '<circle cx="10.7" cy="10.7" r="7.5"/><path d="m16.5 16.5 5 5"/>',
  plus: '<path d="M5 12h14M12 5v14" stroke-width="2.4"/>',
  pause:
    '<rect x="5.6" y="4.3" width="4.4" height="15.4" rx="1.1" fill="currentColor" stroke="none"/><rect x="14" y="4.3" width="4.4" height="15.4" rx="1.1" fill="currentColor" stroke="none"/>',
  play: '<path d="M6.5 4v16l13-8z" fill="currentColor" stroke-width="1.6"/>',
  sliders:
    '<path d="M3 7h3m5 0h10M3 17h10m5 0h3"/><circle cx="8.5" cy="7" r="2.5"/><circle cx="15.5" cy="17" r="2.5"/>',
  folder:
    '<path d="M2 6a2 2 0 0 1 2-2h5l2.5 3H20a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2Z"/><path d="M3 10h18"/>',
  download: '<path d="M12 3v13m-5-5 5 5 5-5M4 20h16"/>',
  puzzle:
    '<path d="M4 5h5a3 3 0 1 1 6 0h4v5a3 3 0 1 1 0 6v4h-5a3 3 0 1 0-6 0H4v-5a3 3 0 1 0 0-6Z"/>',
  chevron: '<path d="m9 6 6 6-6 6"/>',
  copy: '<rect x="8" y="8" width="13" height="13" rx="3"/><path d="M16 5a2 2 0 0 0-2-2H5a2 2 0 0 0-2 2v9a2 2 0 0 0 2 2"/>',
  check: '<path d="m4 12 5 5L20 6" stroke-width="2.35"/>',
  more: '<g fill="currentColor" stroke="none"><circle cx="5" cy="12" r="1.75"/><circle cx="12" cy="12" r="1.75"/><circle cx="19" cy="12" r="1.75"/></g>',
  external:
    '<path d="M14 4h6v6m0-6L10 14m9 0v4a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2h4"/>',
  retry: '<path d="M3 5v6h6M3.3 11a9 9 0 1 1 1.4 6"/>',
  trash:
    '<path d="M3 6h18M9 6V3h6v3m-10 0 1 13q0 2 2 2h8q2 0 2-2l1-13M10 10v7m4-7v7"/>',
  file: '<path d="M5 5a2 2 0 0 1 2-2h6l6 6v10a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2ZM13 3v6h6M9 13h6m-6 4h4"/>',
  image:
    '<rect x="3" y="3" width="18" height="18" rx="3"/><circle cx="9" cy="9" r="2"/><path d="m6 21 9-10 6 7"/>',
  music:
    '<path d="M9 17V5l11-2v12M9 9l11-2"/><ellipse cx="6" cy="18" rx="3" ry="2.7"/><ellipse cx="17" cy="16" rx="3" ry="2.7"/>',
  video:
    '<rect x="2.5" y="4" width="19" height="16" rx="3.5"/><path d="M10 9v6l5-3Z"/>',
  archive:
    '<path d="m3 7 9-4.8L21 7v10l-9 5-9-5zm0 0 9 5 9-5m-9 5v10M7.5 4.5l9 5v4"/>',
  app: '<rect x="3" y="3" width="7" height="7" rx="2"/><rect x="14" y="3" width="7" height="7" rx="2"/><rect x="3" y="14" width="7" height="7" rx="2"/><rect x="14" y="14" width="7" height="7" rx="2"/>',
};
const icon = (id, size = 17) =>
  `<svg aria-hidden="true" width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">${paths[id]}</svg>`;
function customize(node, id, label) {
  node.title = label;
  node.setAttribute("aria-label", label);
  if (node.dataset.loaded !== id) {
    node.dataset.loaded = id;
    node.innerHTML = icon(
      id,
      ["close", "square", "minus"].includes(id) ? 15 : 17,
    );
  }
}
for (const n of $$("[data-icon]")) {
  if (n.tagName === "BUTTON") customize(n, n.dataset.icon, n.title);
  else n.innerHTML = icon(n.dataset.icon, n.closest("footer") ? 15 : 17);
}
const { core, event: events, window: windows, dpi } = window.__TAURI__;
const win = windows.getCurrentWindow();
const invoke = core.invoke;
let state,
  filter = "all",
  focusedReview = null,
  savedSize,
  latest = 0,
  toasting,
  queueTimer;
const historyPoints = [];
const busy = (job) =>
  ["connecting", "downloading", "waiting", "queued", "stopping"].includes(
    job.status,
  );
const matches = (job, key) =>
  key === "all" || (key === "active" ? busy(job) : job.status === key);
const filters = {
  all: "All",
  active: "Active",
  paused: "Paused",
  done: "Done",
  failed: "Failed",
};
const statuses = {
  waiting: "Retrying",
  queued: "Queued",
  connecting: "Connecting",
  stopping: "Pausing",
  paused: "Paused",
  failed: "Failed",
  done: "Completed",
};
const rowNodes = new Map();

const dataSize = (n) => {
  if (n == null) return "Unknown size";
  const i = Math.min(5, Math.floor(Math.log(Math.max(1, n)) / Math.log(1024)));
  return `${Number((n / 1024 ** i).toFixed(i === 0 ? 0 : i > 2 ? 2 : 1))} ${["B", "KB", "MB", "GB", "TB", "PB"][i]}`;
};
const eta = (s) =>
  s < 60
    ? `${s}s left`
    : s < 3600
      ? `${Math.floor(s / 60)}m ${s % 60}s left`
      : `${Math.floor(s / 3600)}h ${Math.floor((s % 3600) / 60)}m left`;

function fileType(name) {
  const suffix = name.toLowerCase().split(".").pop();
  for (const [pattern, id, color] of [
    ["mp4 mkv mov avi webm m4v", "video", "#c6abff"],
    ["mp3 wav m4a flac aac ogg", "music", "#ff9aba"],
    ["zip 7z tar gz bz2 iso rar zst xz", "archive", "#ffbd75"],
    ["png jpg webp jpeg gif bmp svg avif", "image", "#75d3e6"],
    ["exe msi msix dmg pkg apk deb", "app", "#90adff"],
    ["pdf epub", "file", "#ff8c83"],
  ])
    if (pattern.split(" ").includes(suffix)) return [id, color];
  return ["file", "#9ccafd"];
}

function toast(message) {
  const box = $("#toast");
  clearTimeout(toasting);
  box.textContent = message;
  box.hidden = false;
  toasting = setTimeout(() => (box.hidden = true), 3200);
}
function report(error) {
  const note = $("dialog[open] .error");
  const text = error?.message || String(error);
  if (!note) return toast(text);
  note.textContent = text;
  note.hidden = false;
}
async function request(action, values = {}) {
  await invoke("action", { request: { action, ...values } });
  await refresh();
}
const doAction = (action, id = "") => request(action, { id }).catch(report);
async function refresh() {
  const ticket = ++latest;
  try {
    const next = await invoke("snapshot");
    if (ticket !== latest) return;
    state = next;
    render();
  } catch (e) {
    report(e);
  }
}
function refreshSoon() {
  if (!queueTimer)
    queueTimer = setTimeout(() => {
      queueTimer = null;
      void refresh();
    }, 60);
}

function showMenu(button, entries) {
  const menu = $("#menu");
  menu.replaceChildren();
  for (const [id, label, fn, destructive] of entries) {
    const b = document.createElement("button");
    b.setAttribute("role", "menuitem");
    b.innerHTML = icon(id, 15);
    b.append(label);
    b.classList.toggle("danger", Boolean(destructive));
    b.onclick = () => {
      menu.hidden = true;
      fn();
    };
    menu.append(b);
  }
  menu.hidden = false;
  const r = button.getBoundingClientRect();
  menu.style.left = Math.max(7, r.right - menu.offsetWidth) + "px";
  menu.style.top =
    Math.max(
      7,
      r.bottom + menu.offsetHeight + 6 > innerHeight
        ? r.top - menu.offsetHeight - 3
        : r.bottom + 4,
    ) + "px";
  menu.firstElementChild.focus();
}
document.addEventListener("pointerdown", (e) => {
  if (!e.target.closest("#menu")) $("#menu").hidden = true;
});
window.addEventListener("blur", () => ($("#menu").hidden = true));
$("#library").onscroll = () => ($("#menu").hidden = true);

function present(id) {
  const dialog = $(id);
  dialog.querySelector(".error").hidden = true;
  if (!dialog.open) dialog.showModal();
}
function confirmAction(title, text, label, action, id = "") {
  $("#confirm h2").textContent = title;
  $("#confirm p").textContent = text;
  $("#proceed").textContent = label;
  $("#proceed").onclick = async () => {
    try {
      await request(action, { id });
      $("#confirm").close();
    } catch (e) {
      report(e);
    }
  };
  present("#confirm");
}
function itemMenu(btn, job) {
  const done = job.status === "done",
    entries = [];
  if (done)
    entries.push(["external", "Open file", () => doAction("open", job.id)]);
  entries.push(
    ["file", "Download details", () => details(job)],
    ["folder", "Open folder", () => doAction("folder", job.id)],
    ["copy", "Copy source link", () => copy(job.url)],
  );
  if (busy(job)) {
    entries.push(["pause", "Pause download", () => doAction("pause", job.id)]);
    entries.push([
      "trash",
      "Cancel download",
      () =>
        confirmAction(
          "Cancel download?",
          "This stops the transfer and removes its partial data. Choose Pause to keep your progress instead.",
          "Stop and remove",
          "remove",
          job.id,
        ),
      true,
    ]);
  } else
    entries.push([
      "trash",
      "Remove from queue",
      () =>
        confirmAction(
          "Remove download?",
          done
            ? "The file will stay in its folder."
            : "Partial data will be removed. You can start again with the original link.",
          "Remove",
          "remove",
          job.id,
        ),
      true,
    ]);
  showMenu(btn, entries);
}
function details(job) {
  $("#details").dataset.id = job.id;
  $("#detailCopy").onclick = (e) => copy(job.url, e.currentTarget);
  $("#detailShow").onclick = () => doAction("folder", job.id);
  updateDetails(job);
  present("#details");
}
function updateDetails(job) {
  if (!job) return $("#details").close();
  $("#detailName").textContent = job.name;
  $("#detailStatus").textContent =
    job.status === "downloading"
      ? "Downloading · " + dataSize(job.speed) + "/s"
      : statuses[job.status] || job.status;
  $("#detailHost").textContent = new URL(job.url).hostname;
  $("#detailFolder").textContent = job.folder;
  $("#detailSize").textContent =
    dataSize(job.received) +
    (job.total != null ? " of " + dataSize(job.total) : "");
  $("#detailError").hidden = !job.error;
  $("#detailError").textContent = job.error || "";
  const parts = $("#parts");
  parts.replaceChildren();
  if (job.parts?.length > 1) {
    const title = document.createElement("small");
    title.textContent = job.parts.length + " file parts";
    parts.append(title);
    for (const [received, total] of job.parts) {
      const progress = document.createElement("progress");
      progress.max = total;
      progress.value = received;
      const line = document.createElement("div");
      line.append(progress, Math.floor((100 * received) / total) + "%");
      parts.append(line);
    }
  }
}
function row(job) {
  let n = rowNodes.get(job.id);
  // Avoid rebuilding completed history on each live transfer update.
  if (
    n &&
    !busy(job) &&
    n.classList.contains(job.status) &&
    n.dataset.name === job.name &&
    n.dataset.received === String(job.received) &&
    n.dataset.error === String(job.error)
  )
    return n;
  if (!n) {
    n = document.createElement("article");
    n.innerHTML =
      '<button class="file" title="Download details" aria-label="Download details"></button><div class="info"><div class="details"><button class="filename"></button><span class="percent"></span></div><div class="meter" role="progressbar" aria-label="Download progress"><div></div></div><div class="meta"></div></div><div class="controls"><button class="quick"></button><button class="reveal"></button><button class="more" aria-haspopup="menu"></button></div>';
    rowNodes.set(job.id, n);
  }
  const el = (s) => n.querySelector(s);
  n.className = "row " + job.status;
  n.dataset.name = job.name;
  n.dataset.received = String(job.received);
  n.dataset.error = String(job.error);
  const file = el(".file");
  file.onclick = el(".filename").onclick = () => details(job);
  if (file.dataset.name !== job.name) {
    const [type, tint] = fileType(job.name);
    file.innerHTML = icon(type);
    file.style.setProperty("--tint", tint);
    file.dataset.name = job.name;
    el(".filename").textContent = job.name;
    el(".filename").title = job.name;
  }
  const downloading = job.status === "downloading",
    done = job.status === "done",
    failed = job.status === "failed";
  const pct = job.total
    ? Math.min(100, (job.received / job.total) * 100)
    : null;
  const percent = el(".percent");
  percent.textContent =
    !done && !failed && pct != null ? `${Math.floor(pct)}%` : "";
  const meter = el(".meter");
  meter.hidden = done || failed || job.status === "queued";
  if (!meter.hidden) {
    if (pct != null) meter.setAttribute("aria-valuenow", Math.floor(pct));
    else meter.removeAttribute("aria-valuenow");
    meter.firstChild.style.width = (pct ?? (busy(job) ? 30 : 0)) + "%";
    meter.firstChild.classList.toggle("pulse", pct == null && busy(job));
  }
  const meta = el(".meta");
  meta.replaceChildren();
  const part = (text, cls = "", glyph = "") => {
    const span = document.createElement("span");
    span.className = cls;
    if (glyph) span.innerHTML = icon(glyph);
    span.append(text);
    meta.append(span);
  };
  const size =
    job.received && !done
      ? dataSize(job.received) + (job.total ? " / " + dataSize(job.total) : "")
      : dataSize(job.total);
  if (downloading) {
    part(size);
    part(job.speed ? dataSize(job.speed) + "/s" : "Starting…", "speed");
    if (job.speed && job.total)
      part(
        eta(Math.max(0, Math.ceil((job.total - job.received) / job.speed))),
        "eta",
      );
  } else {
    part(statuses[job.status] || job.status, "state", done ? "check" : "");
    if (failed) part(job.error || "Retry with a fresh link.");
    else if (job.status === "waiting") part(`Retry delay ${job.retry}s`);
    else if (job.total != null || job.received) part(size);
    if (done) part(new URL(job.url).hostname);
  }
  meta.title = failed
    ? job.error
    : downloading
      ? `${job.connections} connection(s)`
      : job.folder;
  const quick = el(".quick");
  const [glyph, label, command] = done
    ? ["external", "Open file", "open"]
    : failed
      ? ["retry", "Retry", "resume"]
      : busy(job)
        ? ["pause", "Pause", "pause"]
        : ["play", "Resume", "resume"];
  customize(quick, glyph, label);
  quick.disabled = job.status === "stopping";
  quick.onclick = () => doAction(command, job.id);
  customize(el(".reveal"), "folder", "Open folder");
  el(".reveal").onclick = () => doAction("folder", job.id);
  customize(el(".more"), "more", "Download options");
  el(".more").onclick = (e) => itemMenu(e.currentTarget, job);
  n.oncontextmenu = (e) => {
    e.preventDefault();
    itemMenu(el(".more"), job);
  };
  return n;
}
function render() {
  const { jobs, settings, reviews } = state;
  customize(
    $("#min"),
    "minus",
    settings.tray ? "Minimize to tray" : "Minimize",
  );
  customize(
    $("#close"),
    "close",
    settings.tray ? "Close to tray" : "Quit Bunni",
  );
  renderUpdate();
  if ($("#details").open)
    updateDetails(jobs.find((j) => j.id === $("#details").dataset.id));
  const q = $("#query").value.trim().toLowerCase();
  const paused = jobs.some((j) => j.status === "paused"),
    active = jobs.some(busy);
  const pause = $("#pause");
  pause.disabled = !active && !paused;
  customize(
    pause,
    active || !paused ? "pause" : "play",
    active || !paused ? "Pause all" : "Resume all",
  );
  pause.onclick = () => doAction(active ? "pauseAll" : "resumeAll");
  const warning = $("#warning");
  warning.hidden = !state.warning;
  warning.querySelector("span").textContent = state.warning || "";
  if (filter === "failed" && !jobs.some((j) => j.status === "failed"))
    filter = "all";
  for (const b of $$("nav button")) {
    const key = b.dataset.filter;
    const count = jobs.filter((j) => matches(j, key)).length;
    b.hidden = key === "failed" && !count;
    b.classList.toggle("selected", key === filter);
    b.setAttribute("aria-pressed", key === filter);
    b.querySelector("b").hidden = !count && key !== "all";
    b.querySelector("b").textContent = count;
  }
  const sortByStatus = localStorage.getItem("sort") === "status";
  const list = jobs
    .filter(
      (j) =>
        matches(j, filter) &&
        (!q ||
          j.name.toLowerCase().includes(q) ||
          new URL(j.url).hostname.includes(q)),
    )
    .reverse();
  if (sortByStatus) {
    const rank = (j) => (busy(j) ? 0 : j.status === "done" ? 2 : 1);
    list.sort((a, b) => rank(a) - rank(b));
  }
  const queue = $("#rows");
  const visible = new Set(list.map((j) => j.id));
  for (const [id, node] of rowNodes)
    if (!visible.has(id)) {
      node.remove();
      rowNodes.delete(id);
    }
  list.forEach((job, i) => {
    const node = row(job);
    if (node !== queue.children[i])
      queue.insertBefore(node, queue.children[i] || null);
  });
  $("#empty").hidden = jobs.length > 0 || !!q;
  $("#setup").hidden = state.connected;
  $("#noResults").hidden = !!list.length || !$("#empty").hidden;
  $("#noResults h2").textContent = q
    ? "No matching downloads"
    : "Nothing in this view";
  $("#browser").classList.toggle("linked", Boolean(state.connected));
  $("#browser").title = state.connected
    ? "An extension has linked to this app. Click for setup."
    : "Connect Chrome or Edge";
  $("#browser span").textContent = state.connected
    ? "Browser linked"
    : "Browser setup";
  $("#folder span:last-child").textContent =
    settings.folder.split(/[\\/]/).filter(Boolean).pop() || "Folder";
  $("#folder").title = settings.folder;
  $("#rate").textContent =
    dataSize(jobs.reduce((s, j) => s + j.speed, 0)) + "/s";
  setPath("#extFolder", state.extension);
  $("#linked").hidden = !state.connected;
  if (focusedReview && !reviews.some((r) => r.id === focusedReview.id)) {
    focusedReview = null;
    $("#new").close();
  }
  nextReview();
}
function nextReview() {
  if (!state || $("dialog[open]") || !state.reviews.length) return;
  showAdd("", state.reviews[0]);
}
function setPath(id, path) {
  const btn = $(id);
  btn.dataset.path = path;
  btn.title = path;
  btn.querySelector("b").textContent = path;
}
function animateStats() {
  if (!state || document.hidden) return;
  const value = state.jobs.reduce((s, j) => s + j.speed, 0);
  historyPoints.push(value);
  if (historyPoints.length > 36) historyPoints.shift();
  const max = Math.max(...historyPoints, 1);
  $("#graph").style.opacity = max === 1 ? "0" : "1";
  $("#graph").setAttribute(
    "d",
    "M0,19 " +
      historyPoints
        .map(
          (v, i) =>
            `L${72 - (historyPoints.length - 1 - i) * 2},${19 - (16 * v) / max}`,
        )
        .join(" "),
  );
}
setInterval(animateStats, 1000);

for (const [key, label] of Object.entries(filters)) {
  const b = document.createElement("button");
  b.dataset.filter = key;
  b.append(label, document.createElement("b"));
  b.onclick = () => {
    filter = key;
    render();
    $("#library").scrollTop = 0;
  };
  $("nav").append(b);
}
$("#listOptions").onclick = (e) => {
  const byStatus = localStorage.getItem("sort") === "status";
  const entries = [
    [
      "sliders",
      byStatus ? "Newest first" : "Active first",
      () => {
        localStorage.setItem("sort", byStatus ? "new" : "status");
        render();
      },
    ],
    ["folder", "Open downloads folder", () => doAction("folder")],
  ];
  if (state.jobs.some((j) => j.status === "done"))
    entries.push([
      "trash",
      "Clear completed",
      () =>
        confirmAction(
          "Clear completed?",
          "Completed files will stay in their folders.",
          "Clear",
          "clear",
        ),
    ]);
  showMenu(e.currentTarget, entries);
};
function search(show) {
  $("#searchBox").hidden = !show;
  $("h1").hidden = $("#search").hidden = show;
  if (show) $("#query").focus();
  else {
    $("#query").value = "";
    render();
  }
}
$("#search").onclick = () => search(true);
$("#stopSearch").onclick = () => search(false);
$("#query").oninput = render;
$("#reset").onclick = () => {
  filter = "all";
  search(false);
};
$("#warning button").onclick = () => doAction("dismiss");
$("#folder").onclick = () => doAction("folder");
$("#browser").onclick = $("#setup").onclick = () => present("#connect");
$("#manage").onclick = () => present("#connect");
$("#extFolder").onclick = () => doAction("extension");
async function copy(value, btn) {
  try {
    await navigator.clipboard.writeText(value);
    if (btn) {
      const old = btn.innerHTML;
      btn.textContent = "Copied";
      btn.disabled = true;
      setTimeout(() => {
        btn.innerHTML = old;
        btn.disabled = false;
      }, 1300);
    } else toast("Link copied");
  } catch {
    report("Couldn’t copy. Select the text and copy it manually.");
  }
}
$("#copyPath").onclick = (e) => copy(state.extension, e.currentTarget);
for (const b of $$("[data-copy]")) b.onclick = () => copy(b.dataset.copy, b);
for (const id of ["#dest", "#defaultDest"]) {
  $(id).onclick = async () => {
    try {
      const path = await invoke("choose_folder", {
        current: $(id).dataset.path,
      });
      if (path) setPath(id, path);
    } catch (e) {
      report(e);
    }
  };
}
for (const [id, count] of [
  ["#concurrent", 4],
  ["#connections", 32],
]) {
  for (let i = 1; i <= count; i++) $(id).add(new Option(i, i));
}
let startupEnabled;
$("#settings").onclick = async () => {
  const s = state.settings;
  setPath("#defaultDest", s.folder);
  $("#concurrent").value = s.concurrent;
  $("#connections").value = s.connections;
  $("#notify").checked = s.notify;
  $("#tray").checked = s.tray;
  $("#autoUpdate").checked = s.autoUpdate;
  $("#version").textContent = "Bunni " + state.version;
  startupEnabled = null;
  $("#startup").disabled = true;
  present("#prefs");
  try {
    startupEnabled = await invoke("windows_startup", { enabled: null });
    $("#startupRow").hidden = startupEnabled == null;
    $("#startup").checked = Boolean(startupEnabled);
    $("#startup").disabled = startupEnabled == null;
  } catch (error) {
    report(error);
  }
};
async function savePreferences(restart = false) {
  try {
    await request("settings", {
      settings: {
        folder: $("#defaultDest").dataset.path,
        concurrent: +$("#concurrent").value,
        connections: +$("#connections").value,
        notify: $("#notify").checked,
        tray: $("#tray").checked,
        autoUpdate: $("#autoUpdate").checked,
      },
    });
    const enabled = $("#startup").checked;
    if (startupEnabled != null && enabled !== startupEnabled) {
      startupEnabled = await invoke("windows_startup", { enabled });
    }
    $("#prefs").close();
    if (restart) await restartToUpdate(false);
    else toast("Preferences saved");
  } catch (err) {
    report(err);
  }
}
$("#prefsForm").onsubmit = (e) => {
  e.preventDefault();
  void savePreferences();
};

let snoozed = false,
  restarting = false,
  restartAt,
  updateTimer;
function resetCountdown() {
  restartAt = undefined;
}
for (const event of ["pointerdown", "keydown", "wheel", "dragover"])
  document.addEventListener(event, resetCountdown, { passive: true });

function renderUpdate() {
  const { phase, version, percent, message } = state.update;
  const ready = phase === "ready";
  const occupied = state.jobs.some(busy) || state.reviews.length > 0;
  const check = $("#checkUpdate");
  check.disabled =
    restarting ||
    ["checking", "downloading", "installing", "unsupported"].includes(phase) ||
    (ready && occupied);
  check.textContent = ready
    ? "Save & restart"
    : phase === "failed"
      ? "Retry"
      : "Check now";
  $("#autoUpdate").disabled = phase === "unsupported";
  const status = $("#updateStatus");
  status.dataset.phase = phase;
  const label = {
    idle: "Check for updates",
    checking: "Checking for updates…",
    current: "You’re up to date",
    downloading:
      percent == null
        ? "Downloading update…"
        : "Downloading update · " + percent + "%",
    ready: occupied
      ? "Update ready when downloads finish"
      : "Bunni " + version + " is ready",
    failed: message,
    installing: "Installing update…",
    unsupported: "Updates require the Windows installer",
  }[phase];
  if (status.textContent !== label) status.textContent = label;
  const banner = $("#updateBanner");
  banner.hidden = !ready || snoozed;
  if (banner.hidden) {
    clearInterval(updateTimer);
    updateTimer = undefined;
    resetCountdown();
    return;
  }
  const title = "Bunni " + version + " is ready";
  if ($("#updateTitle").textContent !== title)
    $("#updateTitle").textContent = title;
  $("#restart").disabled = occupied || restarting;
  $("#snooze").disabled = restarting;
  const hint = $("#restartHint");
  if (
    occupied ||
    restarting ||
    !state.settings.autoUpdate ||
    $("dialog[open]") ||
    !$("#menu").hidden
  ) {
    resetCountdown();
    hint.textContent = restarting
      ? "Starting installer…"
      : occupied
        ? "Waiting for downloads"
        : "Restart to update";
  } else {
    restartAt ??= Date.now() + 60_000;
    const seconds = Math.ceil((restartAt - Date.now()) / 1000);
    if (seconds <= 0) void restartToUpdate(true);
    else hint.textContent = "Restarting in " + seconds + "s";
  }
  updateTimer ??= setInterval(renderUpdate, 1000);
}
async function restartToUpdate(automatic) {
  if (restarting) return;
  restarting = true;
  renderUpdate();
  try {
    await invoke("install_update", { automatic });
  } catch (error) {
    restarting = false;
    resetCountdown();
    report(error);
    await refresh();
  }
}
$("#checkUpdate").onclick = async () => {
  if (state.update.phase === "ready") return savePreferences(true);
  $("#checkUpdate").disabled = true;
  try {
    await invoke("check_update");
  } catch (error) {
    report(error);
  } finally {
    await refresh();
  }
};
$("#snooze").onclick = () => {
  snoozed = true;
  renderUpdate();
  toast("Update postponed until next launch");
};
$("#restart").onclick = () => restartToUpdate(false);

const lines = () =>
  $("#links")
    .value.split(/\r?\n/)
    .map((x) => x.trim())
    .filter(Boolean);
function updateAdd() {
  const count = lines().length;
  $("#fileName").hidden = count > 1;
  $("#submitText").textContent = count > 1 ? `Download ${count}` : "Download";
}
function showAdd(value = "", review = null) {
  if (!state || $("dialog[open]")) return;
  focusedReview = review;
  const modal = $("#new");
  modal.classList.toggle("captured", !!review);
  $("#new h2").textContent = review ? "Review download" : "New download";
  $("#from").hidden = !review;
  $("#linkLabel").hidden = !!review;
  $("#links").readOnly = !!review;
  $("#links").value = review?.url || value;
  $("#name").value = review?.name || "";
  $("#optional").textContent = review ? "" : "Optional";
  if (review)
    $("#from").textContent =
      new URL(review.url).hostname +
      (review.size ? "  ·  " + dataSize(review.size) : "");
  $("#back").textContent = review?.browser ? "Use browser" : "Cancel";
  setPath("#dest", state.settings.folder);
  updateAdd();
  present("#new");
  $(review ? "#name" : "#links").focus();
}
$("#links").oninput = updateAdd;
$("#newForm").addEventListener("keydown", (e) => {
  if (
    e.key === "Enter" &&
    !e.isComposing &&
    (e.target === $("#name") ||
      (e.target === $("#links") && (e.ctrlKey || e.metaKey)))
  ) {
    e.preventDefault();
    $("#new button[value=start]").click();
  }
});
$("#add").onclick = () => showAdd();
$("#newForm").onsubmit = async (e) => {
  e.preventDefault();
  const urls = lines();
  if (
    !urls.length ||
    urls.length > 100 ||
    urls.some((raw) => {
      try {
        const u = new URL(raw);
        return !/^https?:$/.test(u.protocol) || !!u.username || !!u.password;
      } catch {
        return true;
      }
    })
  )
    return report("Add up to 100 HTTP or HTTPS links, one per line.");
  const button = e.submitter;
  if (button?.disabled) return;
  const id = focusedReview?.id;
  const paused = button?.value === "later";
  const buttons = $$("#new .end button");
  buttons.forEach((b) => (b.disabled = true));
  try {
    filter = "all";
    $("#query").value = "";
    await request(id ? "accept" : "add", {
      id: id || "",
      urls,
      folder: $("#dest").dataset.path,
      name: $("#name").value.trim() || null,
      paused,
    });
    if (!id) $("#new").close();
    search(false);
    $("#library").scrollTop = 0;
  } catch (err) {
    report(err);
  } finally {
    buttons.forEach((b) => (b.disabled = false));
  }
};
async function dismiss(modal) {
  if (modal.id === "new" && focusedReview) {
    try {
      await request("decline", { id: focusedReview.id });
    } catch (err) {
      report(err);
    }
  } else modal.close();
}
for (const modal of $$("dialog")) {
  modal.addEventListener("cancel", (e) => {
    e.preventDefault();
    void dismiss(modal);
  });
  modal.addEventListener("close", () => setTimeout(nextReview, 0));
}
for (const b of $$("[data-dismiss]"))
  b.onclick = () => dismiss(b.closest("dialog"));
async function mini() {
  try {
    if (await win.isMaximized()) await win.unmaximize();
    if (savedSize) {
      await win.setSize(savedSize);
      savedSize = null;
      customize($("#mini"), "mini", "Compact window (Ctrl+M)");
    } else {
      const original = await win.innerSize();
      const scale = await win.scaleFactor();
      await win.setSize(new dpi.LogicalSize(440, 400));
      savedSize = new dpi.LogicalSize(
        original.width / scale,
        original.height / scale,
      );
      customize($("#mini"), "external", "Restore window (Ctrl+M)");
    }
  } catch (e) {
    report(e);
  }
}
$("#mini").onclick = mini;
$("#min").onclick = () => (state?.settings.tray ? win.close() : win.minimize());
$("#max").onclick = () => win.toggleMaximize();
$("#close").onclick = () => win.close();
document.addEventListener("keydown", (e) => {
  if (e.key === "Escape" && !$("#menu").hidden) {
    $("#menu").hidden = true;
    e.preventDefault();
    return;
  }
  if ($("dialog[open]")) return;
  if (e.key === "Escape") search(false);
  if (e.ctrlKey || e.metaKey) {
    const command = {
      n: () => showAdd(),
      f: () => search(true),
      m: mini,
      ",": () => $("#settings").click(),
    }[e.key.toLowerCase()];
    if (command) {
      e.preventDefault();
      void command();
    }
  }
});
document.addEventListener("paste", (e) => {
  if ($("dialog[open]") || e.target.matches("input,textarea")) return;
  const text = e.clipboardData.getData("text/plain").trim();
  if (text) {
    e.preventDefault();
    showAdd(text);
  }
});
window.addEventListener("dragover", (e) => {
  e.preventDefault();
  if (!$("dialog[open]")) $("#drop").hidden = false;
});
window.addEventListener("dragleave", (e) => {
  if (!e.relatedTarget) $("#drop").hidden = true;
});
window.addEventListener("drop", (e) => {
  e.preventDefault();
  $("#drop").hidden = true;
  const text = (
    e.dataTransfer.getData("text/uri-list") ||
    e.dataTransfer.getData("text/plain")
  ).trim();
  if (text) showAdd(text);
});
events.listen("change", refreshSoon).then(refresh).catch(report);
window.addEventListener("focus", refreshSoon);
