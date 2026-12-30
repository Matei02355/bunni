use crate::queue::Engine;
use anyhow::{Result, ensure};
use std::time::Duration;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::windows::named_pipe::{NamedPipeServer, ServerOptions},
    time::timeout,
};
use uuid::Uuid;

#[path = "../host/wire.rs"]
#[allow(dead_code)]
mod wire;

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

async fn serve(mut pipe: NamedPipeServer, engine: Engine) -> Result<()> {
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
