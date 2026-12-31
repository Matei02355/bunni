use super::*;
fn escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}
pub fn icon(name: &str) -> String {
    format!(
        r##"<svg width="17" height="17" viewBox="0 0 24 24" aria-hidden="true"><use href="#i-{name}"/></svg>"##
    )
}
pub fn host(url: &str) -> &str {
    let authority = url
        .split_once("://")
        .map(|p| p.1)
        .unwrap_or("")
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("");
    let host = authority.rsplit('@').next().unwrap_or("");
    if let Some((ip, _)) = host.split_once(']') {
        &host[..=ip.len()]
    } else {
        host.split(':').next().unwrap_or("")
    }
}
pub fn size(n: u64) -> String {
    let mut x = n as f64;
    let mut i = 0;
    while x >= 1024. && i < 5 {
        x /= 1024.;
        i += 1
    }
    let factor = if i > 2 { 100. } else { 10. };
    format!(
        "{} {}",
        (x * factor).round() / factor,
        ["B", "KB", "MB", "GB", "TB", "PB"][i]
    )
}
fn eta(s: u64) -> String {
    match s {
        0..60 => format!("{s}s left"),
        60..3600 => format!("{}m {}s left", s / 60, s % 60),
        3600..86400 => format!("{}h {}m left", s / 3600, s % 3600 / 60),
        86400..2592000 => format!("{}d {}h left", s / 86400, s % 86400 / 3600),
        _ => "Over 30 days left".into(),
    }
}
fn file_type(name: &str) -> (&'static str, &'static str) {
    match name
        .rsplit('.')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "mp4" | "mkv" | "mov" | "avi" | "webm" | "m4v" => ("video", "#c6abff"),
        "mp3" | "wav" | "m4a" | "flac" | "aac" | "ogg" => ("music", "#ff9aba"),
        "zip" | "7z" | "tar" | "gz" | "bz2" | "iso" | "rar" | "zst" | "xz" => {
            ("archive", "#ffbd75")
        }
        "png" | "jpg" | "webp" | "jpeg" | "gif" | "bmp" | "svg" | "avif" => ("image", "#75d3e6"),
        "exe" | "msi" | "msix" | "dmg" | "pkg" | "apk" | "deb" => ("app", "#90adff"),
        "pdf" | "epub" => ("file", "#ff8c83"),
        _ => ("file", "#9ccafd"),
    }
}
impl Job {
    pub(super) fn busy(&self) -> bool {
        matches!(
            self.status.as_str(),
            "connecting" | "downloading" | "waiting" | "queued" | "stopping"
        )
    }
    fn matches(&self, f: &str) -> bool {
        f == "all" || self.status == f || f == "active" && self.busy()
    }
    fn label(&self) -> &str {
        match self.status.as_str() {
            "waiting" => "Retrying",
            "queued" => "Queued",
            "connecting" => "Connecting",
            "stopping" => "Pausing",
            "paused" => "Paused",
            "failed" => "Failed",
            "done" => "Completed",
            "downloading" => "Downloading",
            _ => "Unknown",
        }
    }
    pub(super) fn quick(&self) -> (&'static str, &'static str, &'static str) {
        match self.status.as_str() {
            "done" => ("external", "Open file", "open"),
            "failed" => ("retry", "Retry", "resume"),
            _ if self.busy() => ("pause", "Pause", "pause"),
            _ => ("play", "Resume", "resume"),
        }
    }
    fn summary(&self) -> String {
        let total = self
            .total
            .map(size)
            .unwrap_or_else(|| "Unknown size".into());
        let mut text = if self.received > 0 && self.status != "done" {
            if self.total.is_some() {
                format!("{} / {total}", size(self.received))
            } else {
                size(self.received)
            }
        } else {
            total
        };
        if self.status == "downloading" {
            let speed = if self.speed > 0 {
                format!("{}/s", size(self.speed))
            } else {
                "Starting…".into()
            };
            let mut out = format!(r#"<span>{text}</span><span class="speed">{speed}</span>"#);
            if let Some(t) = self.total
                && self.speed > 0
                && self.received >= t.min(256 * 1024)
            {
                out += &format!(
                    r#"<span class="eta">{}</span>"#,
                    eta(t.saturating_sub(self.received).div_ceil(self.speed))
                )
            }
            return out;
        }
        let check = if self.status == "done" {
            icon("check")
        } else {
            String::new()
        };
        let mut out = format!(r#"<span class="state">{check}{}</span>"#, self.label());
        match self.status.as_str() {
            "failed" => text = escape(self.error.as_deref().unwrap_or("Retry with a fresh link.")),
            "waiting" => text = format!("Retry delay {}s", self.retry.unwrap_or_default()),
            _ if self.total.is_none() && self.received == 0 => text.clear(),
            _ => {}
        }
        if !text.is_empty() {
            out += &format!("<span>{text}</span>")
        }
        if self.status == "done" {
            out += &format!("<span>{}</span>", escape(host(&self.url)))
        }
        out
    }
    fn row(&self) -> String {
        let (glyph, tint) = file_type(&self.name);
        let name = escape(&self.name);
        let (quick, label, _) = self.quick();
        let tooltip = match self.status.as_str() {
            "failed" => escape(self.error.as_deref().unwrap_or("")),
            "downloading" => format!("{} connection(s)", self.connections),
            _ => escape(&self.folder),
        };
        let meter = !matches!(self.status.as_str(), "done" | "failed" | "queued");
        let pct = self
            .total
            .filter(|n| *n > 0)
            .map(|n| 100. * self.received.min(n) as f64 / n as f64);
        let percent = if meter {
            pct.map(|p| format!("{}%", p.floor())).unwrap_or_default()
        } else {
            String::new()
        };
        let width = pct.unwrap_or(if self.busy() { 30. } else { 0. });
        let aria = pct
            .map(|p| format!("aria-valuenow=\"{}\"", p.floor()))
            .unwrap_or_default();
        format!(
            r#"<button class="file" data-act="details" title="Download details" aria-label="Download details" style="--tint:{tint}">{}</button><div class="info"><div class="details"><button class="filename" data-act="details" title="{name}">{name}</button><span class="percent">{percent}</span></div><div class="meter" role="progressbar" aria-label="Download progress" {aria} {}><div class="{}" style="width:{width}%"></div></div><div class="meta" title="{tooltip}">{}</div></div><div class="controls"><button data-act="quick" class="quick" title="{label}" aria-label="{label}" {}>{}</button><button class="reveal" data-act="folder" title="Open folder" aria-label="Open folder">{}</button><button class="more" data-act="more" aria-haspopup="menu" title="Download options" aria-label="Download options">{}</button></div>"#,
            icon(glyph),
            if meter { "" } else { "hidden" },
            if self.busy() && pct.is_none() {
                "pulse"
            } else {
                ""
            },
            self.summary(),
            if self.status == "stopping" {
                "disabled"
            } else {
                ""
            },
            icon(quick),
            icon("folder"),
            icon("more")
        )
    }
}
impl App {
    pub(super) fn show_menu(&self, d: &mut Dom, list: bool) {
        let mut menu = String::new();
        let mut entry = |glyph: &str, label: &str, act: &str| {
            menu += &format!(
                r#"<button role="menuitem" data-act="{act}" class="{}">{}{label}</button>"#,
                if act == "remove" { "danger" } else { "" },
                icon(glyph)
            )
        };
        if list {
            entry(
                "sliders",
                if self.sort {
                    "Newest first"
                } else {
                    "Active first"
                },
                "sort",
            );
            entry("folder", "Open downloads folder", "folder");
            if self.data.jobs.iter().any(|j| j.status == "done") {
                entry("trash", "Clear completed", "clear")
            }
        } else if let Some(j) = self.job(&self.menu) {
            if j.status == "done" {
                entry("external", "Open file", "open")
            }
            entry("file", "Download details", "details");
            entry("folder", "Open folder", "folder");
            entry("copy", "Copy source link", "copy");
            if j.busy() {
                entry("pause", "Pause download", "quick");
                entry("trash", "Cancel download", "remove")
            } else {
                entry("trash", "Remove from queue", "remove")
            }
        } else {
            return;
        }
        d.push(json!(["menu", menu, self.menu]))
    }
    pub(super) fn show_details(&self, d: &mut Dom) {
        let Some(j) = self.job(&self.details) else {
            d.close("#details");
            return;
        };
        d.text("#detailName", &j.name);
        d.text(
            "#detailStatus",
            if j.status == "downloading" {
                format!("Downloading · {}/s", size(j.speed))
            } else {
                j.label().into()
            },
        );
        d.text("#detailHost", host(&j.url));
        d.text("#detailFolder", &j.folder);
        d.text(
            "#detailSize",
            format!(
                "{}{}",
                size(j.received),
                j.total
                    .map(|n| format!(" of {}", size(n)))
                    .unwrap_or_default()
            ),
        );
        d.hide("#detailError", j.error.is_none());
        d.text("#detailError", j.error.as_deref().unwrap_or(""));
        let mut parts = String::new();
        if j.parts.len() > 1 {
            parts = format!("<small>{} file parts</small>", j.parts.len());
            for &[r, t] in &j.parts {
                let t = t.max(1);
                parts += &format!(
                    r#"<div><progress max="{t}" value="{r}"></progress>{}%</div>"#,
                    100u128 * r.min(t) as u128 / t as u128
                )
            }
        }
        d.html("#parts", parts);
    }
    pub(super) fn queue(&mut self, d: &mut Dom) {
        let state = &self.data;
        let jobs = &state.jobs;
        let tray = state.settings.tray;
        d.icon(
            "#min",
            "minus",
            if tray { "Minimize to tray" } else { "Minimize" },
        );
        d.icon(
            "#close",
            "close",
            if tray { "Close to tray" } else { "Quit Bunni" },
        );
        let busy = jobs.iter().any(Job::busy);
        let paused = jobs.iter().any(|j| j.status == "paused");
        d.set("#pause", "disabled", !busy && !paused);
        if busy || !paused {
            d.icon("#pause", "pause", "Pause all")
        } else {
            d.icon("#pause", "play", "Resume all")
        }
        d.hide("#warning", state.warning.is_none());
        d.text("#warning span", state.warning.as_deref().unwrap_or(""));
        if self.filter == "failed" && !jobs.iter().any(|j| j.status == "failed") {
            self.filter = "all".into()
        }
        let mut nav = String::new();
        for (key, label) in [
            ("all", "All"),
            ("active", "Active"),
            ("paused", "Paused"),
            ("done", "Done"),
            ("failed", "Failed"),
        ] {
            let count = jobs.iter().filter(|j| j.matches(key)).count();
            if key == "failed" && count == 0 {
                continue;
            }
            let selected = self.filter == key;
            nav += &format!(
                r#"<button data-filter="{key}" aria-pressed="{selected}" class="{}">{label}<b {}>{count}</b></button>"#,
                if selected { "selected" } else { "" },
                if count == 0 && key != "all" {
                    "hidden"
                } else {
                    ""
                }
            )
        }
        d.html("nav", nav);
        let mut list: Vec<_> = jobs
            .iter()
            .rev()
            .filter(|j| {
                j.matches(&self.filter)
                    && (self.query.is_empty()
                        || j.name.to_lowercase().contains(&self.query)
                        || host(&j.url).to_lowercase().contains(&self.query))
            })
            .collect();
        if self.sort {
            list.sort_by_key(|j| {
                if j.busy() {
                    0
                } else if j.status == "done" {
                    2
                } else {
                    1
                }
            })
        }
        let empty = jobs.is_empty() && self.query.is_empty();
        d.hide("#empty", !empty);
        d.hide("#noResults", !list.is_empty() || empty);
        d.hide("#setup", state.connected);
        d.text(
            "#noResults h2",
            if self.query.is_empty() {
                "Nothing in this view"
            } else {
                "No matching downloads"
            },
        );
        // Send ordering on every change, but only render changed rows. Completed
        // history should cost no HTML allocation during a live transfer.
        let mut previous = std::mem::take(&mut self.visible);
        self.visible.reserve(list.len());
        d.push(json!([
            "rows",
            list.iter()
                .map(|&j| {
                    let old = previous.remove(&j.id);
                    let markup = if old.as_ref() == Some(j) {
                        self.visible.insert(j.id.clone(), old.unwrap());
                        None
                    } else {
                        self.visible.insert(j.id.clone(), j.clone());
                        Some(j.row())
                    };
                    (&j.id, &j.status, markup)
                })
                .collect::<Vec<_>>()
        ]));
        d.push(json!(["class", "#browser", "linked", state.connected]));
        d.set(
            "#browser",
            "title",
            if state.connected {
                "An extension has linked to this app. Click for setup."
            } else {
                "Connect Chrome or Edge"
            },
        );
        d.text(
            "#browser span",
            if state.connected {
                "Browser linked"
            } else {
                "Browser setup"
            },
        );
        d.text(
            "#folder span:last-child",
            state
                .settings
                .folder
                .rsplit(['/', '\\'])
                .find(|s| !s.is_empty())
                .unwrap_or("Folder"),
        );
        d.set("#folder", "title", &state.settings.folder);
        d.text("#rate", format!("{}/s", size(self.speed())));
        d.path("#extFolder", &state.extension);
        d.hide("#linked", !state.connected)
    }
    fn speed(&self) -> u64 {
        self.data
            .jobs
            .iter()
            .fold(0u64, |n, j| n.saturating_add(j.speed))
    }
    pub(super) fn graph(&mut self, d: &mut Dom) {
        self.history.push_back(self.speed());
        if self.history.len() > 36 {
            self.history.pop_front();
        }
        let peak = self.history.iter().max().copied().unwrap_or(0).max(1);
        let mut line = "M0,19".to_string();
        for (i, x) in self.history.iter().rev().enumerate().rev() {
            line += &format!(
                " L{},{:.2}",
                72 - 2 * i,
                19. - 16. * (*x as f64) / peak as f64
            )
        }
        d.push(json!([
            "attr",
            "#graph",
            "opacity",
            if peak == 1 { "0" } else { "1" }
        ]));
        d.push(json!(["attr", "#graph", "d", line]));
    }
}
