use crate::queue::Engine;
use anyhow::{Result, ensure};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
#[cfg(windows)]
use tokio::{
    net::windows::named_pipe::ServerOptions,
    time::{Duration, timeout},
};
#[cfg(windows)]
use uuid::Uuid;

#[path = "../host/wire.rs"]
#[allow(dead_code)]
mod wire;

#[cfg(windows)]
pub async fn listen(engine: Engine) -> Result<()> {
    let key = Uuid::new_v4().simple().to_string();
    let pipe = wire::pipe_name(&key);
    let mut server = ServerOptions::new()
        .first_pipe_instance(true)
        .reject_remote_clients(true)
        .create(&pipe)?;
    let address = wire::address_file()?;
    std::fs::create_dir_all(address.parent().unwrap())?;
    std::fs::write(address, key)?;
    loop {
        server.connect().await?;
        let connected = server;
        server = ServerOptions::new()
            .reject_remote_clients(true)
            .create(&pipe)?;
        let engine = engine.clone();
        tokio::spawn(async move {
            let _ = timeout(Duration::from_secs(8), serve(connected, engine)).await;
        });
    }
}

async fn serve(mut pipe: impl AsyncRead + AsyncWrite + Unpin, engine: Engine) -> Result<()> {
    let len = pipe.read_u32_le().await? as usize;
    ensure!((1..=wire::MAX_FRAME).contains(&len));
    let mut frame = vec![0; len];
    pipe.read_exact(&mut frame).await?;
    let request = serde_json::from_slice(&frame)?;
    let decision = engine.browser(request).unwrap_or("browser");
    let reply = serde_json::to_vec(&serde_json::json!({"state":decision}))?;
    pipe.write_u32_le(reply.len() as u32).await?;
    pipe.write_all(&reply).await?;
    pipe.flush().await?;
    // The host closes this one-request pipe after reading the whole reply.
    let _ = pipe.read_u8().await;
    Ok(())
}

#[cfg(all(unix, test))]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "Requires Node and Playwright Chromium, run npm run test:handoff"]
async fn chromium_handoff() -> Result<()> {
    use crate::queue::{Request, Settings};
    use std::{path::PathBuf, process::Command};
    let data = tempfile::Builder::new()
        .prefix("bunni-")
        .tempdir_in("/tmp")?;
    let folder = data.path().join("downloads");
    let socket = data.path().join("native.sock");
    let listener = tokio::net::UnixListener::bind(&socket)?;
    let engine = Engine::new(data.path().into(), PathBuf::new(), None)?;
    engine.action(Request {
        action: "settings".into(),
        settings: Some(Settings {
            folder,
            notify: false,
            concurrent: 2,
            connections: 4,
            tray: false,
            auto_update: false,
        }),
        ..Default::default()
    })?;
    let server = tokio::spawn(async move {
        while let Ok((pipe, _)) = listener.accept().await {
            tokio::spawn(serve(pipe, engine.clone()));
        }
    });
    let host = data.path().join("bunni-host");
    ensure!(
        Command::new("rustc")
            .args(["--edition=2024", "host/main.rs", "-o"])
            .arg(&host)
            .status()?
            .success()
    );
    let status = Command::new("node")
        .arg("../scripts/test-handoff.mjs")
        .arg(data.path())
        .env("BUNNI_TEST_SOCKET", socket)
        .status()?;
    server.abort();
    ensure!(status.success(), "Browser handoff check failed");
    Ok(())
}
