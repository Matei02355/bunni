use super::*;
use std::sync::{Arc, Mutex};
use tempfile::TempDir;
use tokio::{io::AsyncReadExt, net::TcpListener};

#[test]
fn large_downloads_resume_with_up_to_32_parts() {
    let total = 64 * 1024 * 1024 + 1;
    for count in [6, 8, 32, 33] {
        let mut data = Checkpoint::fresh(total, "tag".into(), count);
        assert_eq!(data.spans.len(), count.min(32));
        data.spans[0].next = 42;
        assert!(data.compatible(total, "tag", 42));
        assert_eq!(data.received(), 42);
    }
    let small = Checkpoint::fresh(1024 * 1024, "tag".into(), 32);
    assert_eq!(small.spans.len(), 1);
}

struct Server {
    root: String,
    data: Arc<Vec<u8>>,
    calls: Arc<Mutex<Vec<String>>>,
    handle: tokio::task::JoinHandle<()>,
}
impl Drop for Server {
    fn drop(&mut self) {
        self.handle.abort();
    }
}
impl Server {
    async fn start(mode: &'static str) -> Self {
        let data = Arc::new(
            (0..(2 * 1024 * 1024 + 57))
                .map(|n| (n % 239) as u8)
                .collect::<Vec<_>>(),
        );
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let root = format!("http://{}/file.bin", listener.local_addr().unwrap());
        let calls: Arc<Mutex<Vec<String>>> = Default::default();
        let history = calls.clone();
        let bytes = data.clone();
        let handle = tokio::spawn(async move {
            loop {
                let (mut stream, _) = listener.accept().await.unwrap();
                let bytes = bytes.clone();
                let history = history.clone();
                tokio::spawn(async move {
                    let mut raw = Vec::new();
                    while !raw.ends_with(b"\r\n\r\n") {
                        let Ok(b) = stream.read_u8().await else {
                            return;
                        };
                        raw.push(b);
                    }
                    let request = String::from_utf8_lossy(&raw).to_ascii_lowercase();
                    let range = request
                        .lines()
                        .find_map(|s| s.strip_prefix("range: bytes="))
                        .unwrap_or("");
                    let first = {
                        let mut v = history.lock().unwrap();
                        v.push(range.to_string());
                        v.len() == 1
                    };
                    let n = bytes.len();
                    let mut code = 200;
                    let mut headers = String::new();
                    let mut body = &bytes[..];
                    match mode {
                        "login" => {
                            headers.push_str("Content-Type: text/html\r\n");
                            body = b"Sign in";
                        }
                        "forbidden" if !range.is_empty() => {
                            code = 403;
                            body = b"";
                        }
                        "busy" if first => {
                            code = 429;
                            headers.push_str("Retry-After: 1\r\n");
                            body = b"";
                        }
                        "empty" => {
                            body = b"";
                        }
                        "ignore" | "busy" => {}
                        "truncated" if first => {
                            headers.push_str("Content-Length: 500\r\n");
                            body = b"cut";
                        }
                        "range" | "invalid" | "novalidator" | "changed" | "truncated"
                            if !range.is_empty() =>
                        {
                            let (a, b) = range.split_once('-').unwrap();
                            let a: usize = a.parse().unwrap();
                            let b: usize = b.parse().unwrap();
                            code = 206;
                            body = &bytes[a..=b];
                            let start = if mode == "invalid" && !first {
                                a + 1
                            } else {
                                a
                            };
                            headers.push_str(&format!("Content-Range: bytes {start}-{b}/{n}\r\n"));
                            if mode != "novalidator" {
                                let tag = if mode == "changed" && !first {
                                    "new"
                                } else {
                                    "old"
                                };
                                headers.push_str(&format!("ETag: \"{tag}\"\r\n"));
                            }
                        }
                        _ => {}
                    }
                    if !headers.contains("Content-Length") {
                        headers.push_str(&format!("Content-Length: {}\r\n", body.len()));
                    }
                    let header = format!(
                        "HTTP/1.1 {code} Test\r\nConnection: close\r\nContent-Disposition: attachment; filename*=UTF-8''my%20file.bin\r\n{headers}\r\n"
                    );
                    if stream.write_all(header.as_bytes()).await.is_ok() {
                        let _ = stream.write_all(body).await;
                    }
                });
            }
        });
        Self {
            root,
            data,
            calls,
            handle,
        }
    }
    fn task(&self, dir: &TempDir) -> Task {
        Task {
            id: "test-job".to_owned(),
            url: Url::parse(&self.root).unwrap(),
            name: None,
            connections: 4,
            directory: dir.path().to_owned(),
            expected: None,
        }
    }
}

#[tokio::test]
async fn parallel_ranges_are_exact_after_pause_and_restart() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let server = Server::start("range").await;
    let token = CancellationToken::new();
    let result = server
        .task(&dir)
        .run(&client()?, &token, |p| {
            assert_eq!(p.connections, 3);
            if p.received > 0 {
                token.cancel();
            }
        })
        .await?;
    assert_eq!(result, None);
    let (part, meta) = files::work_files(dir.path(), "test-job");
    let checkpoint: Checkpoint = serde_json::from_slice(&fs::read(&meta)?)?;
    assert!(checkpoint.received() > 0 && checkpoint.received() < server.data.len() as u64);
    assert!(!dir.path().join("my file.bin").exists());
    let expected = checkpoint
        .spans
        .iter()
        .filter(|s| s.next > s.start && s.next < s.end)
        .map(|s| format!("{}-{}", s.next, s.end - 1))
        .collect::<Vec<_>>();
    let (name, size) = server
        .task(&dir)
        .run(&client()?, &CancellationToken::new(), |_| {})
        .await?
        .unwrap();
    assert_eq!(name, "my file.bin");
    assert_eq!(size, server.data.len() as u64);
    assert_eq!(fs::read(dir.path().join(name))?, *server.data);
    assert!(!part.exists() && !meta.exists());
    let calls = server.calls.lock().unwrap();
    for r in expected {
        assert!(calls.contains(&r));
    }
    Ok(())
}

#[tokio::test]
async fn servers_without_safe_range_support_fall_back_to_intact_files() -> Result<()> {
    for mode in [
        "ignore",
        "forbidden",
        "invalid",
        "novalidator",
        "changed",
        "busy",
        "truncated",
    ] {
        let dir = tempfile::tempdir()?;
        let server = Server::start(mode).await;
        let (name, _) = server
            .task(&dir)
            .run(&client()?, &CancellationToken::new(), |_| {})
            .await?
            .unwrap();
        assert_eq!(fs::read(dir.path().join(name))?, *server.data, "{mode}");
        let calls = server.calls.lock().unwrap();
        if mode == "ignore" {
            assert_eq!(calls.len(), 1);
        }
        if mode == "forbidden" {
            assert_eq!(*calls, ["0-0", ""]);
        }
        if mode == "busy" {
            assert_eq!(calls.len(), 2);
        }
    }
    Ok(())
}

#[tokio::test]
async fn reject_login_and_size_mismatch_but_accept_empty_files() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let login = Server::start("login").await;
    let token = CancellationToken::new();
    assert!(
        login
            .task(&dir)
            .run(&client()?, &token, |_| {})
            .await
            .is_err()
    );
    let empty = Server::start("empty").await;
    let mut task = empty.task(&dir);
    task.expected = Some(20000);
    assert!(task.run(&client()?, &token, |_| {}).await.is_err());
    task.expected = None;
    assert_eq!(task.run(&client()?, &token, |_| {}).await?.unwrap().1, 0);
    Ok(())
}

#[test]
fn no_resume_on_corrupt_or_different_sources() {
    let mut c = Checkpoint::fresh(2000000, "a".to_owned(), 4);
    c.spans[0].next = 300;
    assert!(c.compatible(2000000, "a", 300));
    assert!(!c.compatible(2000000, "b", 300));
    assert!(!c.compatible(2000000, "a", 100));
    c.spans[1].start = 0;
    assert!(!c.compatible(2000000, "a", 2000000));
}

#[test]
fn speed_ignores_startup_and_stale_measurements() {
    let mut rate = TransferRate::default();
    let start = Instant::now();
    let sample = |ms| start + Duration::from_millis(ms);
    assert_eq!(rate.sample(start, 1700), 0);
    assert_eq!(rate.sample(sample(300), 1798), 0);
    assert_eq!(rate.sample(sample(1000), 1700 + 1_000_000), 1_000_000);
    assert_eq!(rate.sample(sample(2000), 1700 + 1_500_000), 750_000);
    assert_eq!(rate.sample(sample(8000), 1700 + 1_600_000), 0);
}

#[cfg(windows)]
#[test]
fn sparse_range_writes_leave_zero_gaps_on_ntfs() -> Result<()> {
    use std::io::{Read, Seek, Write};
    let mut file = tempfile::tempfile()?;
    if !enable_sparse(&file) {
        return Ok(()); // Not every Windows filesystem supports sparse files.
    }
    let offset = 64u64 << 30;
    file.seek(SeekFrom::Start(offset))?;
    file.write_all(b"end")?;
    file.seek(SeekFrom::Start(offset - 1))?;
    let mut data = [0; 4];
    file.read_exact(&mut data)?;
    assert_eq!(&data, b"\0end");
    Ok(())
}
