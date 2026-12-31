//! Synchronous desktop state machine. The WebView owns browser objects and
//! forwards events. Rust owns the queue projection, actions and update policy.
use serde::Deserialize;
use serde_json::{Value as V, json};
use std::collections::{HashMap, VecDeque};
mod view;
use view::*;

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Settings {
    folder: String,
    concurrent: u32,
    connections: u32,
    notify: bool,
    tray: bool,
    auto_update: bool,
}
#[derive(Clone, Default, Deserialize, PartialEq)]
#[serde(default)]
struct Job {
    id: String,
    name: String,
    url: String,
    folder: String,
    status: String,
    received: u64,
    total: Option<u64>,
    speed: u64,
    connections: u32,
    error: Option<String>,
    parts: Vec<[u64; 2]>,
    retry: Option<u64>,
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct Review {
    id: String,
    url: String,
    name: String,
    size: Option<u64>,
    browser: bool,
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct Snapshot {
    settings: Settings,
    jobs: Vec<Job>,
    reviews: Vec<Review>,
    connected: bool,
    warning: Option<String>,
    extension: String,
    version: String,
    update: V,
}
#[derive(Default)]
pub struct App {
    visible: HashMap<String, Job>,
    data: Snapshot,
    filter: String,
    query: String,
    sort: bool,
    review: Option<String>,
    details: String,
    menu: String,
    pending: Option<(String, String)>,
    snoozed: bool,
    restarting: bool,
    deadline: Option<u64>,
    history: VecDeque<u64>,
    startup: Option<bool>,
    saving: bool,
    submitting: bool,
}
#[derive(Default)]
struct Dom(Vec<V>);
impl Dom {
    fn push(&mut self, v: V) {
        self.0.push(v)
    }
    fn set(&mut self, selector: &str, prop: &str, value: impl serde::Serialize) {
        self.push(json!(["set", selector, prop, value]))
    }
    fn text(&mut self, s: &str, t: impl serde::Serialize) {
        self.set(s, "textContent", t)
    }
    fn hide(&mut self, s: &str, b: bool) {
        self.set(s, "hidden", b)
    }
    fn html(&mut self, s: &str, h: String) {
        self.set(s, "innerHTML", h)
    }
    fn path(&mut self, s: &str, path: &str) {
        self.set(s, "title", path);
        self.text(&format!("{s} b"), path)
    }
    fn open(&mut self, s: &str) {
        self.push(json!(["open", s]))
    }
    fn close(&mut self, s: &str) {
        self.push(json!(["close", s]))
    }
    fn action(&mut self, name: &str, id: &str) {
        self.push(json!(["invoke","action",{"request":{"action":name,"id":id}}]))
    }
    fn icon(&mut self, s: &str, glyph: &str, label: &str) {
        self.html(s, icon(glyph));
        self.set(s, "title", label);
        self.set(s, "ariaLabel", label)
    }
}
fn string<'a>(v: &'a V, key: &str) -> &'a str {
    v[key].as_str().unwrap_or_default()
}
fn flag(v: &V, key: &str) -> bool {
    v[key] == true
}

impl App {
    fn job(&self, id: &str) -> Option<&Job> {
        self.data.jobs.iter().find(|j| j.id == id)
    }
    fn add(&self, d: &mut Dom, review: Option<&Review>, text: &str) {
        let captured = review.is_some();
        d.push(json!(["class", "#new", "captured", captured]));
        d.text(
            "#new h2",
            if captured {
                "Review download"
            } else {
                "New download"
            },
        );
        d.hide("#from", !captured);
        d.hide("#linkLabel", captured);
        d.set("#links", "readOnly", captured);
        let raw = review.map_or(text, |r| &r.url);
        d.set("#links", "value", raw);
        d.set("#name", "value", review.map_or("", |r| r.name.as_str()));
        d.text("#optional", if captured { "" } else { "Optional" });
        if let Some(r) = review {
            d.text(
                "#from",
                format!(
                    "{}{}",
                    host(&r.url),
                    r.size
                        .map(|n| format!("  ·  {}", size(n)))
                        .unwrap_or_default()
                ),
            )
        }
        d.text(
            "#back",
            if review.is_some_and(|r| r.browser) {
                "Use browser"
            } else {
                "Cancel"
            },
        );
        d.path("#dest", &self.data.settings.folder);
        batch(d, raw);
        d.open("#new");
        d.push(json!(["focus", if captured { "#name" } else { "#links" }]));
    }
    fn settings(&mut self, d: &mut Dom) {
        let s = &self.data.settings;
        d.path("#defaultDest", &s.folder);
        for (id, n) in [
            ("#connections", s.connections),
            ("#concurrent", s.concurrent),
        ] {
            d.set(id, "value", n)
        }
        for (id, b) in [
            ("#notify", s.notify),
            ("#tray", s.tray),
            ("#autoUpdate", s.auto_update),
        ] {
            d.set(id, "checked", b)
        }
        d.text("#version", format!("Bunni {}", self.data.version));
        self.startup = None;
        d.set("#startup", "disabled", true);
        d.open("#prefs");
        d.push(json!(["invoke","windows_startup",{"enabled":null},"startupResult"]));
    }
    fn restart(&mut self, d: &mut Dom, auto: bool) {
        if !self.restarting && !self.occupied() && self.data.update["phase"] == "ready" {
            self.restarting = true;
            self.deadline = None;
            d.push(json!(["invoke","install_update",{"automatic":auto},"installed"]));
        }
    }
    fn occupied(&self) -> bool {
        self.data.jobs.iter().any(Job::busy) || !self.data.reviews.is_empty()
    }
    fn update(&mut self, d: &mut Dom, e: &V) {
        let u = &self.data.update;
        let phase = string(u, "phase");
        let ready = phase == "ready";
        let occupied = self.occupied();
        let title = format!("Bunni {} is ready", string(u, "version"));
        let label = match phase {
            "checking" => "Checking for updates…".into(),
            "current" => "You’re up to date".into(),
            "downloading" => u["percent"]
                .as_u64()
                .map(|p| format!("Downloading update · {p}%"))
                .unwrap_or("Downloading update…".into()),
            "ready" if occupied => "Update ready when downloads finish".into(),
            "ready" => title.clone(),
            "failed" => string(u, "message").into(),
            "installing" => "Installing update…".into(),
            "unsupported" => "Updates require the Windows installer".into(),
            _ => String::from("Check for updates"),
        };
        d.text("#updateStatus", label);
        d.push(json!(["attr", "#updateStatus", "data-phase", phase]));
        d.text(
            "#checkUpdate",
            match phase {
                "ready" => "Save & restart",
                "failed" => "Retry",
                _ => "Check now",
            },
        );
        d.set(
            "#checkUpdate",
            "disabled",
            self.restarting
                || matches!(
                    phase,
                    "checking" | "downloading" | "installing" | "unsupported"
                )
                || ready && occupied,
        );
        d.set("#autoUpdate", "disabled", phase == "unsupported");
        d.hide("#updateBanner", !ready || self.snoozed);
        if !ready || self.snoozed {
            self.deadline = None;
            return;
        }
        d.text("#updateTitle", title);
        d.set("#restart", "disabled", occupied || self.restarting);
        d.set("#snooze", "disabled", self.restarting);
        if occupied || self.restarting || !self.data.settings.auto_update || flag(e, "blocked") {
            self.deadline = None;
            d.text(
                "#restartHint",
                if self.restarting {
                    "Starting installer…"
                } else if occupied {
                    "Waiting for downloads"
                } else {
                    "Restart to update"
                },
            );
        } else {
            let now = e["now"].as_u64().unwrap_or_default();
            let remaining = self.deadline.get_or_insert(now + 60000).saturating_sub(now);
            if remaining == 0 {
                self.restart(d, true)
            } else {
                d.text(
                    "#restartHint",
                    format!("Restarting in {}s", remaining.div_ceil(1000)),
                )
            }
        }
    }
    fn search(&mut self, d: &mut Dom, show: bool) {
        d.hide("#searchBox", !show);
        d.hide("h1", show);
        d.hide("#search", show);
        if show {
            d.push(json!(["focus", "#query"]))
        } else {
            self.query.clear();
            d.set("#query", "value", "");
            self.queue(d)
        }
    }
    fn confirm(&mut self, d: &mut Dom, clear: bool) {
        let (title, body, button) = if clear {
            (
                "Clear completed?",
                "Completed files will stay in their folders.",
                "Clear",
            )
        } else if let Some(job) = self.job(&self.menu) {
            if job.busy() {
                (
                    "Cancel download?",
                    "This stops the transfer and removes its partial data. Choose Pause to keep your progress instead.",
                    "Stop and remove",
                )
            } else {
                (
                    "Remove download?",
                    if job.status == "done" {
                        "The file will stay in its folder."
                    } else {
                        "Partial data will be removed. You can start again with the original link."
                    },
                    "Remove",
                )
            }
        } else {
            return;
        };
        self.pending = Some(if clear {
            ("clear".into(), String::new())
        } else {
            ("remove".into(), self.menu.clone())
        });
        d.text("#confirm h2", title);
        d.text("#confirm p", body);
        d.text("#proceed", button);
        d.open("#confirm")
    }
    // Each request returns an ordered list of DOM mutations and asynchronous calls.
    pub fn dispatch(&mut self, mut e: V) -> Vec<V> {
        let mut d = Dom::default();
        let kind = string(&e, "kind").to_owned();
        let id = string(&e, "id").to_owned();
        let value = string(&e, "value");
        match kind.as_str() {
            "init" => {
                self.filter = "all".into();
                self.sort = flag(&e, "sort");
                for (id, n) in [("#connections", 32), ("#concurrent", 4)] {
                    d.html(
                        id,
                        (1..=n).map(|i| format!("<option>{i}</option>")).collect(),
                    )
                }
            }
            "snapshot" => {
                let Ok(data) = serde_json::from_value::<Snapshot>(e["data"].take()) else {
                    return vec![json!(["error", "Invalid queue snapshot"])];
                };
                self.data = data;
                self.queue(&mut d);
                self.update(&mut d, &e);
                if e["dialog"] == "details" {
                    self.show_details(&mut d)
                }
                if let Some(review) = &self.review
                    && !self.data.reviews.iter().any(|r| r.id == *review)
                {
                    self.review = None;
                    d.close("#new")
                }
                if e["dialog"] == "" {
                    self.next(&mut d)
                }
            }
            "next" => {
                if e["dialog"] == "" {
                    self.next(&mut d)
                }
            }
            "activity" => self.deadline = None,
            "tick" => {
                if self.data.update["phase"] == "ready" {
                    self.update(&mut d, &e)
                }
                if !flag(&e, "hidden") {
                    self.graph(&mut d)
                }
            }
            "filter" => {
                self.filter = id;
                self.queue(&mut d);
                d.set("#library", "scrollTop", 0)
            }
            "sort" => {
                self.sort = !self.sort;
                d.push(json!(["sort", self.sort]));
                self.queue(&mut d)
            }
            "query" => {
                self.query = value.trim().to_lowercase();
                self.queue(&mut d)
            }
            "search" | "stopSearch" | "reset" => {
                if kind == "reset" {
                    self.filter = "all".into()
                }
                self.search(&mut d, kind == "search")
            }
            "pause" => d.action(
                if self.data.jobs.iter().any(Job::busy) {
                    "pauseAll"
                } else {
                    "resumeAll"
                },
                "",
            ),
            "quick" => {
                if let Some(j) = self.job(&id) {
                    d.action(j.quick().2, &id)
                }
            }
            "folder" | "open" | "dismiss" => d.action(&kind, &id),
            "extFolder" => d.action("extension", ""),
            "browser" | "manage" | "setup" => d.open("#connect"),
            "copyPath" => d.push(json!(["copy", self.data.extension])),
            "detailCopy" | "copy" => {
                if let Some(j) = self.job(if kind == "copy" { &id } else { &self.details }) {
                    d.push(json!(["copy", j.url]))
                }
            }
            "detailShow" => d.action("folder", &self.details),
            "details" => {
                self.details = id;
                if self.job(&self.details).is_some() {
                    self.show_details(&mut d);
                    d.open("#details")
                }
            }
            "more" | "listOptions" => {
                self.menu = id;
                self.show_menu(&mut d, kind == "listOptions")
            }
            "clear" | "remove" => self.confirm(&mut d, kind == "clear"),
            "proceed" => {
                if let Some((name, id)) = &self.pending {
                    d.push(
                        json!(["invoke","action",{"request":{"action":name,"id":id}},"confirmed"]),
                    )
                }
            }
            "confirmed" => {
                self.pending = None;
                d.close("#confirm")
            }
            "settings" => self.settings(&mut d),
            "startupResult" => {
                self.startup = e["result"].as_bool();
                d.hide("#startupRow", self.startup.is_none());
                d.set("#startup", "checked", self.startup.unwrap_or(false));
                d.set("#startup", "disabled", self.startup.is_none())
            }
            "save" | "checkUpdate" => {
                if kind == "checkUpdate" && self.data.update["phase"] != "ready" {
                    d.set("#checkUpdate", "disabled", true);
                    d.push(json!(["invoke", "check_update", {}]))
                } else if !self.saving {
                    self.saving = true;
                    d.push(json!(["invoke","action",{"request":{"action":"settings","settings":e["settings"]}},"saved",{"restart":kind=="checkUpdate","enabled":e["enabled"]}]))
                }
            }
            "saved" | "startupSaved" => {
                if kind == "saved" && self.startup.is_some_and(|b| b != flag(&e, "enabled")) {
                    d.push(json!(["invoke","windows_startup",{"enabled":e["enabled"]},"startupSaved",{"restart":e["restart"]}]))
                } else {
                    self.saving = false;
                    d.close("#prefs");
                    if flag(&e, "restart") {
                        self.restart(&mut d, false)
                    } else {
                        d.push(json!(["toast", "Preferences saved"]))
                    }
                }
            }
            "restart" => self.restart(&mut d, false),
            "snooze" => {
                self.snoozed = true;
                self.update(&mut d, &e);
                d.push(json!(["toast", "Update postponed until next launch"]))
            }
            "add" => {
                if e["dialog"] == "" {
                    self.add(&mut d, None, value)
                }
            }
            "links" => batch(&mut d, value),
            "newForm" if !self.submitting => {
                let urls = lines(value);
                if urls.is_empty() || urls.len() > 100 || flag(&e, "invalid") {
                    d.push(json!([
                        "error",
                        "Add up to 100 HTTP or HTTPS links, one per line."
                    ]))
                } else {
                    self.submitting = true;
                    let name = string(&e, "name").trim();
                    d.push(json!(["lock", true]));
                    d.push(json!(["invoke","action",{"request":{"action":if self.review.is_some(){"accept"}else{"add"},"id":self.review.as_deref().unwrap_or(""),"name":(!name.is_empty()&&urls.len()==1).then_some(name),"urls":urls,"paused":e["paused"],"folder":e["folder"]}},"added"]));
                }
            }
            "added" => {
                self.submitting = false;
                d.push(json!(["lock", false]));
                self.filter = "all".into();
                self.search(&mut d, false);
                d.set("#library", "scrollTop", 0);
                if self.review.is_none() {
                    d.close("#new")
                }
            }
            "cancel" => {
                if id == "new" && self.review.is_some() {
                    d.action("decline", self.review.as_ref().unwrap())
                } else if matches!(
                    id.as_str(),
                    "new" | "connect" | "prefs" | "details" | "confirm"
                ) {
                    d.close(&format!("#{id}"))
                }
            }
            "failed" => {
                match id.as_str() {
                    "saved" | "startupSaved" => self.saving = false,
                    "installed" => {
                        self.restarting = false;
                        self.deadline = None
                    }
                    "added" => {
                        self.submitting = false;
                        d.push(json!(["lock", false]))
                    }
                    _ => {}
                }
                d.push(json!(["error", value]))
            }
            "min" => d.push(json!([
                "window",
                if self.data.settings.tray {
                    "close"
                } else {
                    "minimize"
                }
            ])),
            "max" => d.push(json!(["window", "toggleMaximize"])),
            "close" => d.push(json!(["window", "close"])),
            _ => {}
        }
        d.0
    }
    fn next(&mut self, d: &mut Dom) {
        if let Some(r) = self.data.reviews.first() {
            self.review = Some(r.id.clone());
            self.add(d, Some(r), "")
        }
    }
}
fn lines(value: &str) -> Vec<&str> {
    value
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect()
}
fn batch(d: &mut Dom, value: &str) {
    let n = lines(value).len();
    d.hide("#fileName", n > 1);
    d.text(
        "#submitText",
        if n > 1 {
            format!("Download {n}")
        } else {
            "Download".into()
        },
    )
}

#[cfg(target_arch = "wasm32")]
mod wasm {
    use super::*;
    use std::cell::RefCell;
    thread_local! {
        static APP: RefCell<App> = RefCell::new(App::default());
        static BUFFER: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    }
    // The browser copies a complete UTF-8 event into this buffer synchronously.
    // The result is borrowed only until the next event, with no raw pointer reads in Rust.
    #[unsafe(no_mangle)]
    pub extern "C" fn reserve(n: usize) -> *mut u8 {
        BUFFER.with_borrow_mut(|b| {
            b.resize(n, 0);
            b.as_mut_ptr()
        })
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn dispatch() -> usize {
        BUFFER.with_borrow_mut(|b| {
            let event: V = serde_json::from_slice(b).unwrap_or_default();
            b.clear();
            APP.with_borrow_mut(|a| serde_json::to_writer(&mut *b, &a.dispatch(event)).unwrap());
            b.len()
        })
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn result() -> *const u8 {
        BUFFER.with_borrow(|b| b.as_ptr())
    }
}

#[cfg(test)]
mod tests;
