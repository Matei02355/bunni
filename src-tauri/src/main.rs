#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#[cfg(any(windows, test))]
mod bridge;
mod files;
mod queue;
mod startup;
mod transfer;
mod updates;

use queue::{Engine, Request};
use std::{path::PathBuf, time::Duration};
use tauri::{
    AppHandle, Manager, State, WindowEvent,
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};
use updates::Updates;

#[derive(serde::Serialize)]
struct Snapshot {
    #[serde(flatten)]
    queue: queue::Snapshot,
    update: updates::Status,
}

#[tauri::command]
fn snapshot(engine: State<'_, Engine>, updates: State<'_, Updates>) -> Snapshot {
    Snapshot {
        queue: engine.snapshot(),
        update: updates.status(),
    }
}

#[tauri::command]
async fn action(engine: State<'_, Engine>, request: Request) -> Result<(), String> {
    engine.action(request).map_err(|e| format!("{e:#}"))
}

#[tauri::command]
async fn choose_folder(current: PathBuf) -> Option<PathBuf> {
    rfd::AsyncFileDialog::new()
        .set_title("Choose a download folder")
        .set_directory(current)
        .pick_folder()
        .await
        .map(|file| file.path().to_owned())
}

fn quit(app: &AppHandle) {
    let engine = app.state::<Engine>().inner().clone();
    engine.shutdown();
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        for _ in 0..100 {
            if engine.idle() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        app.exit(0);
    });
}

fn tray(app: &tauri::App) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, "show", "Show Bunni", true, None::<&str>)?;
    let pause = MenuItem::with_id(app, "pauseAll", "Pause all", true, None::<&str>)?;
    let resume = MenuItem::with_id(app, "resumeAll", "Resume all", true, None::<&str>)?;
    let quit_item = MenuItem::with_id(app, "quit", "Quit Bunni", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &pause, &resume, &quit_item])?;
    TrayIconBuilder::new()
        .icon(app.default_window_icon().unwrap().clone())
        .tooltip("Bunni")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| {
            let engine = app.state::<Engine>();
            match event.id().as_ref() {
                "show" => engine.show(),
                "quit" => quit(app),
                action => {
                    let _ = engine.action(Request {
                        action: action.to_owned(),
                        ..Default::default()
                    });
                }
            }
        })
        .on_tray_icon_event(|tray, event| {
            if matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
            ) {
                tray.app_handle().state::<Engine>().show();
            }
        })
        .build(app)?;
    Ok(())
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, _| {
            if !startup::tray_launch(args)
                && let Some(engine) = app.try_state::<Engine>()
            {
                engine.show();
            }
        }))
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(Updates::default())
        .setup(|app| {
            let dir = app.path().app_local_data_dir()?;
            let extension = if cfg!(debug_assertions) {
                PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .parent()
                    .unwrap()
                    .join("extension")
            } else {
                app.path().resource_dir()?.join("extension")
            };
            let engine = Engine::new(dir, extension, Some(app.handle().clone()))?;
            app.manage(engine.clone());
            tray(app)?;
            // The window starts hidden to avoid flashing on the taskbar at sign-in.
            if startup::tray_launch(std::env::args_os()) {
                // WebView2 initialization can change activation after construction.
                // Apply the tray state once the native window has been created.
                if let Some(window) = app.get_webview_window("main") {
                    window.hide()?;
                    window.set_skip_taskbar(true)?;
                }
            } else {
                engine.show();
            }
            engine.pump();
            updates::start(app.handle().clone());
            #[cfg(windows)]
            {
                let queue = engine.clone();
                tauri::async_runtime::spawn(async move {
                    if let Err(e) = bridge::listen(queue.clone()).await {
                        queue.alert(format!("Browser connection unavailable. {e}"));
                    }
                });
            }
            tauri::async_runtime::spawn(async move {
                loop {
                    tokio::time::sleep(Duration::from_secs(5)).await;
                    engine.expire();
                }
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                if window.state::<Engine>().keep_open() {
                    let _ = window.hide();
                    let _ = window.set_skip_taskbar(true);
                } else {
                    quit(window.app_handle());
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            snapshot,
            action,
            choose_folder,
            startup::windows_startup,
            updates::check_update,
            updates::install_update
        ])
        .run(tauri::generate_context!())
        .expect("Bunni could not start");
}
