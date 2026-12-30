//! Only the native process selects, downloads and verifies an installer.
//! The window can request a check or install the already verified package.
use crate::queue::Engine;
use serde::Serialize;
use std::{
    sync::{Mutex, MutexGuard},
    time::Duration,
};
use tauri::{
    AppHandle, Emitter, Manager, Runtime, State,
    utils::{config::BundleType, platform::bundle_type},
};
use tauri_plugin_updater::{Update, Updater, UpdaterExt};

const CHECK_INTERVAL: Duration = Duration::from_secs(6 * 3600);
const RETRY_INTERVAL: Duration = Duration::from_secs(30 * 60);

#[derive(Clone, Default, Serialize)]
#[serde(tag = "phase", rename_all = "camelCase")]
pub enum Status {
    #[default]
    Idle,
    Checking,
    Current,
    Downloading {
        percent: Option<u8>,
    },
    Ready {
        version: String,
    },
    Installing,
    Failed {
        message: &'static str,
    },
    Unsupported,
}

#[derive(Default)]
struct Session {
    status: Status,
    // Keep the verified bytes off disk until Tauri launches the installer.
    package: Option<(Update, Vec<u8>)>,
}

#[derive(Default)]
pub struct Updates(Mutex<Session>);

impl Updates {
    fn lock(&self) -> MutexGuard<'_, Session> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn status(&self) -> Status {
        self.lock().status.clone()
    }

    fn set(&self, app: &AppHandle, status: Status) {
        self.lock().status = status;
        let _ = app.emit("change", ());
    }

    fn begin(&self) -> bool {
        let mut session = self.lock();
        if !matches!(
            session.status,
            Status::Idle | Status::Current | Status::Failed { .. }
        ) {
            return false;
        }
        session.status = Status::Checking;
        true
    }
}

fn updater<R: Runtime>(app: &AppHandle<R>) -> tauri_plugin_updater::Result<Updater> {
    app.updater_builder()
        .target("windows-x86_64")
        .version_comparator(|current, release| {
            release.version.pre.is_empty()
                && release.version.build.is_empty()
                && release.version > current
        })
        .timeout(Duration::from_secs(25))
        .build()
}

fn installer_url(version: &str) -> String {
    format!(
        "https://github.com/Matei02355/bunni/releases/download/v{version}/Bunni-Setup-{version}-x64.exe"
    )
}

async fn fetch(app: &AppHandle, automatic: bool) -> Result<Status, &'static str> {
    let updates = app.state::<Updates>();
    let client = updater(app).map_err(|_| "Update configuration unavailable")?;
    let Some(mut update) = client
        .check()
        .await
        .map_err(|_| "Couldn’t check for updates")?
    else {
        return Ok(Status::Current);
    };
    if update.download_url.as_str() != installer_url(&update.version) {
        return Err("Unexpected installer address");
    }
    if automatic && !app.state::<Engine>().auto_update() {
        return Ok(Status::Idle);
    }
    update.timeout = Some(Duration::from_secs(5 * 60));
    updates.set(app, Status::Downloading { percent: None });
    let mut received = 0u64;
    let mut previous = 0;
    let bytes = update
        .download(
            |size, total| {
                received += size as u64;
                if let Some(total) = total.filter(|&n| n > 0) {
                    let percent = (received.saturating_mul(100) / total).min(100) as u8;
                    if percent >= previous + 5 || percent == 100 {
                        previous = percent;
                        updates.set(
                            app,
                            Status::Downloading {
                                percent: Some(percent),
                            },
                        );
                    }
                }
            },
            || {},
        )
        .await
        .map_err(|_| "Update download or verification failed")?;
    let version = update.version.clone();
    updates.lock().package = Some((update, bytes));
    Ok(Status::Ready { version })
}

async fn check(app: &AppHandle, automatic: bool) {
    let updates = app.state::<Updates>();
    if !updates.begin() {
        return;
    }
    let _ = app.emit("change", ());
    let status = fetch(app, automatic)
        .await
        .unwrap_or_else(|message| Status::Failed { message });
    updates.set(app, status);
}

#[tauri::command]
pub async fn check_update(app: AppHandle) {
    check(&app, false).await;
}

pub fn start(app: AppHandle) {
    // Don't auto-replace development builds or binaries run outside an installer.
    if !cfg!(all(windows, target_arch = "x86_64", not(debug_assertions)))
        || !matches!(bundle_type(), Some(BundleType::Nsis))
    {
        app.state::<Updates>().set(&app, Status::Unsupported);
        return;
    }
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(12)).await;
        loop {
            let wait = if app.state::<Engine>().auto_update() {
                check(&app, true).await;
                match app.state::<Updates>().status() {
                    Status::Failed { .. } => RETRY_INTERVAL,
                    _ => CHECK_INTERVAL,
                }
            } else {
                Duration::from_secs(60)
            };
            tokio::time::sleep(wait).await;
        }
    });
}

#[tauri::command]
pub async fn install_update(
    app: AppHandle,
    engine: State<'_, Engine>,
    updates: State<'_, Updates>,
    automatic: bool,
) -> Result<(), String> {
    let (update, bytes) = {
        let mut session = updates.lock();
        if !matches!(session.status, Status::Ready { .. }) {
            return Err("No update is ready.".into());
        }
        if !engine
            .reserve_update(automatic)
            .map_err(|e| format!("Couldn’t save the queue. {e}"))?
        {
            return Err("Wait for downloads and browser requests to finish.".into());
        }
        session.status = Status::Installing;
        session.package.take().expect("ready update has a package")
    };
    let _ = app.emit("change", ());
    // Tauri verifies the installer again and exits on a successful Windows launch.
    if update.install(bytes).is_err() {
        engine.release_update();
        let message = "Couldn’t start the installer";
        updates.set(&app, Status::Failed { message });
        return Err(message.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::Result;
    use serde_json::json;
    use tauri::test::{mock_builder, mock_context, noop_assets};

    fn test_updater(installed: &str) -> Result<Updater> {
        let config: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json"))?;
        let mut context = mock_context(noop_assets());
        context.config_mut().plugins = serde_json::from_value(config["plugins"].clone())?;
        context.package_info_mut().version = installed.parse()?;
        let app = mock_builder()
            .plugin(tauri_plugin_updater::Builder::new().build())
            .build(context)?;
        Ok(updater(app.handle())?)
    }

    #[test]
    fn only_newer_stable_windows_builds_are_considered() -> Result<()> {
        let client = test_updater("2.1.0")?;
        let manifest = |version: &str| {
            json!({
                "version": version,
                "platforms": {"windows-x86_64": {
                    "url": installer_url(version), "signature": "invalid"
                }}
            })
        };
        for version in ["2.0.0", "2.1.0", "2.2.0-rc.1", "2.2.0+build"] {
            assert!(client.restore_update(manifest(version))?.is_none());
        }
        let update = client.restore_update(manifest("2.1.1"))?.unwrap();
        assert_eq!(update.version, "2.1.1");
        assert_eq!(update.download_url.as_str(), installer_url("2.1.1"));
        assert!(update.verify(b"unsigned").is_err());
        Ok(())
    }

    #[test]
    fn only_one_check_can_run() {
        let updates = Updates::default();
        assert!(updates.begin());
        assert!(!updates.begin());
        updates.lock().status = Status::Downloading { percent: None };
        assert!(!updates.begin());
        updates.lock().status = Status::Failed { message: "offline" };
        assert!(updates.begin());
    }

    // Runs the same updater as the desktop against staged or public assets,
    // without ever starting an installer on the machine making the release.
    #[tokio::test]
    #[ignore = "Run via npm run release:prepare or npm run release:verify"]
    async fn signed_release_roundtrip() -> Result<()> {
        let client = test_updater("0.0.0")?;
        let version = env!("CARGO_PKG_VERSION");
        let (mut update, mut bytes) = if let Some(dir) = std::env::var_os("BUNNI_STAGED_RELEASE") {
            let path = std::path::PathBuf::from(dir);
            let manifest = serde_json::from_slice(&std::fs::read(path.join("latest.json"))?)?;
            let update = client
                .restore_update(manifest)?
                .expect("missing staged update");
            let bytes = std::fs::read(path.join(format!("Bunni-Setup-{version}-x64.exe")))?;
            (update, bytes)
        } else {
            let mut update = client.check().await?.expect("missing published update");
            assert_eq!(update.version, version);
            assert_eq!(update.download_url.as_str(), installer_url(version));
            update.timeout = Some(Duration::from_secs(90));
            let bytes = update.download(|_, _| {}, || {}).await?;
            (update, bytes)
        };
        assert_eq!(update.version, version);
        assert_eq!(update.download_url.as_str(), installer_url(version));
        assert!(
            test_updater(version)?
                .restore_update(update.raw_json.clone())?
                .is_none()
        );
        assert!(bytes.starts_with(b"MZ"));
        update.verify(&bytes)?;
        bytes[0] ^= 1;
        assert!(update.verify(&bytes).is_err());
        bytes[0] ^= 1;
        update.version = "9999.0.0".to_owned();
        assert!(update.verify(&bytes).is_err());
        Ok(())
    }
}
