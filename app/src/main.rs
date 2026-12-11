// potret: a menu-bar app. ⌘⇧2 (or "Capture area") freezes every screen under a dim overlay; the
// user drags an area or clicks a window, adjusts it, and uploads it to gambar (link or Markdown on
// the clipboard) or copies the image only. "Capture with macOS tool" is the old `screencapture -i`
// path. If an upload fails the shot is kept in ~/Pictures/potret and "Retry last upload" sends it
// again. "Recent" lists the last five uploads. After selecting an area the page lets the user
// annotate it; the page flattens the marks into a PNG and `act_png` sends that. "Capture in 3 s"
// counts down in the tray title and then freezes the screens as usual.

mod mac;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use potret_core::geometry::{self, Rect, Window};
use potret_core::recent::{Entry, Recent};
use potret_core::style::Style;
use potret_core::{Client, Error as UploadError, DEFAULT_SERVER};
use serde::{Deserialize, Serialize};
use tauri::menu::{IconMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::TrayIconBuilder;
use tauri::{
    AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, WebviewUrl, WebviewWindowBuilder,
};
use tauri_plugin_clipboard_manager::ClipboardExt;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
use tauri_plugin_notification::NotificationExt;

/// Registered globally only while the capture screen is open, so Esc cancels even when macOS has
/// not made an overlay the key window.
const ESCAPE: &str = "Escape";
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
    recent_menu: Mutex<Option<Submenu<tauri::Wry>>>,
    /// The frozen screens while the capture overlay is open.
    session: Mutex<Option<Arc<Session>>>,
    /// Set while the "Capture in 3 s" countdown runs.
    counting: AtomicBool,
    /// Set by an overlay page that handled a global Esc itself (leaving text editing, deselecting).
    escape_handled: AtomicBool,
}

/// One frozen display.
struct Frozen {
    /// Display number as `screencapture -D` counts them, from 1.
    number: usize,
    /// In global points.
    rect: Rect,
    /// Pixels per point.
    scale: f64,
    png: Vec<u8>,
}

/// Everything the overlay windows need until an action or Esc closes them.
struct Session {
    displays: Vec<Frozen>,
    /// On-screen windows at freeze time, front to back, in global points.
    windows: Vec<Window>,
}

impl Session {
    fn display(&self, number: usize) -> Option<&Frozen> {
        self.displays.iter().find(|d| d.number == number)
    }
}

#[derive(Serialize, Deserialize, Default)]
struct Settings {
    server: Option<String>,
    /// Kept as raw JSON and validated by `Style::from_value` whenever it is read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    style: Option<serde_json::Value>,
}

fn read_settings(app: &AppHandle) -> Settings {
    settings_path(app)
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|b| serde_json::from_slice::<Settings>(&b).ok())
        .unwrap_or_default()
}

fn write_settings(app: &AppHandle, s: &Settings) -> Result<(), String> {
    let path = settings_path(app).ok_or("no settings folder")?;
    std::fs::create_dir_all(path.parent().ok_or("no settings folder")?)
        .map_err(|e| e.to_string())?;
    std::fs::write(
        &path,
        serde_json::to_vec_pretty(s).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())
}

fn settings_path(app: &AppHandle) -> Option<PathBuf> {
    app.path()
        .app_config_dir()
        .ok()
        .map(|d| d.join("settings.json"))
}

fn server(app: &AppHandle) -> String {
    read_settings(app)
        .server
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
fn upload(app: &AppHandle, shot: PathBuf, title: &str, as_markdown: bool) {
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
    let png = std::fs::read(&shot).ok();
    match client.upload(&shot, title) {
        Ok(link) => {
            let (text, what) = if as_markdown {
                (geometry::markdown(title, &link.url), "Markdown copied")
            } else {
                (link.url.clone(), "Link copied")
            };
            let _ = app.clipboard().write_text(text);
            let _ = std::fs::remove_file(&shot);
            set_failed(app, None);
            remember(
                app,
                Entry {
                    code: link.code.clone(),
                    url: link.url.clone(),
                    title: title.to_string(),
                },
                png.as_deref(),
            );
            notify(app, what, &link.url);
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

fn capture_native(app: &AppHandle) {
    run_once(app, |app| {
        let (human, file) = stamp();
        let shot = std::env::temp_dir().join(format!("potret-{file}.png"));
        if capture(&shot).is_none() {
            let _ = std::fs::remove_file(&shot);
            return; // cancelled: nothing is uploaded
        }
        upload(app, shot, &format!("Screenshot {human}"), false);
    });
}

fn retry(app: &AppHandle) {
    let Some(shot) = app.state::<State>().failed.lock().unwrap().clone() else {
        return;
    };
    run_once(app, move |app| {
        let (human, _) = stamp();
        upload(app, shot, &format!("Screenshot {human}"), false);
    });
}

// ---- Recent uploads ----

fn data_dir(app: &AppHandle) -> Option<PathBuf> {
    app.path().app_data_dir().ok()
}

fn recent_path(app: &AppHandle) -> Option<PathBuf> {
    data_dir(app).map(|d| d.join("recent.json"))
}

/// A thumbnail file name from an upload code, safe whatever the server sends.
fn thumb_path(app: &AppHandle, code: &str) -> Option<PathBuf> {
    let safe: String = code
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    (!safe.is_empty())
        .then(|| data_dir(app).map(|d| d.join("thumbs").join(format!("{safe}.png"))))?
}

/// Add an upload to the Recent list (public link only) with a 64 px thumbnail of `png`.
fn remember(app: &AppHandle, entry: Entry, png: Option<&[u8]>) {
    let Some(path) = recent_path(app) else { return };
    if let (Some(png), Some(thumb)) = (png, thumb_path(app, &entry.code)) {
        if let Some(bytes) = geometry::decode_png(png)
            .ok()
            .and_then(|i| i.thumbnail(64).to_png().ok())
        {
            if let Some(dir) = thumb.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(thumb, bytes);
        }
    }
    let mut recent = Recent::load(&path);
    for gone in recent.push(entry) {
        if let Some(t) = thumb_path(app, &gone.code) {
            let _ = std::fs::remove_file(t);
        }
    }
    let _ = recent.save(&path);
    refresh_recent(app);
}

/// Rebuild the Recent submenu from `recent.json`.
fn refresh_recent(app: &AppHandle) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        let Some(sub) = handle.state::<State>().recent_menu.lock().unwrap().clone() else {
            return;
        };
        for item in sub.items().unwrap_or_default() {
            let _ = sub.remove(&item);
        }
        let recent = recent_path(&handle)
            .map(|p| Recent::load(&p))
            .unwrap_or_default();
        if recent.entries().is_empty() {
            if let Ok(none) = MenuItem::with_id(
                &handle,
                "recent-none",
                "No uploads yet",
                false,
                None::<&str>,
            ) {
                let _ = sub.append(&none);
            }
        }
        for e in recent.entries() {
            let icon = thumb_path(&handle, &e.code)
                .and_then(|p| std::fs::read(p).ok())
                .and_then(|b| tauri::image::Image::from_bytes(&b).ok());
            if let Ok(item) = IconMenuItem::with_id(
                &handle,
                format!("recent:{}", e.code),
                &e.title,
                true,
                icon,
                None::<&str>,
            ) {
                let _ = sub.append(&item);
            }
        }
    });
}

/// A Recent entry was clicked: copy its link.
fn copy_recent(app: &AppHandle, code: &str) {
    let found = recent_path(app)
        .map(|p| Recent::load(&p))
        .and_then(|r| r.find(code).cloned());
    if let Some(e) = found {
        let _ = app.clipboard().write_text(e.url.clone());
        notify(app, "Link copied", &e.url);
    }
}

// ---- Capture screen ----

/// Freeze every display with one `screencapture -x -D n` each, in parallel.
fn freeze() -> Result<Session, String> {
    let windows = mac::windows();
    let displays = mac::displays();
    if displays.is_empty() {
        return Err("no display found".into());
    }
    let (_, file) = stamp();
    let jobs: Vec<_> = displays
        .into_iter()
        .map(|d| {
            let path = std::env::temp_dir().join(format!("potret-freeze-{file}-{}.png", d.number));
            std::thread::spawn(move || {
                let ok = Command::new("/usr/sbin/screencapture")
                    .args(["-x", "-t", "png", "-D", &d.number.to_string()])
                    .arg(&path)
                    .status()
                    .is_ok_and(|s| s.success());
                let png = ok.then(|| std::fs::read(&path).ok()).flatten();
                let _ = std::fs::remove_file(&path);
                // The PNG's width (IHDR, bytes 16..20) over the display's width in points.
                let scale = png
                    .as_ref()
                    .filter(|p| p.len() > 24 && d.rect.w > 0.0)
                    .map(|p| {
                        f64::from(u32::from_be_bytes([p[16], p[17], p[18], p[19]])) / d.rect.w
                    });
                png.zip(scale).map(|(png, scale)| Frozen {
                    number: d.number,
                    rect: d.rect,
                    scale,
                    png,
                })
            })
        })
        .collect();
    let frozen: Vec<Frozen> = jobs
        .into_iter()
        .filter_map(|j| j.join().ok().flatten())
        .collect();
    if frozen.is_empty() {
        return Err("macOS would not capture the screen; check Screen Recording permission".into());
    }
    Ok(Session {
        displays: frozen,
        windows,
    })
}

/// Close the overlays, drop the frozen screens and allow the next capture.
fn end_session(app: &AppHandle) -> Option<Arc<Session>> {
    // Fails harmlessly when Esc is not registered (a second call, or no session).
    let _ = app.global_shortcut().unregister(ESCAPE);
    let session = app.state::<State>().session.lock().unwrap().take();
    for (label, w) in app.webview_windows() {
        if label.starts_with("overlay-") {
            let _ = w.destroy();
        }
    }
    app.state::<State>().busy.store(false, Ordering::SeqCst);
    session
}

fn start_overlay(app: &AppHandle) {
    if app.state::<State>().busy.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || match freeze() {
        Ok(session) => {
            *app.state::<State>().session.lock().unwrap() = Some(Arc::new(session));
            let handle = app.clone();
            let _ = app.run_on_main_thread(move || {
                if let Err(e) = open_overlays(&handle) {
                    notify(&handle, "Capture failed", &e.to_string());
                    end_session(&handle);
                }
            });
        }
        Err(why) => {
            notify(&app, "Capture failed", &why);
            app.state::<State>().busy.store(false, Ordering::SeqCst);
        }
    });
}

/// Global Esc while the capture screen is open: ask the overlay pages first (one may be editing
/// text or have a mark selected), and cancel when none answers within 150 ms.
fn escape_pressed(app: &AppHandle) {
    if app.state::<State>().session.lock().unwrap().is_none() {
        return;
    }
    let app = app.clone();
    // Not on the shortcut plugin's own thread: cancelling unregisters the shortcut.
    std::thread::spawn(move || {
        app.state::<State>()
            .escape_handled
            .store(false, Ordering::SeqCst);
        let _ = app.emit("potret-escape", ());
        std::thread::sleep(std::time::Duration::from_millis(150));
        if !app.state::<State>().escape_handled.load(Ordering::SeqCst) {
            end_session(&app);
        }
    });
}

/// One borderless window per frozen display, covering it exactly. Main thread only.
fn open_overlays(app: &AppHandle) -> tauri::Result<()> {
    let session = app.state::<State>().session.lock().unwrap().clone();
    let Some(session) = session else {
        return Ok(());
    };
    let cursor = mac::cursor();
    let mut windows = Vec::new();
    let mut key = None;
    for d in &session.displays {
        let r = d.rect;
        let label = format!("overlay-{}", d.number);
        // Hidden until it has its Space behaviour and level, so a full-screen app's Space is not left.
        let w = WebviewWindowBuilder::new(app, &label, WebviewUrl::App("overlay.html".into()))
            .title("potret capture")
            .decorations(false)
            .resizable(false)
            .shadow(false)
            .skip_taskbar(true)
            .always_on_top(true)
            .visible(false)
            .position(r.x, r.y)
            .inner_size(r.w, r.h)
            .focused(false)
            .build()?;
        // Pin the frame again now that the window knows its screen.
        let _ = w.set_position(LogicalPosition::new(r.x, r.y));
        let _ = w.set_size(LogicalSize::new(r.w, r.h));
        mac::prepare_overlay(&w);
        if cursor.is_some_and(|(x, y)| r.contains(x, y)) || key.is_none() {
            key = Some(windows.len());
        }
        windows.push(w);
    }
    for w in &windows {
        mac::order_front(w);
    }
    if let Some(w) = key.and_then(|i| windows.get(i)) {
        mac::make_key(w);
    }
    let handle = app.clone();
    if app
        .global_shortcut()
        .on_shortcut(ESCAPE, move |_, _, event| {
            if event.state == ShortcutState::Pressed {
                escape_pressed(&handle);
            }
        })
        .is_err()
    {
        // Without the global key, Esc still works once the overlay has focus.
        notify(app, "potret", "Esc may need a click first.");
    }
    Ok(())
}

/// Serve `potret://shot/<n>`: display n's frozen PNG, from memory.
fn serve_shot(
    app: &AppHandle,
    request: tauri::http::Request<Vec<u8>>,
    responder: tauri::UriSchemeResponder,
) {
    let number = request
        .uri()
        .path()
        .trim_start_matches('/')
        .parse::<usize>()
        .ok();
    let png = number.and_then(|n| {
        let session = app.state::<State>().session.lock().unwrap().clone()?;
        session.display(n).map(|d| d.png.clone())
    });
    let response = match png {
        Some(png) => tauri::http::Response::builder()
            .header("Content-Type", "image/png")
            .header("Cache-Control", "no-store")
            .header("Access-Control-Allow-Origin", "*")
            .body(png),
        None => tauri::http::Response::builder()
            .status(404)
            .body(Vec::new()),
    };
    if let Ok(r) = response {
        responder.respond(r);
    }
}

#[derive(Serialize)]
struct Point {
    x: f64,
    y: f64,
}

#[derive(Serialize)]
struct OverlayInfo {
    number: usize,
    shot: String,
    /// The display's size in points.
    w: f64,
    h: f64,
    /// The pointer, relative to this display, when it is on it.
    cursor: Option<Point>,
}

fn overlay_number(window: &tauri::WebviewWindow) -> Option<usize> {
    window.label().strip_prefix("overlay-")?.parse().ok()
}

fn current_session(app: &AppHandle) -> Option<Arc<Session>> {
    app.state::<State>().session.lock().unwrap().clone()
}

#[tauri::command]
fn overlay_info(app: AppHandle, window: tauri::WebviewWindow) -> Result<OverlayInfo, String> {
    let number = overlay_number(&window).ok_or("not a capture window")?;
    let session = current_session(&app).ok_or("no capture in progress")?;
    let d = session.display(number).ok_or("unknown display")?;
    let cursor = mac::cursor()
        .filter(|&(x, y)| d.rect.contains(x, y))
        .map(|(x, y)| Point {
            x: x - d.rect.x,
            y: y - d.rect.y,
        });
    Ok(OverlayInfo {
        number,
        shot: format!("potret://shot/{number}"),
        w: d.rect.w,
        h: d.rect.h,
        cursor,
    })
}

/// The frontmost window under a point of display `display`, clipped to that display and in
/// display-relative points.
#[tauri::command]
fn window_at(app: AppHandle, display: usize, x: f64, y: f64) -> Option<Rect> {
    let session = current_session(&app)?;
    let d = session.display(display)?;
    let w = geometry::hit_test(&session.windows, d.rect.x + x, d.rect.y + y)?;
    let x0 = w.rect.x.max(d.rect.x);
    let y0 = w.rect.y.max(d.rect.y);
    let x1 = (w.rect.x + w.rect.w).min(d.rect.x + d.rect.w);
    let y1 = (w.rect.y + w.rect.h).min(d.rect.y + d.rect.h);
    Some(Rect::new(x0 - d.rect.x, y0 - d.rect.y, x1 - x0, y1 - y0))
}

#[tauri::command]
fn focus_display(window: tauri::WebviewWindow) {
    let _ = window.set_focus();
}

/// An overlay page handled a global Esc itself; do not cancel the capture.
#[tauri::command]
fn escape_handled(app: AppHandle) {
    app.state::<State>()
        .escape_handled
        .store(true, Ordering::SeqCst);
}

#[tauri::command]
fn cancel(app: AppHandle) {
    end_session(&app);
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Action {
    Upload,
    Copy,
    Markdown,
}

/// The user chose an action for `rect` (points, relative to `display`).
#[tauri::command]
fn act(app: AppHandle, display: usize, rect: Rect, action: Action) {
    let Some(session) = end_session(&app) else {
        return;
    };
    // `end_session` freed the next capture; hold it again until this action is done.
    app.state::<State>().busy.store(true, Ordering::SeqCst);
    std::thread::spawn(move || {
        finish(&app, &session, display, rect, action);
        app.state::<State>().busy.store(false, Ordering::SeqCst);
    });
}

fn finish(app: &AppHandle, session: &Session, display: usize, rect: Rect, action: Action) {
    let Some(d) = session.display(display) else {
        return;
    };
    match geometry::crop_png(&d.png, rect, d.scale) {
        Ok(image) => deliver(app, action, Picture::Pixels(image)),
        Err(e) => notify(app, "Capture failed", &e.to_string()),
    }
}

/// The finished image, either as pixels (the Rust crop) or as PNG bytes (flattened by the page).
enum Picture {
    Pixels(geometry::Image),
    Png(Vec<u8>),
}

/// Copy or upload a finished image. Shared by the plain crop and the annotated image.
fn deliver(app: &AppHandle, action: Action, picture: Picture) {
    match action {
        Action::Copy => {
            let image = match picture {
                Picture::Pixels(i) => i,
                Picture::Png(p) => match geometry::decode_png(&p) {
                    Ok(i) => i,
                    Err(e) => return notify(app, "Capture failed", &e.to_string()),
                },
            };
            let rgba = tauri::image::Image::new_owned(image.rgba, image.width, image.height);
            match app.clipboard().write_image(&rgba) {
                Ok(()) => notify(app, "Image copied", "Nothing was uploaded."),
                Err(e) => notify(app, "Copy failed", &e.to_string()),
            }
        }
        Action::Upload | Action::Markdown => {
            let png = match picture {
                Picture::Png(p) => p,
                Picture::Pixels(i) => match i.to_png() {
                    Ok(p) => p,
                    Err(e) => return notify(app, "Capture failed", &e.to_string()),
                },
            };
            let (human, file) = stamp();
            let shot = std::env::temp_dir().join(format!("potret-{file}.png"));
            if let Err(e) = std::fs::write(&shot, png) {
                return notify(app, "Capture failed", &e.kind().to_string());
            }
            upload(
                app,
                shot,
                &format!("Screenshot {human}"),
                matches!(action, Action::Markdown),
            );
        }
    }
}

/// The user chose an action for an annotated image the page flattened itself. The request body is
/// the raw PNG; the `display` and `action` headers say where it came from and what to do.
#[tauri::command]
fn act_png(app: AppHandle, request: tauri::ipc::Request<'_>) -> Result<(), String> {
    let header = |name: &str| {
        request
            .headers()
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string)
    };
    let action = match header("action").as_deref() {
        Some("upload") => Action::Upload,
        Some("copy") => Action::Copy,
        Some("markdown") => Action::Markdown,
        _ => return Err("unknown action".into()),
    };
    let display: usize = header("display")
        .and_then(|d| d.parse().ok())
        .ok_or("unknown display")?;
    let tauri::ipc::InvokeBody::Raw(png) = request.body() else {
        return Err("expected PNG bytes".into());
    };
    let png = png.clone();
    let session = end_session(&app).ok_or("no capture in progress")?;
    if session.display(display).is_none() {
        return Err("unknown display".into());
    }
    drop(session);
    app.state::<State>().busy.store(true, Ordering::SeqCst);
    std::thread::spawn(move || {
        deliver(&app, action, Picture::Png(png));
        app.state::<State>().busy.store(false, Ordering::SeqCst);
    });
    Ok(())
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
    let mut s = read_settings(&app);
    s.server = Some(server.trim().trim_end_matches('/').to_string());
    write_settings(&app, &s)?;
    if let Some(t) = token
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
    {
        keychain()?.set_password(&t).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// The annotation style last used (validated; red, 4 pt, outlined when nothing valid is saved).
#[tauri::command]
fn get_style(app: AppHandle) -> Style {
    Style::from_value(read_settings(&app).style.as_ref())
}

#[tauri::command]
fn save_style(app: AppHandle, colour: String, size: u32, filled: bool) -> Result<(), String> {
    let mut s = read_settings(&app);
    let style = Style::checked(&colour, size, filled);
    s.style = Some(serde_json::to_value(style).map_err(|e| e.to_string())?);
    write_settings(&app, &s)
}

/// Count 3, 2, 1 in the tray title, then freeze the screens as ⌘⇧2 does.
fn capture_in_3s(app: &AppHandle) {
    if app.state::<State>().counting.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        for n in ["3", "2", "1"] {
            set_tray_title(&app, Some(n));
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
        set_tray_title(&app, None);
        app.state::<State>().counting.store(false, Ordering::SeqCst);
        start_overlay(&app);
    });
}

fn set_tray_title(app: &AppHandle, title: Option<&'static str>) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(tray) = handle.tray_by_id("potret") {
            let _ = tray.set_title(title);
        }
    });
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
                        start_overlay(app);
                    }
                })
                .build(),
        )
        .register_asynchronous_uri_scheme_protocol("potret", |ctx, request, responder| {
            serve_shot(ctx.app_handle(), request, responder);
        })
        .manage(State::default())
        .invoke_handler(tauri::generate_handler![
            get_settings,
            save_settings,
            test_connection,
            overlay_info,
            window_at,
            focus_display,
            cancel,
            escape_handled,
            act,
            act_png,
            get_style,
            save_style
        ])
        .setup(|app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);

            let capture = MenuItem::with_id(app, "capture", "Capture area", true, Some(SHORTCUT))?;
            let delayed =
                MenuItem::with_id(app, "capture-3s", "Capture in 3 s", true, None::<&str>)?;
            let native = MenuItem::with_id(
                app,
                "capture-native",
                "Capture with macOS tool",
                true,
                None::<&str>,
            )?;
            let retry_item =
                MenuItem::with_id(app, "retry", "Retry last upload", false, None::<&str>)?;
            let recent_menu = Submenu::with_id(app, "recent", "Recent", true)?;
            *app.state::<State>().recent_menu.lock().unwrap() = Some(recent_menu.clone());
            refresh_recent(app.handle());
            let settings = MenuItem::with_id(app, "settings", "Settings…", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Quit potret", true, None::<&str>)?;
            let sep = PredefinedMenuItem::separator(app)?;
            let menu = Menu::with_items(
                app,
                &[
                    &capture,
                    &delayed,
                    &native,
                    &retry_item,
                    &recent_menu,
                    &sep,
                    &settings,
                    &quit,
                ],
            )?;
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
                    "capture" => start_overlay(app),
                    "capture-3s" => capture_in_3s(app),
                    "capture-native" => capture_native(app),
                    "retry" => retry(app),
                    id if id.starts_with("recent:") => copy_recent(app, &id["recent:".len()..]),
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
