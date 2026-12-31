"use strict";
const $ = (s) => document.querySelector(s);
const $$ = (s) => [...document.querySelectorAll(s)];
const {
  core: { invoke },
  event: events,
  window: windows,
  dpi,
} = window.__TAURI__;
const win = windows.getCurrentWindow();
const encoder = new TextEncoder(),
  decoder = new TextDecoder();
const wasm = new WebAssembly.Instance(
  new WebAssembly.Module(
    Uint8Array.from(atob(window.bunniWasm), (c) => c.charCodeAt(0)),
  ),
).exports;
delete window.bunniWasm;
const rowNodes = new Map();
let latest = 0,
  queueTimer,
  toasting,
  savedSize;
const icon = (id) =>
  '<svg width="17" height="17" aria-hidden="true"><use href="#i-' +
  id +
  '"/></svg>';
for (const n of $$("[data-icon]")) {
  n.innerHTML = icon(n.dataset.icon);
  if (n.title) n.setAttribute("aria-label", n.title);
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
async function refresh() {
  const ticket = ++latest;
  try {
    const next = await invoke("snapshot");
    if (ticket !== latest) return;
    send("snapshot", { data: next });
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
async function mini() {
  try {
    if (await win.isMaximized()) await win.unmaximize();
    if (savedSize) {
      await win.setSize(savedSize);
      savedSize = null;
      $("#mini").innerHTML = icon("mini");
      $("#mini").title = "Compact window (Ctrl+M)";
    } else {
      const original = await win.innerSize();
      const scale = await win.scaleFactor();
      await win.setSize(new dpi.LogicalSize(440, 400));
      savedSize = new dpi.LogicalSize(
        original.width / scale,
        original.height / scale,
      );
      $("#mini").innerHTML = icon("external");
      $("#mini").title = "Restore window (Ctrl+M)";
    }
  } catch (e) {
    report(e);
  }
}
function rows(list) {
  const box = $("#rows"),
    visible = new Set(list.map((x) => x[0]));
  for (const [id, n] of rowNodes)
    if (!visible.has(id)) {
      n.remove();
      rowNodes.delete(id);
    }
  list.forEach(([id, status, html], i) => {
    let n = rowNodes.get(id);
    if (!n) {
      n = document.createElement("article");
      n.dataset.job = id;
      rowNodes.set(id, n);
    }
    n.className = "row " + status;
    if (html != null && n.lastMarkup !== html) {
      const focus = n.contains(document.activeElement)
        ? document.activeElement.dataset.act
        : null;
      n.innerHTML = html;
      n.lastMarkup = html;
      if (focus)
        n.querySelector('[data-act="' + focus + '"]')?.focus({
          preventScroll: true,
        });
    }
    if (n !== box.children[i]) box.insertBefore(n, box.children[i] || null);
  });
}
async function call(cmd, args, then, extra) {
  try {
    const result = await invoke(cmd, args);
    if (then) send(then, { result, ...extra });
  } catch (err) {
    send("failed", { id: then, value: err?.message || String(err) });
  }
  if (cmd !== "windows_startup" || then === "startupSaved") await refresh();
}
function send(kind, fields = {}, anchor) {
  const dialog = $("dialog[open]")?.id || "";
  const bytes = encoder.encode(
    JSON.stringify({
      kind,
      dialog,
      blocked: !!dialog || !$("#menu").hidden,
      now: Date.now(),
      ...fields,
    }),
  );
  const ptr = wasm.reserve(bytes.length);
  new Uint8Array(wasm.memory.buffer, ptr, bytes.length).set(bytes);
  const len = wasm.dispatch();
  const ops = JSON.parse(
    decoder.decode(new Uint8Array(wasm.memory.buffer, wasm.result(), len)),
  );
  for (const [op, a, b, c, x] of ops) {
    switch (op) {
      case "set": {
        const node = $(a);
        if (b === "innerHTML") {
          if (node.lastMarkup !== c) {
            node.innerHTML = c;
            node.lastMarkup = c;
          }
        } else if (node[b] !== c) node[b] = c;
        break;
      }
      case "attr":
        $(a).setAttribute(b, c);
        break;
      case "class":
        $(a).classList.toggle(b, c);
        break;
      case "open":
        $(a).querySelector(".error").hidden = true;
        if (!$(a).open) $(a).showModal();
        break;
      case "close":
        $(a).close();
        break;
      case "focus":
        $(a).focus();
        break;
      case "rows":
        rows(a);
        break;
      case "window":
        Promise.resolve(win[a]()).catch(report);
        break;
      case "copy":
        copy(a, anchor);
        break;
      case "toast":
        toast(a);
        break;
      case "error":
        report(a);
        break;
      case "sort":
        localStorage.setItem("sort", a ? "status" : "new");
        break;
      case "lock":
        for (const btn of $$("#new .end button")) btn.disabled = a;
        break;
      case "invoke":
        void call(a, b, c, x);
        break;
      case "menu": {
        const m = $("#menu"),
          r = anchor.getBoundingClientRect();
        m.innerHTML = a;
        m.dataset.job = b;
        m.hidden = false;
        m.style.left = Math.max(7, r.right - m.offsetWidth) + "px";
        m.style.top =
          Math.max(
            7,
            r.bottom + m.offsetHeight + 6 > innerHeight
              ? r.top - m.offsetHeight - 3
              : r.bottom + 4,
          ) + "px";
        m.firstElementChild.focus();
        break;
      }
    }
  }
}
function prefs(kind) {
  send(kind, {
    enabled: $("#startup").checked,
    settings: {
      folder: $("#defaultDest").title,
      concurrent: +$("#concurrent").value,
      connections: +$("#connections").value,
      notify: $("#notify").checked,
      tray: $("#tray").checked,
      autoUpdate: $("#autoUpdate").checked,
    },
  });
}
document.addEventListener("click", async (e) => {
  const b = e.target.closest("button");
  if (!b || (b.form && b.type === "submit")) return;
  const id = b.closest("[data-job]")?.dataset.job || "";
  if (b.closest("#menu")) $("#menu").hidden = true;
  if (b.hasAttribute("data-dismiss"))
    return send("cancel", { id: b.closest("dialog").id });
  if (b.dataset.copy) return copy(b.dataset.copy, b);
  if (b.dataset.filter) return send("filter", { id: b.dataset.filter });
  if (b.id === "mini") return mini();
  if (b.id === "checkUpdate") return prefs("checkUpdate");
  if (["dest", "defaultDest"].includes(b.id)) {
    try {
      const p = await invoke("choose_folder", { current: b.title });
      if (p) {
        b.title = p;
        b.querySelector("b").textContent = p;
      }
    } catch (err) {
      report(err);
    }
    return;
  }
  send(b.dataset.act || b.id, { id }, b.closest("#menu") ? undefined : b);
});
$("#rows").oncontextmenu = (e) => {
  const n = e.target.closest("article");
  if (n) {
    e.preventDefault();
    send("more", { id: n.dataset.job }, n.querySelector(".more"));
  }
};
$("#prefsForm").onsubmit = (e) => {
  e.preventDefault();
  prefs("save");
};
$("#newForm").onsubmit = (e) => {
  e.preventDefault();
  const value = $("#links").value;
  const invalid = value.split(/\r?\n/).some((raw) => {
    if (!raw.trim()) return false;
    try {
      const u = new URL(raw);
      return !/^https?:$/.test(u.protocol) || !!u.username || !!u.password;
    } catch {
      return true;
    }
  });
  send("newForm", {
    value,
    invalid,
    folder: $("#dest").title,
    name: $("#name").value,
    paused: e.submitter?.value === "later",
  });
};
for (const id of ["query", "links"])
  $("#" + id).oninput = (e) => send(id, { value: e.target.value });
for (const n of $$("dialog")) {
  n.oncancel = (e) => {
    e.preventDefault();
    send("cancel", { id: n.id });
  };
  n.onclose = () => setTimeout(() => send("next"), 0);
}
for (const event of ["pointerdown", "keydown", "wheel", "dragover"])
  document.addEventListener(event, () => send("activity"), { passive: true });
document.addEventListener("pointerdown", (e) => {
  if (!e.target.closest("#menu")) $("#menu").hidden = true;
});
window.addEventListener("blur", () => ($("#menu").hidden = true));
$("#library").onscroll = () => ($("#menu").hidden = true);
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
document.addEventListener("keydown", (e) => {
  if (e.key === "Escape" && !$("#menu").hidden) {
    $("#menu").hidden = true;
    e.preventDefault();
    return;
  }
  if ($("dialog[open]")) return;
  if (e.key === "Escape") send("stopSearch");
  if (e.ctrlKey || e.metaKey) {
    const command = {
      n: () => send("add"),
      f: () => send("search"),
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
    send("add", { value: text });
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
  if (text) send("add", { value: text });
});
send("init", { sort: localStorage.getItem("sort") === "status" });
setInterval(() => send("tick", { hidden: document.hidden }), 1000);
events.listen("change", refreshSoon).then(refresh).catch(report);
window.addEventListener("focus", refreshSoon);
