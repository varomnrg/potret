// potret: a menu-bar app. ⌘⇧2 (or "Capture area") runs macOS's own area selection, uploads the
// shot to gambar, copies the link and shows a notification. If the upload fails the shot is kept
// in ~/Pictures/potret and "Retry last upload" sends it again.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use potret_core::{Client, Error as UploadError, DEFAULT_SERVER};
use serde::{Deserialize, Serialize};
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_clipboard_manager::ClipboardExt;
use tauri_plugin_global_shortcut::ShortcutState;
use tauri_plugin_notification::NotificationExt;

const SHORTCUT: &str = "CommandOrControl+Shift+2";
const KEYCHAIN_SERVICE: &str = "potret";
const KEYCHAIN_ACCOUNT: &str = "gambar-token";

#[derive(Default)]
struct State {
    /// Set while a capture or upload runs, so a second ⌘⇧2 is ignored.
    busy: AtomicBool,
    /// A shot whose upload failed, kept for "Retry last upload".
    failed: Mutex<Option<PathBuf>>,
    retry_item: Mutex<Option<MenuItem<tauri::Wry>>>,
}

#[derive(Serialize, Deserialize, Default)]
struct Settings {
    server: Option<String>,
}

fn settings_path(app: &AppHandle) -> Option<PathBuf> {
    app.path()
        .app_config_dir()
        .ok()
        .map(|d| d.join("settings.json"))
}

fn server(app: &AppHandle) -> String {
    settings_path(app)
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|b| serde_json::from_slice::<Settings>(&b).ok())
        .and_then(|s| s.server)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_SERVER.to_string())
}

fn keychain() -> Result<keyring::Entry, String> {
    keyring::Entry::new(KEYCHAIN_SERVICE, KEYCHAIN_ACCOUNT).map_err(|e| e.to_string())
}

fn token() -> Option<String> {
    keychain()
        .ok()?
        .get_password()
        .ok()
        .filter(|t| !t.is_empty())
}

fn notify(app: &AppHandle, title: &str, body: &str) {
    let _ = app.notification().builder().title(title).body(body).show();
}

fn shots_dir(app: &AppHandle) -> PathBuf {
    app.path()
        .picture_dir()
        .unwrap_or_else(|_| std::env::temp_dir())
        .join("potret")
}

fn stamp() -> (String, String) {
    // Local time from the system `date`, so no timezone crate is needed.
    let out = Command::new("/bin/date")
        .arg("+%Y-%m-%d %H:%M:%S|%Y%m%d-%H%M%S")
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .unwrap_or_default();
    let mut parts = out.trim().splitn(2, '|');
    let human = parts.next().unwrap_or("").to_string();
    let file = parts.next().unwrap_or("shot").to_string();
    (human, file)
}

/// Run macOS's interactive area selection. Returns None when cancelled.
fn capture(path: &Path) -> Option<()> {
    let status = Command::new("/usr/sbin/screencapture")
        .args(["-i", "-x"])
        .arg(path)
        .status()
        .ok()?;
    (status.success() && path.metadata().map(|m| m.len() > 0).unwrap_or(false)).then_some(())
}

fn set_failed(app: &AppHandle, shot: Option<PathBuf>) {
    let st = app.state::<State>();
    if let Some(item) = st.retry_item.lock().unwrap().as_ref() {
        let _ = item.set_enabled(shot.is_some());
    }
    *st.failed.lock().unwrap() = shot;
}

/// Upload `shot`; on success copy the link and delete the file, otherwise keep it for retry.
fn upload(app: &AppHandle, shot: PathBuf, title: &str) {
    let Some(tok) = token() else {
        keep(app, &shot);
        notify(
            app,
            "potret",
            "Add your gambar token first; the shot is kept for retry.",
        );
        open_settings(app);
        return;
    };
    let client = Client::new(&server(app), &tok);
    match client.upload(&shot, title) {
        Ok(link) => {
            let _ = app.clipboard().write_text(link.url.clone());
            let _ = std::fs::remove_file(&shot);
            set_failed(app, None);
            notify(app, "Link copied", &link.url);
        }
        Err(e) => {
            let kept = keep(app, &shot);
            notify(
                app,
                "Upload failed",
                &format!("{e}. Use Retry last upload."),
            );
            if e == UploadError::BadToken {
                open_settings(app);
            }
            set_failed(app, kept);
        }
    }
}

/// Move a shot into ~/Pictures/potret (if it is not there yet) and return its new path.
fn keep(app: &AppHandle, shot: &Path) -> Option<PathBuf> {
    let dir = shots_dir(app);
    if shot.parent() == Some(dir.as_path()) {
        return Some(shot.to_path_buf());
    }
    std::fs::create_dir_all(&dir).ok()?;
    let dest = dir.join(shot.file_name()?);
    std::fs::rename(shot, &dest)
        .or_else(|_| std::fs::copy(shot, &dest).map(|_| ()))
        .ok()?;
    let _ = std::fs::remove_file(shot);
    set_failed(app, Some(dest.clone()));
    Some(dest)
}

fn run_once(app: &AppHandle, job: impl FnOnce(&AppHandle) + Send + 'static) {
    let st = app.state::<State>();
    if st.busy.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        job(&app);
        app.state::<State>().busy.store(false, Ordering::SeqCst);
    });
}

fn capture_and_upload(app: &AppHandle) {
    run_once(app, |app| {
        let (human, file) = stamp();
        let shot = std::env::temp_dir().join(format!("potret-{file}.png"));
        if capture(&shot).is_none() {
            let _ = std::fs::remove_file(&shot);
            return; // cancelled: nothing is uploaded
        }
        upload(app, shot, &format!("Screenshot {human}"));
    });
}

fn retry(app: &AppHandle) {
    let Some(shot) = app.state::<State>().failed.lock().unwrap().clone() else {
        return;
    };
    run_once(app, move |app| {
        let (human, _) = stamp();
        upload(app, shot, &format!("Screenshot {human}"));
    });
}

fn open_settings(app: &AppHandle) {
    let app = app.clone();
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(w) = handle.get_webview_window("settings") {
            let _ = w.show();
            let _ = w.set_focus();
            return;
        }
        let _ =
            WebviewWindowBuilder::new(&handle, "settings", WebviewUrl::App("index.html".into()))
                .title("potret settings")
                .inner_size(440.0, 440.0)
                .resizable(false)
                .focused(true)
                .build();
    });
}

#[derive(Serialize)]
struct SettingsView {
    server: String,
    has_token: bool,
    shortcut: String,
}

#[tauri::command]
fn get_settings(app: AppHandle) -> SettingsView {
    SettingsView {
        server: server(&app),
        has_token: token().is_some(),
        shortcut: "⌘⇧2".into(),
    }
}

/// Save the server and, when given, the token (into the Keychain only).
#[tauri::command]
fn save_settings(app: AppHandle, server: String, token: Option<String>) -> Result<(), String> {
    let path = settings_path(&app).ok_or("no settings folder")?;
    std::fs::create_dir_all(path.parent().ok_or("no settings folder")?)
        .map_err(|e| e.to_string())?;
    let s = Settings {
        server: Some(server.trim().trim_end_matches('/').to_string()),
    };
    std::fs::write(
        &path,
        serde_json::to_vec_pretty(&s).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    if let Some(t) = token
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
    {
        keychain()?.set_password(&t).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Check the server and token; uses the typed token if given, otherwise the saved one.
#[tauri::command]
async fn test_connection(server: String, token: Option<String>) -> Result<String, String> {
    let tok = token
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .or_else(crate::token)
        .ok_or("No token yet: paste one from gambar's Connect page.")?;
    tauri::async_runtime::spawn_blocking(move || Client::new(&server, &tok).check())
        .await
        .map_err(|e| e.to_string())?
        .map(|_| "Connected: gambar accepts the token.".to_string())
        .map_err(|e| e.to_string())
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_shortcuts([SHORTCUT])
                .expect("valid shortcut")
                .with_handler(|app, _shortcut, event| {
                    if event.state == ShortcutState::Pressed {
                        capture_and_upload(app);
                    }
                })
                .build(),
        )
        .manage(State::default())
        .invoke_handler(tauri::generate_handler![
            get_settings,
            save_settings,
            test_connection
        ])
        .setup(|app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);

            let capture = MenuItem::with_id(app, "capture", "Capture area", true, Some(SHORTCUT))?;
            let retry_item =
                MenuItem::with_id(app, "retry", "Retry last upload", false, None::<&str>)?;
            let settings = MenuItem::with_id(app, "settings", "Settings…", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Quit potret", true, None::<&str>)?;
            let sep = PredefinedMenuItem::separator(app)?;
            let menu = Menu::with_items(app, &[&capture, &retry_item, &sep, &settings, &quit])?;
            *app.state::<State>().retry_item.lock().unwrap() = Some(retry_item);

            // A shot left over from an earlier failed upload can be retried.
            let leftover = std::fs::read_dir(shots_dir(app.handle()))
                .ok()
                .and_then(|d| {
                    d.filter_map(|e| e.ok().map(|e| e.path()))
                        .filter(|p| p.extension().is_some_and(|x| x == "png"))
                        .max()
                });
            set_failed(app.handle(), leftover);

            TrayIconBuilder::with_id("potret")
                .icon_templated(tauri::image::Image::from_bytes(include_bytes!(
                    "../icons/tray.png"
                ))?)
                .tooltip("potret: ⌘⇧2 to capture")
                .menu(&menu)
                .show_menu_on_left_click(true)
                .on_menu_event(|app, event| match event.id().as_ref() {
                    "capture" => capture_and_upload(app),
                    "retry" => retry(app),
                    "settings" => open_settings(app),
                    "quit" => app.exit(0),
                    _ => {}
                })
                .build(app)?;

            if token().is_none() {
                open_settings(app.handle());
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("potret failed to start")
        .run(|_app, event| {
            // Closing the settings window must not quit a menu-bar app.
            if let tauri::RunEvent::ExitRequested { api, code, .. } = event {
                if code.is_none() {
                    api.prevent_exit();
                }
            }
        });
}
