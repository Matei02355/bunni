//! Range workers feed one writer. A checkpoint records only offsets that reached
//! disk, so a restart never treats the length of a sparse file as progress.
use crate::files;
use anyhow::{Context, Result, anyhow, bail, ensure};
use futures_util::{StreamExt, future::try_join_all, stream::SelectAll};
use reqwest::{Client, Response, StatusCode, Url, header::*};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::SeekFrom,
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime},
};
use tokio::{
    fs::File,
    io::{AsyncSeekExt, AsyncWriteExt},
    time::sleep,
};
use tokio_util::sync::CancellationToken;

pub(crate) const MAX_CONNECTIONS: usize = 32;

#[derive(Clone)]
pub struct Task {
    pub id: String,
    pub url: Url,
    pub directory: PathBuf,
    pub name: Option<String>,
    pub connections: usize,
    pub expected: Option<u64>,
}

#[derive(Default, Debug)]
pub struct Progress {
    pub name: String,
    pub total: Option<u64>,
    pub received: u64,
    pub speed: u64,
    pub connections: usize,
    pub parts: Vec<[u64; 2]>,
    pub retry: Option<u64>,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
struct Span {
    start: u64,
    next: u64,
    end: u64,
}

#[derive(Serialize, Deserialize)]
struct Checkpoint {
    validator: String,
    total: u64,
    spans: Vec<Span>,
}

impl Checkpoint {
    fn fresh(total: u64, validator: String, connections: usize) -> Self {
        // Limit small files to one part per started MiB.
        let count = (connections.clamp(1, MAX_CONNECTIONS) as u64)
            .min(total.div_ceil(1024 * 1024))
            .max(1);
        let width = total / count;
        let spans = (0..count)
            .map(|i| Span {
                start: width * i,
                next: width * i,
                end: if i + 1 == count {
                    total
                } else {
                    width * (i + 1)
                },
            })
            .collect();
        Self {
            total,
            validator,
            spans,
        }
    }

    fn compatible(&self, total: u64, validator: &str, len: u64) -> bool {
        if self.validator != validator
            || validator.is_empty()
            || self.total != total
            || len > total
            || self.spans.is_empty()
            || self.spans.len() > MAX_CONNECTIONS
        {
            return false;
        }
        let mut offset = 0;
        for span in &self.spans {
            if span.start != offset
                || span.start >= span.end
                || !(span.start..=span.end).contains(&span.next)
                || (span.next > span.start && span.next > len)
            {
                return false;
            }
            offset = span.end;
        }
        offset == total
    }

    fn received(&self) -> u64 {
        self.spans.iter().map(|s| s.next - s.start).sum()
    }
}

#[derive(Debug)]
struct Retry {
    delay: u64,
    reason: String,
}
impl std::fmt::Display for Retry {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{}", self.reason)
    }
}
impl std::error::Error for Retry {}

fn network(error: reqwest::Error) -> anyhow::Error {
    let transient = error.is_timeout()
        || error.is_connect()
        || error.is_body()
        || error.is_decode()
        || error.is_request();
    let reason = error.without_url().to_string();
    if transient {
        Retry { delay: 0, reason }.into()
    } else {
        anyhow!(reason)
    }
}

pub fn client() -> Result<Client> {
    Ok(Client::builder()
        .connect_timeout(Duration::from_secs(12))
        .read_timeout(Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::limited(10))
        .user_agent(concat!("Bunni/", env!("CARGO_PKG_VERSION")))
        .build()?)
}

fn header(response: &Response, key: HeaderName) -> &str {
    response
        .headers()
        .get(key)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .trim()
}

fn validator(r: &Response) -> String {
    let tag = header(r, ETAG);
    if tag.starts_with('"') && tag.ends_with('"') {
        return tag.to_owned();
    }
    let time = header(r, LAST_MODIFIED);
    if httpdate::parse_http_date(time).is_ok() {
        time.to_owned()
    } else {
        String::new()
    }
}

fn verify_status(r: &Response) -> Result<()> {
    let status = r.status();
    if status == StatusCode::OK || status == StatusCode::PARTIAL_CONTENT {
        return Ok(());
    }
    if status == StatusCode::TOO_MANY_REQUESTS
        || status.is_server_error()
        || status == StatusCode::REQUEST_TIMEOUT
    {
        let delay = header(r, RETRY_AFTER);
        let seconds = delay
            .parse()
            .ok()
            .or_else(|| {
                httpdate::parse_http_date(delay)
                    .ok()
                    .and_then(|time| time.duration_since(SystemTime::now()).ok())
                    .map(|d| d.as_secs())
            })
            .unwrap_or(0);
        if seconds <= 300 {
            return Err(Retry {
                delay: seconds,
                reason: format!("The server returned {status}."),
            }
            .into());
        }
    }
    if matches!(status.as_u16(), 401 | 403) {
        bail!("The site requires a browser session or a fresh link ({status}).");
    }
    bail!("The server returned {status}.");
}

fn response_name(task: &Task, r: &Response) -> String {
    task.name
        .clone()
        .or_else(|| files::disposition(header(r, CONTENT_DISPOSITION)))
        .unwrap_or_else(|| {
            let name = files::url_name(r.url());
            if name == "download" {
                files::url_name(&task.url)
            } else {
                name
            }
        })
}

fn verify_body(task: &Task, response: &Response, total: Option<u64>) -> Result<()> {
    let mime = header(response, CONTENT_TYPE)
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let intended = task
        .name
        .clone()
        .unwrap_or_else(|| files::url_name(&task.url));
    if matches!(mime.as_str(), "text/html" | "application/xhtml+xml")
        && ![".html", ".htm", ".xhtml"]
            .iter()
            .any(|s| intended.to_lowercase().ends_with(s))
    {
        bail!("The site returned a web page. Use a direct file link or download in your browser.");
    }
    if let (Some(expected), Some(actual)) = (task.expected, total) {
        ensure!(
            expected == actual,
            "This server returned a different file size. Use the browser copy."
        );
    }
    ensure!(
        header(response, CONTENT_ENCODING).is_empty()
            || header(response, CONTENT_ENCODING).eq_ignore_ascii_case("identity"),
        "This site requires a browser to decode the download."
    );
    Ok(())
}

fn content_range(r: &Response) -> Option<(u64, u64, u64)> {
    let (unit, rest) = header(r, CONTENT_RANGE).split_once(' ')?;
    if !unit.eq_ignore_ascii_case("bytes") {
        return None;
    }
    let (range, size) = rest.split_once('/')?;
    let (start, end) = range.split_once('-')?;
    let result = (start.parse().ok()?, end.parse().ok()?, size.parse().ok()?);
    (result.0 <= result.1 && result.1 < result.2).then_some(result)
}

struct Plan {
    data: Checkpoint,
    name: String,
    total: Option<u64>,
    responses: Vec<(usize, Response)>,
}

impl Task {
    fn request(&self, client: &Client) -> reqwest::RequestBuilder {
        client
            .get(self.url.clone())
            .header(ACCEPT_ENCODING, "identity")
    }

    async fn single(&self, client: &Client, response: Option<Response>) -> Result<Plan> {
        let r = match response {
            Some(r) => r,
            None => self.request(client).send().await.map_err(network)?,
        };
        verify_status(&r)?;
        ensure!(
            r.status() == StatusCode::OK,
            "Unexpected partial response to a full download."
        );
        let total = r.content_length().or(self.expected);
        verify_body(self, &r, total)?;
        Ok(Plan {
            data: Checkpoint::fresh(total.unwrap_or(u64::MAX), String::new(), 1),
            name: response_name(self, &r),
            total,
            responses: vec![(0, r)],
        })
    }

    async fn prepare(&self, client: &Client, part: &Path, meta: &Path) -> Result<Plan> {
        let probe = self
            .request(client)
            .header(RANGE, "bytes=0-0")
            .send()
            .await
            .map_err(network)?;
        if probe.status() == StatusCode::OK {
            // Reuse the response. A second GET can consume a one-use link.
            return self.single(client, Some(probe)).await;
        }
        if matches!(probe.status().as_u16(), 400 | 403 | 405 | 416 | 501) {
            drop(probe);
            return self.single(client, None).await;
        }
        verify_status(&probe)?;
        let Some((0, 0, total)) = content_range(&probe) else {
            return self.single(client, None).await;
        };
        verify_body(self, &probe, Some(total))?;
        let tag = validator(&probe);
        if tag.is_empty() {
            // Without a validator a server can mix two versions of the same size.
            return self.single(client, None).await;
        }
        let name = response_name(self, &probe);
        let target = probe.url().clone();
        drop(probe);
        let len = fs::metadata(part).map(|m| m.len()).unwrap_or(0);
        let data = fs::read(meta)
            .ok()
            .and_then(|raw| serde_json::from_slice::<Checkpoint>(&raw).ok())
            .filter(|data| data.compatible(total, &tag, len))
            .unwrap_or_else(|| Checkpoint::fresh(total, tag.clone(), self.connections));
        let ranges = data
            .spans
            .iter()
            .enumerate()
            .filter(|(_, s)| s.next < s.end);
        let requests = ranges.map(|(i, span)| {
            let req = self
                .request(client)
                .header(RANGE, format!("bytes={}-{}", span.next, span.end - 1))
                .header(IF_RANGE, tag.as_str());
            async move {
                req.send()
                    .await
                    .map(|response| (i, response))
                    .map_err(network)
            }
        });
        let responses = try_join_all(requests).await?;
        for (i, r) in &responses {
            let s = &data.spans[*i];
            if r.status() == StatusCode::TOO_MANY_REQUESTS || r.status().is_server_error() {
                verify_status(r)?;
            }
            if r.status() != StatusCode::PARTIAL_CONTENT
                || r.url() != &target
                || content_range(r) != Some((s.next, s.end - 1, total))
                || validator(r) != tag
                || r.content_length().is_some_and(|n| n != s.end - s.next)
            {
                drop(responses);
                return self.single(client, None).await;
            }
            verify_body(self, r, Some(total))?;
        }
        Ok(Plan {
            data,
            name,
            total: Some(total),
            responses,
        })
    }

    pub async fn run(
        &self,
        client: &Client,
        token: &CancellationToken,
        mut progress: impl FnMut(Progress),
    ) -> Result<Option<(String, u64)>> {
        let (part, meta) = files::work_files(&self.directory, &self.id);
        fs::create_dir_all(part.parent().unwrap())
            .context("Cannot create partial files in the download folder.")?;
        let mut task = self.clone();
        let mut last = Progress::default();
        for attempt in 0..=4 {
            let result = task
                .attempt(client, token, &part, &meta, &mut |info| {
                    progress(Progress {
                        name: info.name.clone(),
                        parts: info.parts.clone(),
                        ..info
                    });
                    last = info;
                })
                .await;
            if token.is_cancelled() && !matches!(result, Ok(Some(_))) {
                return Ok(None);
            }
            match result {
                Err(e) if attempt < 4 && e.is::<Retry>() => {
                    let delay = (1_u64 << attempt).max(e.downcast_ref::<Retry>().unwrap().delay);
                    progress(Progress {
                        retry: Some(delay),
                        speed: 0,
                        name: last.name.clone(),
                        parts: last.parts.clone(),
                        ..last
                    });
                    task.connections = 1;
                    tokio::select! {
                        _ = token.cancelled()=>return Ok(None),
                        _ = sleep(Duration::from_secs(delay))=>{}
                    }
                }
                other => return other,
            }
        }
        unreachable!()
    }

    async fn attempt(
        &self,
        client: &Client,
        token: &CancellationToken,
        part: &Path,
        meta: &Path,
        progress: &mut impl FnMut(Progress),
    ) -> Result<Option<(String, u64)>> {
        let mut plan = tokio::select! {
            _ = token.cancelled()=>return Ok(None),
            data = self.prepare(client,part,meta)=>data?,
        };
        let fresh = plan.data.received() == 0;
        if fresh
            && let Err(e) = fs::remove_file(meta)
            && e.kind() != std::io::ErrorKind::NotFound
        {
            return Err(e.into());
        }
        let mut file = File::options()
            .write(true)
            .create(fresh)
            .truncate(fresh)
            .open(part)
            .await
            .context("Cannot write the partial file. Check the folder and free space.")?;
        #[cfg(windows)]
        if plan.data.spans.len() > 1 && plan.total.is_some_and(|n| n >= 64 * 1024 * 1024) {
            let native = file.into_std().await;
            let _ = enable_sparse(&native);
            file = File::from_std(native);
        }
        let result = plan.write(&mut file, token, progress, meta).await;
        file.flush().await?;
        file.sync_all().await?;
        drop(file);
        if !plan.data.validator.is_empty() {
            files::save(meta, &plan.data)?;
        }
        result?;
        if token.is_cancelled() {
            return Ok(None);
        }
        let size = fs::metadata(part)?.len();
        ensure!(
            plan.total.is_none_or(|n| n == size) && size == plan.data.received(),
            "The file size did not match the server response."
        );
        // Preserve Windows' Internet zone for downloads on NTFS.
        #[cfg(windows)]
        {
            let mut zone = part.as_os_str().to_os_string();
            zone.push(":Zone.Identifier");
            let _ = fs::write(zone, b"[ZoneTransfer]\r\nZoneId=3\r\n");
        }
        let name = files::publish(part, &self.directory, &plan.name)?;
        let _ = fs::remove_file(meta);
        Ok(Some((name, size)))
    }
}

// Measure actual progress over several seconds. A one-chunk sample during
// connection setup is not a useful predictor for a multi-gigabyte transfer.
#[derive(Default)]
struct TransferRate(std::collections::VecDeque<(Instant, u64)>);

impl TransferRate {
    fn sample(&mut self, now: Instant, bytes: u64) -> u64 {
        while self
            .0
            .front()
            .is_some_and(|(t, _)| now.duration_since(*t) > Duration::from_secs(5))
        {
            self.0.pop_front();
        }
        self.0.push_back((now, bytes));
        let (start, initial) = self.0[0];
        let elapsed = now.duration_since(start);
        if elapsed < Duration::from_secs(1) || self.0.len() < 3 {
            return 0;
        }
        (bytes.saturating_sub(initial) as f64 / elapsed.as_secs_f64()) as u64
    }
}

// A late range can arrive before the first range. Let NTFS leave gaps
// unallocated instead of zero-filling gigabytes before completing a write.
// Unsupported volumes keep the ordinary file and the same checkpoint rules.
#[cfg(windows)]
fn enable_sparse(file: &std::fs::File) -> bool {
    use std::{ffi::c_void, os::windows::io::AsRawHandle, ptr::null_mut};
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn DeviceIoControl(
            file: *mut c_void,
            code: u32,
            input: *mut c_void,
            input_len: u32,
            output: *mut c_void,
            output_len: u32,
            returned: *mut u32,
            overlapped: *mut c_void,
        ) -> i32;
    }
    const FSCTL_SET_SPARSE: u32 = 0x0009_00c4;
    let mut returned = 0;
    // SAFETY: the borrowed file is open for synchronous writes. This control
    // code accepts no buffers and returned lives through the synchronous call.
    unsafe {
        DeviceIoControl(
            file.as_raw_handle(),
            FSCTL_SET_SPARSE,
            null_mut(),
            0,
            null_mut(),
            0,
            &mut returned,
            null_mut(),
        ) != 0
    }
}

impl Plan {
    async fn write(
        &mut self,
        file: &mut File,
        token: &CancellationToken,
        progress: &mut impl FnMut(Progress),
        meta: &Path,
    ) -> Result<()> {
        let connections = self.responses.len();
        let mut streams = SelectAll::new();
        for (i, r) in self.responses.drain(..) {
            streams.push(r.bytes_stream().map(move |chunk| (i, chunk)).boxed());
        }
        let mut rate = TransferRate::default();
        let mut cursor = 0;
        let mut saved = Instant::now();
        let mut tick = saved;
        let mut first = true;
        loop {
            let item = tokio::select! {
                biased;
                _ = token.cancelled()=>return Ok(()),
                item = streams.next()=>item,
            };
            let Some((i, chunk)) = item else { break };
            let chunk = chunk.map_err(network)?;
            if chunk.is_empty() {
                continue;
            }
            let span = &mut self.data.spans[i];
            ensure!(
                chunk.len() as u64 <= span.end - span.next,
                "The server sent too many bytes."
            );
            if cursor != span.next {
                file.seek(SeekFrom::Start(span.next)).await?;
            }
            file.write_all(&chunk).await?;
            if first {
                // Surface asynchronous disk write failures before telling the
                // browser to relinquish its paused download.
                file.flush().await?;
            }
            span.next += chunk.len() as u64;
            cursor = span.next;
            if first || tick.elapsed() >= Duration::from_millis(300) {
                let received = self.data.received();
                let now = Instant::now();
                let speed = rate.sample(now, received);
                progress(Progress {
                    name: self.name.clone(),
                    total: self.total,
                    received,
                    speed,
                    connections,
                    parts: self
                        .data
                        .spans
                        .iter()
                        .map(|s| {
                            [
                                s.next - s.start,
                                if self.total.is_none() {
                                    0
                                } else {
                                    s.end - s.start
                                },
                            ]
                        })
                        .collect(),
                    retry: None,
                });
                tick = now;
                first = false;
            }
            if saved.elapsed() >= Duration::from_secs(3) && !self.data.validator.is_empty() {
                file.flush().await?;
                file.sync_data().await?;
                files::save(meta, &self.data)?;
                saved = Instant::now();
            }
        }
        if self.total.is_some() && self.data.spans.iter().any(|s| s.next != s.end) {
            return Err(Retry {
                delay: 0,
                reason: "The connection ended before all bytes arrived.".into(),
            }
            .into());
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "transfer_tests.rs"]
mod tests;
