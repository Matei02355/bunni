const el = (id) => document.getElementById(id);
function report(text, state) {
  el("status").className = state;
  el("status").textContent = text;
}
async function request(action) {
  const result = await chrome.runtime
    .sendMessage({ action, url: el("url").value.trim() })
    .catch(() => "offline");
  if (result === "installed" || result === "ready")
    report("Desktop app ready", "good");
  else if (result === "pending")
    report("Review the download in Bunni.", "good");
  else if (result === "invalid")
    report("Use a complete HTTP or HTTPS link.", "error");
  else report("Install or reopen Bunni for Windows.", "error");
}
async function init() {
  const settings = await chrome.storage.local.get({
    enabled: true,
    review: true,
  });
  for (const id of ["enabled", "review"]) {
    el(id).checked = settings[id];
    el(id).onchange = () => {
      el("review").disabled = !el("enabled").checked;
      void chrome.storage.local.set({ [id]: el(id).checked });
    };
  }
  el("review").disabled = !settings.enabled;
  el("open").onclick = () => request("open");
  el("tab").onclick = async () => {
    const [tab] = await chrome.tabs.query({
      active: true,
      currentWindow: true,
    });
    if (tab?.incognito || !/^https?:/.test(tab?.url))
      return report("Choose a regular web tab.", "error");
    el("url").value = tab.url;
  };
  document.querySelector("form").onsubmit = (event) => {
    event.preventDefault();
    void request("send");
  };
  await request("ping");
}
void init();
