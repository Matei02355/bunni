//! Chrome/Edge own this short-lived process. The independent app can finish a
//! download after the browser is closed. No URL is passed on the command line.
#[allow(dead_code)]
mod wire;
use std::{env, io};
#[cfg(windows)]
use std::{
    fs,
    process::{Command, Stdio},
    time::{Duration, Instant},
};
use wire::{read_frame, write_frame};

#[cfg(windows)]
fn connect() -> io::Result<fs::File> {
    let key = fs::read_to_string(wire::address_file()?)?;
    if key.len() != 32 || !key.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(wire::pipe_name(&key))
}

// Test adapter for isolated Chromium profiles on Unix. The request framing,
// Chrome extension, queue, and transfer engine are shared with Windows.
#[cfg(unix)]
fn exchange(bytes: &[u8]) -> io::Result<Vec<u8>> {
    let socket = env::var_os("BUNNI_TEST_SOCKET").ok_or(io::ErrorKind::NotFound)?;
    if bytes == br#"{"action":"ping"}"# {
        return Ok(br#"{"state":"installed"}"#.to_vec());
    }
    let mut pipe = std::os::unix::net::UnixStream::connect(socket)?;
    write_frame(&mut pipe, bytes)?;
    read_frame(&mut pipe)
}

#[cfg(windows)]
fn exchange(bytes: &[u8]) -> io::Result<Vec<u8>> {
    let app = env::current_exe()?.with_file_name("bunni.exe");
    if !app.is_file() {
        return Err(io::ErrorKind::NotFound.into());
    }
    if bytes == br#"{"action":"ping"}"# {
        return Ok(br#"{"state":"installed"}"#.to_vec());
    }
    let start = Instant::now();
    let mut launched = false;
    let mut pipe = loop {
        if let Ok(pipe) = connect() {
            break pipe;
        }
        if start.elapsed() > Duration::from_secs(10) {
            return Err(io::ErrorKind::TimedOut.into());
        }
        if !launched && start.elapsed() > Duration::from_millis(100) {
            let mut command = Command::new(&app);
            command
                .arg("--tray")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                command.creation_flags(0x00000200); // CREATE_NEW_PROCESS_GROUP
            }
            command.spawn()?;
            launched = true;
        }
        std::thread::sleep(Duration::from_millis(60));
    };
    write_frame(&mut pipe, bytes)?;
    read_frame(&mut pipe)
}

fn main() -> io::Result<()> {
    let origin = env::args().nth(1).unwrap_or_default();
    if origin.len() != 52
        || !origin.starts_with("chrome-extension://")
        || !include_str!("io.bunni.json").contains(&format!("\"{origin}\""))
    {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    while let Ok(bytes) = read_frame(&mut input) {
        let reply = exchange(&bytes).unwrap_or_else(|_| br#"{"state":"offline"}"#.to_vec());
        write_frame(&mut output, &reply)?;
    }
    Ok(())
}
