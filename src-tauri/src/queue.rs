use crate::{
    files,
    transfer::{self, MAX_CONNECTIONS, Progress, Task},
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_notification::NotificationExt;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub folder: PathBuf,
    pub concurrent: usize,
    pub connections: usize,
    pub notify: bool,
    pub tray: bool,
    #[serde(default = "updates_enabled")]
    pub auto_update: bool,
}

// Existing 2.0 queues predate this preference.
fn updates_enabled() -> bool {
    true
}

impl Settings {
    fn validate(&self) -> Result<()> {
        ensure!(
            (1..=4).contains(&self.concurrent)
                && (1..=MAX_CONNECTIONS).contains(&self.connections),
            "Choose 1–4 downloads and 1–{} connections.",
            MAX_CONNECTIONS
        );
        check_folder(&self.folder)
    }
}
fn check_folder(path: &Path) -> Result<()> {
    ensure!(path.is_absolute(), "Choose a download folder.");
    fs::create_dir_all(path).context("Cannot create the download folder.")?;
    tempfile::NamedTempFile::new_in(path).context("Choose a writable folder.")?;
    Ok(())
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Status {
    Queued,
    Connecting,
    Downloading,
    Waiting,
    Stopping,
    Paused,
    Failed,
    Done,
}

impl Status {
    fn busy(self) -> bool {
        matches!(
            self,
            Self::Connecting | Self::Downloading | Self::Waiting | Self::Stopping
        )
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Job {
    id: String,
    url: String,
    name: String,
    folder: PathBuf,
    status: Status,
    custom: bool,
    expected: Option<u64>,
    total: Option<u64>,
    received: u64,
    error: Option<String>,
    accepted: bool,
    #[serde(default)]
    browser: bool,
    #[serde(default)]
    speed: u64,
    #[serde(default)]
    connections: usize,
    #[serde(default)]
    parts: Vec<[u64; 2]>,
    #[serde(default)]
    retry: Option<u64>,
}

impl Job {
    fn new(
        id: String,
        url: &str,
        name: Option<&str>,
        folder: PathBuf,
        expected: Option<u64>,
        paused: bool,
        browser: bool,
    ) -> Result<Self> {
        let url = files::parse_url(url)?;
        let name = name.filter(|s| !s.trim().is_empty()).map(files::filename);
        Ok(Self {
            id,
            custom: name.is_some(),
            name: name.unwrap_or_else(|| files::url_name(&url)),
            url: url.to_string(),
            folder,
            expected,
            total: expected,
            received: 0,
            status: if paused {
                Status::Paused
            } else {
                Status::Queued
            },
            accepted: !browser || paused,
            browser,
            error: None,
            speed: 0,
            connections: 0,
            parts: Vec::new(),
            retry: None,
        })
    }

    fn task(&self, connections: usize) -> Result<Task> {
        Ok(Task {
            id: self.id.clone(),
            url: files::parse_url(&self.url)?,
            directory: self.folder.clone(),
            name: self.custom.then(|| self.name.clone()),
            connections,
            expected: self.expected,
        })
    }

    fn quiet(&mut self, status: Status) {
        self.status = status;
        self.connections = 0;
        self.speed = 0;
        self.retry = None;
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct Library {
    settings: Settings,
    jobs: Vec<Job>,
    connected: bool,
    // Completing, then immediately clearing the list, must not give Chrome
    // permission to start its copy again. Retain only the last 256 opaque IDs.
    #[serde(default)]
    receipts: Vec<String>,
}

impl Library {
    fn remove_where(&mut self, remove: impl Fn(&Job) -> bool) {
        self.jobs.retain(|job| {
            if !remove(job) {
                return true;
            }
            if job.browser && job.accepted {
                self.receipts.push(job.id.clone());
            }
            false
        });
        if self.receipts.len() > 256 {
            self.receipts.drain(..self.receipts.len() - 256);
        }
    }

    fn restore(path: &Path) -> Result<Self> {
        let mut library: Self = serde_json::from_slice(&fs::read(path)?)?;
        library.jobs.retain(|job| {
            Uuid::parse_str(&job.id).is_ok()
                && job.accepted
                && job.folder.is_absolute()
                && files::valid_saved_name(&job.name)
                && files::parse_url(&job.url).is_ok()
        });
        library.settings.concurrent = library.settings.concurrent.clamp(1, 4);
        library.settings.connections = library.settings.connections.clamp(1, MAX_CONNECTIONS);
        for job in &mut library.jobs {
            if job.status.busy() {
                job.quiet(Status::Paused);
            }
            if job.status == Status::Done
                && fs::metadata(job.folder.join(&job.name))
                    .map_or(true, |m| !m.is_file() || job.total != Some(m.len()))
            {
                job.quiet(Status::Failed);
                job.error = Some("The completed file was moved, removed or changed.".to_owned());
            }
        }
        Ok(library)
    }
}

#[derive(Clone, Serialize)]
pub struct Review {
    id: String,
    url: String,
    name: String,
    size: Option<u64>,
    browser: bool,
    #[serde(skip)]
    suggested: bool,
    #[serde(skip)]
    created: Instant,
}

#[derive(Serialize)]
pub struct Snapshot {
    #[serde(flatten)]
    library: Library,
    reviews: Vec<Review>,
    warning: Option<String>,
    extension: PathBuf,
    version: &'static str,
}

struct Model {
    library: Library,
    reviews: Vec<Review>,
    running: HashMap<String, CancellationToken>,
    pending: HashMap<String, Instant>,
    cancelling: HashSet<String>,
    stopping: bool,
    last_browser: Option<Instant>,
    warning: Option<String>,
    path: PathBuf,
}

impl Model {
    fn save(&mut self) -> Result<()> {
        if let Err(e) = files::save(&self.path, &self.library) {
            self.warning = Some(format!("Queue could not be saved. {e}"));
            return Err(e);
        }
        Ok(())
    }

    fn find(&mut self, id: &str) -> Result<&mut Job> {
        self.library
            .jobs
            .iter_mut()
            .find(|job| job.id == id)
            .context("Download no longer exists.")
    }

    fn abort_unaccepted(&mut self, id: &str) {
        self.reviews.retain(|r| r.id != id);
        self.pending.remove(id);
        if let Some(token) = self.running.get(id) {
            token.cancel();
        } else {
            self.library.jobs.retain(|j| j.id != id || j.accepted);
        }
    }

    fn decision(&self, id: &str) -> &'static str {
        if self.library.jobs.iter().any(|j| j.id == id && j.accepted)
            || self.library.receipts.iter().any(|prior| prior == id)
        {
            "accepted"
        } else if self.reviews.iter().any(|r| r.id == id) || self.pending.contains_key(id) {
            "pending"
        } else {
            "browser"
        }
    }
}

struct Inner {
    model: Mutex<Model>,
    client: reqwest::Client,
    app: Option<AppHandle>,
    extension: PathBuf,
}

#[derive(Clone)]
pub struct Engine(Arc<Inner>);

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Request {
    pub action: String,
    pub id: String,
    pub urls: Vec<String>,
    pub folder: Option<PathBuf>,
    pub name: Option<String>,
    pub paused: bool,
    pub settings: Option<Settings>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
#[cfg(any(windows, test))]
pub struct Browser {
    pub action: String,
    pub id: String,
    pub url: String,
    pub name: String,
    pub size: Option<u64>,
    pub automatic: bool,
    pub browser: bool,
}

impl Engine {
    pub fn new(dir: PathBuf, extension: PathBuf, app: Option<AppHandle>) -> Result<Self> {
        fs::create_dir_all(&dir)?;
        let path = dir.join("queue.json");
        let mut warning = None;
        let library = if path.exists() {
            match Library::restore(&path) {
                Ok(library) => Some(library),
                Err(e) => {
                    let backup = dir.join(format!("queue-{}.backup", Uuid::new_v4()));
                    fs::copy(&path, &backup).context("Could not back up the damaged queue.")?;
                    warning = Some(format!(
                        "Could not restore the queue. A backup was saved as {}. {e}",
                        backup.display()
                    ));
                    None
                }
            }
        } else {
            None
        };
        let library = library.unwrap_or_else(|| Library {
            settings: Settings {
                folder: dirs::download_dir().unwrap_or_else(|| dir.join("Downloads")),
                concurrent: 3,
                connections: MAX_CONNECTIONS,
                notify: true,
                tray: true,
                auto_update: true,
            },
            jobs: vec![],
            connected: false,
            receipts: vec![],
        });
        let model = Model {
            library,
            reviews: vec![],
            running: HashMap::new(),
            pending: HashMap::new(),
            cancelling: HashSet::new(),
            path,
            warning,
            stopping: false,
            last_browser: None,
        };
        Ok(Self(Arc::new(Inner {
            model: Mutex::new(model),
            client: transfer::client()?,
            app,
            extension,
        })))
    }
    fn lock(&self) -> MutexGuard<'_, Model> {
        self.0.model.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn snapshot(&self) -> Snapshot {
        let m = self.lock();
        Snapshot {
            library: m.library.clone(),
            reviews: m.reviews.clone(),
            warning: m.warning.clone(),
            extension: self.0.extension.clone(),
            version: env!("CARGO_PKG_VERSION"),
        }
    }
    fn signal(&self) {
        if let Some(app) = &self.0.app {
            let _ = app.emit("change", ());
        }
    }
    #[cfg(windows)]
    pub fn alert(&self, text: String) {
        self.lock().warning = Some(text);
        self.signal();
    }
    pub fn show(&self) {
        if let Some(app) = &self.0.app
            && let Some(window) = app.get_webview_window("main")
        {
            let _ = window.set_skip_taskbar(false);
            let _ = window.show();
            let _ = window.unminimize();
            let _ = window.set_focus();
        }
    }
    pub fn keep_open(&self) -> bool {
        let m = self.lock();
        m.library.settings.tray && !m.stopping
    }
    pub fn shutdown(&self) {
        let mut m = self.lock();
        m.stopping = true;
        for token in m.running.values() {
            token.cancel();
        }
        for job in &mut m.library.jobs {
            if job.status.busy() || job.status == Status::Queued {
                job.quiet(Status::Paused);
            }
        }
        let _ = m.save();
    }
    pub fn idle(&self) -> bool {
        self.lock().running.is_empty()
    }

    pub fn auto_update(&self) -> bool {
        let m = self.lock();
        m.library.settings.auto_update && !m.stopping
    }

    // Test for work and block new requests under the same queue lock. A
    // snapshot in the webview can be stale by the time the timer expires.
    pub fn reserve_update(&self, automatic: bool) -> Result<bool> {
        let mut m = self.lock();
        if m.stopping
            || (automatic && !m.library.settings.auto_update)
            || !m.running.is_empty()
            || !m.reviews.is_empty()
            || !m.pending.is_empty()
            || !m.cancelling.is_empty()
            || m.last_browser
                .is_some_and(|t| t.elapsed() < Duration::from_secs(3))
            || m.library
                .jobs
                .iter()
                .any(|j| j.status.busy() || j.status == Status::Queued)
        {
            return Ok(false);
        }
        m.save()?;
        m.stopping = true;
        Ok(true)
    }

    pub fn release_update(&self) {
        self.lock().stopping = false;
        self.signal();
    }

    pub fn action(&self, r: Request) -> Result<()> {
        let mut m = self.lock();
        ensure!(!m.stopping, "Bunni is closing.");
        let backup = m.library.clone();
        let mut review_id = None;
        let mut cancel = None;
        match r.action.as_str() {
            "settings" => {
                let settings = r.settings.context("Missing preferences.")?;
                settings.validate()?;
                m.library.settings = settings;
            }
            "add" => {
                ensure!((1..=100).contains(&r.urls.len()), "Enter 1 to 100 links.");
                let folder = r
                    .folder
                    .unwrap_or_else(|| m.library.settings.folder.clone());
                check_folder(&folder)?;
                let jobs = r
                    .urls
                    .iter()
                    .map(|url| {
                        Job::new(
                            Uuid::new_v4().to_string(),
                            url,
                            r.name.as_deref().filter(|_| r.urls.len() == 1),
                            folder.clone(),
                            None,
                            r.paused,
                            false,
                        )
                    })
                    .collect::<Result<Vec<_>>>()?;
                m.library.jobs.extend(jobs);
            }
            "accept" => {
                let review = m
                    .reviews
                    .iter()
                    .find(|item| item.id == r.id)
                    .cloned()
                    .context("This request has expired.")?;
                let folder = r
                    .folder
                    .unwrap_or_else(|| m.library.settings.folder.clone());
                check_folder(&folder)?;
                let name = r
                    .name
                    .as_deref()
                    .filter(|name| !name.trim().is_empty())
                    .unwrap_or(&review.name);
                let job = Job::new(
                    review.id.clone(),
                    &review.url,
                    (review.suggested || name != review.name).then_some(name),
                    folder,
                    review.size,
                    r.paused,
                    review.browser,
                )?;
                m.library.jobs.push(job);
                review_id = Some(review.id);
            }
            "decline" => m.reviews.retain(|review| review.id != r.id),
            "pause" | "pauseAll" => {
                let all = r.action == "pauseAll";
                let tokens = m.running.clone();
                for job in &mut m.library.jobs {
                    if !all && job.id != r.id {
                        continue;
                    }
                    if let Some(token) = tokens.get(&job.id) {
                        job.quiet(Status::Stopping);
                        token.cancel();
                    } else if job.status == Status::Queued {
                        job.quiet(Status::Paused);
                    }
                    if job.status == Status::Paused || job.status == Status::Stopping {
                        job.accepted = true;
                    }
                }
            }
            "resume" | "resumeAll" => {
                for job in &mut m.library.jobs {
                    if (job.id == r.id && matches!(job.status, Status::Paused | Status::Failed))
                        || (r.action == "resumeAll" && job.status == Status::Paused)
                    {
                        job.quiet(Status::Queued);
                        job.error = None;
                    }
                }
            }
            "remove" => {
                if let Some(token) = m.running.get(&r.id).cloned() {
                    let job = m.find(&r.id)?;
                    job.quiet(Status::Stopping);
                    job.accepted = true;
                    cancel = Some(token);
                } else {
                    let job = m.find(&r.id)?;
                    files::discard(&job.folder, &job.id)?;
                    job.accepted = true;
                    m.library.remove_where(|job| job.id == r.id);
                }
            }
            "clear" => m.library.remove_where(|j| j.status == Status::Done),
            "dismiss" => m.warning = None,
            "extension" => return Ok(open::that(&self.0.extension)?),
            "folder" => {
                let path = if r.id.is_empty() {
                    m.library.settings.folder.clone()
                } else {
                    m.find(&r.id)?.folder.clone()
                };
                check_folder(&path)?;
                return Ok(open::that(path)?);
            }
            "open" => {
                let job = m.find(&r.id)?;
                let path = job.folder.join(&job.name);
                ensure!(
                    job.status == Status::Done && path.is_file(),
                    "The file is missing or unfinished."
                );
                return Ok(open::that(path)?);
            }
            _ => bail!("Unknown action."),
        }
        if let Err(e) = m.save() {
            m.library = backup;
            return Err(e);
        }
        if let Some(token) = cancel {
            m.cancelling.insert(r.id.clone());
            token.cancel();
        }
        if r.action == "pause" || r.action == "pauseAll" || r.action == "remove" {
            m.pending
                .retain(|id, _| r.action != "pauseAll" && *id != r.id);
        }
        if let Some(id) = review_id {
            m.reviews.retain(|review| review.id != id);
            if m.decision(&id) != "accepted" {
                m.pending.insert(id, Instant::now());
            }
        }
        drop(m);
        self.signal();
        self.pump();
        Ok(())
    }

    #[cfg(any(windows, test))]
    pub fn browser(&self, r: Browser) -> Result<&'static str> {
        let mut m = self.lock();
        ensure!(!m.stopping, "Closing");
        m.last_browser = Some(Instant::now());
        if !m.library.connected {
            m.library.connected = true;
            m.save()?;
        }
        if r.action == "open" || r.action == "installed" {
            drop(m);
            if r.action == "open" {
                self.show();
            }
            self.signal();
            return Ok("ready");
        }
        ensure!(
            Uuid::parse_str(&r.id)?.to_string() == r.id,
            "Bad capture ID"
        );
        let existing = m.decision(&r.id);
        match r.action.as_str() {
            "status" => return Ok(existing),
            "abort" => {
                if existing != "pending" {
                    return Ok(existing);
                }
                m.abort_unaccepted(&r.id);
                m.save()?;
            }
            "capture" => {
                if existing != "browser" {
                    return Ok(existing);
                }
                ensure!(m.reviews.len() + m.pending.len() < 64, "Too many requests");
                let url = files::parse_url(&r.url)?;
                let name = if r.name.is_empty() {
                    files::url_name(&url)
                } else {
                    files::filename(&r.name)
                };
                let size = r.size.filter(|&s| s > 0);
                if r.automatic && r.browser {
                    let job = Job::new(
                        r.id.clone(),
                        &r.url,
                        (!r.name.is_empty()).then_some(&name),
                        m.library.settings.folder.clone(),
                        size,
                        false,
                        true,
                    )?;
                    m.library.jobs.push(job);
                    if let Err(e) = m.save() {
                        m.library.jobs.pop();
                        return Err(e);
                    }
                    m.pending.insert(r.id.clone(), Instant::now());
                } else {
                    m.reviews.push(Review {
                        id: r.id.clone(),
                        url: r.url,
                        name,
                        size,
                        browser: r.browser,
                        suggested: !r.name.is_empty(),
                        created: Instant::now(),
                    });
                }
            }
            _ => bail!("Invalid capture action"),
        }
        let decision = m.decision(&r.id);
        drop(m);
        if r.action == "capture" && !(r.automatic && r.browser) {
            self.show();
        }
        self.signal();
        self.pump();
        Ok(decision)
    }

    pub fn expire(&self) {
        let mut m = self.lock();
        let len = m.reviews.len();
        m.reviews
            .retain(|r| r.created.elapsed() < Duration::from_secs(180));
        let expired = m
            .pending
            .iter()
            .filter(|(_, t)| t.elapsed() >= Duration::from_secs(120))
            .map(|(id, _)| id.clone())
            .collect::<Vec<_>>();
        let changed = !expired.is_empty() || len != m.reviews.len();
        for id in expired {
            m.abort_unaccepted(&id);
        }
        drop(m);
        if changed {
            self.signal();
        }
    }

    pub fn pump(&self) {
        let mut m = self.lock();
        while !m.stopping && m.running.len() < m.library.settings.concurrent {
            let connections = m.library.settings.connections;
            let Some(job) = m
                .library
                .jobs
                .iter_mut()
                .find(|j| j.status == Status::Queued)
            else {
                break;
            };
            let task = match job.task(connections) {
                Ok(task) => task,
                Err(e) => {
                    job.quiet(Status::Failed);
                    job.error = Some(e.to_string());
                    continue;
                }
            };
            job.quiet(Status::Connecting);
            let token = CancellationToken::new();
            m.running.insert(task.id.clone(), token.clone());
            let engine = self.clone();
            tauri::async_runtime::spawn(async move {
                let result = task
                    .run(&engine.0.client, &token, |p| engine.progress(&task.id, p))
                    .await;
                engine.finish(&task.id, result);
            });
        }
    }

    fn progress(&self, id: &str, p: Progress) {
        let mut m = self.lock();
        let pending = m.pending.contains_key(id);
        let Ok(job) = m.find(id) else { return };
        if matches!(job.status, Status::Stopping | Status::Paused) {
            return;
        }
        job.status = if p.retry.is_some() {
            Status::Waiting
        } else {
            Status::Downloading
        };
        if !p.name.is_empty() {
            job.name = p.name;
        }
        job.received = p.received;
        job.speed = p.speed;
        job.retry = p.retry;
        job.connections = p.connections;
        job.parts = p.parts;
        job.total = p.total;
        if pending && p.received > 0 && p.retry.is_none() {
            // The browser still owns its paused original until the first body
            // bytes arrive and the ownership change has been persisted.
            job.accepted = true;
            if m.save().is_ok() {
                m.pending.remove(id);
            } else {
                if let Ok(job) = m.find(id) {
                    job.accepted = false;
                }
                m.abort_unaccepted(id);
            }
        }
        drop(m);
        self.signal();
    }

    fn finish(&self, id: &str, result: Result<Option<(String, u64)>>) {
        let mut m = self.lock();
        m.running.remove(id);
        m.pending.remove(id);
        let cancelled = m.cancelling.remove(id);
        let notify = m.library.settings.notify;
        let mut notification = None;
        if let Ok(job) = m.find(id) {
            match result {
                Ok(Some((name, len))) => {
                    job.quiet(Status::Done);
                    job.accepted = true;
                    job.total = Some(len);
                    job.received = len;
                    job.parts.clear();
                    job.name = name;
                    if notify {
                        notification = Some(job.name.clone());
                    }
                }
                Ok(None) => job.quiet(Status::Paused),
                Err(error) => {
                    job.quiet(Status::Failed);
                    job.error = Some(error.to_string());
                }
            }
            if !job.accepted || (cancelled && job.status != Status::Done) {
                if let Err(e) = files::discard(&job.folder, id) {
                    m.warning = Some(format!("Could not remove partial data. {e}"));
                }
                m.library.remove_where(|job| job.id == id);
            }
        }
        let _ = m.save();
        drop(m);
        self.signal();
        self.pump();
        if let (Some(text), Some(app)) = (notification, &self.0.app) {
            let _ = app
                .notification()
                .builder()
                .title("Download complete")
                .body(text)
                .show();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn capture(id: &str) -> Browser {
        Browser {
            action: "capture".into(),
            id: id.into(),
            url: "https://example.org/kit.zip".into(),
            browser: true,
            ..Default::default()
        }
    }
    fn request(id: &str, action: &str, folder: &Path) -> Request {
        Request {
            action: action.into(),
            paused: true,
            id: id.into(),
            folder: Some(folder.to_owned()),
            ..Default::default()
        }
    }
    #[test]
    fn closing_an_idle_queue_keeps_the_tray_until_quit_or_opt_out() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let init = || Engine::new(dir.path().into(), dir.path().into(), None);
        let engine = init()?;
        assert!(engine.idle() && engine.keep_open());
        let mut settings = engine.snapshot().library.settings;
        settings.folder = dir.path().into();
        settings.tray = false;
        engine.action(Request {
            action: "settings".into(),
            settings: Some(settings),
            ..Default::default()
        })?;
        assert!(!init()?.keep_open());
        engine.lock().library.settings.tray = true;
        engine.shutdown();
        assert!(!engine.keep_open());
        Ok(())
    }

    #[test]
    fn existing_queues_default_to_updates_and_keep_their_preferences() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let init = || Engine::new(dir.path().into(), dir.path().into(), None);
        let engine = init()?;
        let mut add = request("", "add", dir.path());
        add.urls.push("https://example.org/paused.zip".into());
        engine.action(add)?;
        let path = dir.path().join("queue.json");
        let mut old: serde_json::Value = serde_json::from_slice(&fs::read(&path)?)?;
        old["settings"]
            .as_object_mut()
            .unwrap()
            .remove("autoUpdate");
        fs::write(&path, serde_json::to_vec(&old)?)?;
        let engine = init()?;
        assert!(engine.auto_update());
        assert!(engine.snapshot().warning.is_none());
        let mut settings = engine.snapshot().library.settings;
        settings.auto_update = false;
        settings.folder = dir.path().into();
        engine.action(Request {
            action: "settings".into(),
            settings: Some(settings),
            ..Default::default()
        })?;
        let engine = init()?;
        assert!(!engine.auto_update());
        assert!(!engine.reserve_update(true)?);
        assert!(engine.reserve_update(false)?);
        assert!(engine.action(request("", "pauseAll", dir.path())).is_err());
        assert!(
            engine
                .browser(capture(&Uuid::new_v4().to_string()))
                .is_err()
        );
        engine.release_update();
        engine.action(request("", "pauseAll", dir.path()))?;
        assert_eq!(init()?.snapshot().library.jobs[0].status, Status::Paused);
        Ok(())
    }

    #[test]
    fn update_waits_for_browser_work_and_downloads_and_requires_saved_state() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let engine = Engine::new(dir.path().into(), dir.path().into(), None)?;
        let id = Uuid::new_v4().to_string();
        engine.browser(capture(&id))?;
        engine.lock().last_browser = None;
        assert!(!engine.reserve_update(true)?);
        engine.action(request(&id, "decline", dir.path()))?;
        engine.lock().pending.insert(id.clone(), Instant::now());
        assert!(!engine.reserve_update(false)?);
        engine.lock().pending.clear();
        engine.lock().running.insert(id, CancellationToken::new());
        assert!(!engine.reserve_update(true)?);
        engine.lock().running.clear();
        let mut add = request("", "add", dir.path());
        add.urls.push("https://example.org/file.zip".into());
        engine.action(add)?;
        engine.lock().library.jobs[0].status = Status::Queued;
        assert!(!engine.reserve_update(true)?);
        engine.lock().library.jobs[0].status = Status::Paused;
        engine.lock().path = dir.path().into();
        assert!(engine.reserve_update(true).is_err());
        assert!(!engine.lock().stopping);
        Ok(())
    }

    #[test]
    fn review_never_leaves_a_phantom_job_and_later_survives_restart() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let init = || Engine::new(dir.path().into(), dir.path().into(), None);
        let engine = init()?;
        let id = Uuid::new_v4().to_string();
        assert_eq!(engine.browser(capture(&id))?, "pending");
        assert_eq!(engine.browser(capture(&id))?, "pending");
        assert_eq!(engine.snapshot().reviews.len(), 1);
        assert!(engine.snapshot().library.jobs.is_empty());
        engine.action(request(&id, "decline", dir.path()))?;
        assert_eq!(engine.lock().decision(&id), "browser");
        let id = Uuid::new_v4().to_string();
        engine.browser(capture(&id))?;
        engine.action(request(&id, "accept", dir.path()))?;
        let restarted = init()?;
        assert_eq!(
            restarted.browser(Browser {
                action: "abort".into(),
                id: id.clone(),
                ..Default::default()
            })?,
            "accepted"
        );
        assert_eq!(restarted.snapshot().library.jobs[0].status, Status::Paused);
        restarted.action(request(&id, "remove", dir.path()))?;
        assert!(init()?.snapshot().library.jobs.is_empty());
        assert_eq!(init()?.lock().decision(&id), "accepted");
        Ok(())
    }

    #[test]
    fn invalid_batch_is_atomic_and_invalid_settings_do_not_stick() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let engine = Engine::new(dir.path().into(), dir.path().into(), None)?;
        let mut add = request("", "add", dir.path());
        add.urls = vec!["https://example.org/ok.zip".into(), "data:foo".into()];
        assert!(engine.action(add).is_err());
        assert!(engine.snapshot().library.jobs.is_empty());
        let mut r = request("", "settings", dir.path());
        let mut settings = engine.snapshot().library.settings;
        assert_eq!(settings.connections, 32);
        settings.validate()?;
        settings.connections = 33;
        r.settings = Some(settings);
        assert!(engine.action(r).is_err());
        assert_eq!(engine.snapshot().library.settings.connections, 32);
        Ok(())
    }

    #[tokio::test]
    async fn cancellation_waits_for_the_writer_and_does_not_restore_a_duplicate() -> Result<()> {
        use tokio::{
            io::{AsyncReadExt, AsyncWriteExt},
            net::TcpListener,
            time::{sleep, timeout},
        };
        let dir = tempfile::tempdir()?;
        let engine = Engine::new(dir.path().into(), dir.path().into(), None)?;
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let id = Uuid::new_v4().to_string();
        let mut item = capture(&id);
        item.url = format!("http://{}/waiting.zip", listener.local_addr()?);
        assert_eq!(engine.browser(item)?, "pending");
        let mut start = request(&id, "accept", dir.path());
        start.paused = false;
        engine.action(start)?;
        let (mut client, _) = timeout(Duration::from_secs(5), listener.accept()).await??;
        let mut request_bytes = Vec::new();
        while !request_bytes.ends_with(b"\r\n\r\n") {
            request_bytes.push(client.read_u8().await?);
        }
        client
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 50000\r\n\r\n")
            .await?;
        assert_eq!(engine.lock().decision(&id), "pending");
        client.write_all(b"partial bytes").await?;
        timeout(Duration::from_secs(5), async {
            while engine.lock().decision(&id) != "accepted" {
                sleep(Duration::from_millis(10)).await;
            }
        })
        .await?;
        let (part, meta) = files::work_files(dir.path(), &id);
        assert_eq!(fs::read(&part)?, b"partial bytes");
        engine.action(request(&id, "remove", dir.path()))?;
        timeout(Duration::from_secs(5), async {
            while !engine.idle() {
                sleep(Duration::from_millis(10)).await;
            }
        })
        .await?;
        assert!(engine.snapshot().library.jobs.is_empty());
        assert_eq!(engine.lock().decision(&id), "accepted");
        assert!(!part.exists() && !meta.exists() && !dir.path().join("waiting.zip").exists());
        Ok(())
    }

    #[test]
    fn stale_reviews_disappear_and_cannot_be_accepted() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let engine = Engine::new(dir.path().into(), dir.path().into(), None)?;
        let id = Uuid::new_v4().to_string();
        engine.browser(capture(&id))?;
        engine.lock().reviews[0].created -= Duration::from_secs(181);
        engine.expire();
        assert!(engine.snapshot().reviews.is_empty());
        assert_eq!(engine.lock().decision(&id), "browser");
        assert!(engine.action(request(&id, "accept", dir.path())).is_err());
        Ok(())
    }
}
