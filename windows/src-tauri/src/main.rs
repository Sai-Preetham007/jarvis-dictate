//! Jarvis Dictate for Windows: the tray app. The dictation itself runs on its own thread
//! (`dictation`); this file is the Tauri side: tray icon and menu, the Settings and Welcome
//! windows, the overlay window, and the commands the pages call.

// No console window in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod diagnostics;
mod dictation;
mod logs;
mod mic_meter;
mod selftest;
mod settings;
mod tester;
mod tray_icons;

use dictation::{Command, OverlayView, TrayView, Ui};
use logs::log;
use serde::Serialize;
use settings::{settings_path, AppSettings};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Manager, RunEvent, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt};
use tray_icons::TrayLook;

const VERSION: &str = env!("CARGO_PKG_VERSION");
const TRAY_ICON: &[u8] = include_bytes!("../icons/32x32.png");

struct AppState {
    tx: Mutex<Sender<Command>>,
    settings: Mutex<AppSettings>,
    engine_status: Arc<Mutex<String>>,
    /// Running while the welcome guide shows its microphone page.
    mic_meter: Mutex<Option<mic_meter::MicMeter>>,
}

impl AppState {
    fn send(&self, cmd: Command) {
        if let Ok(tx) = self.tx.lock() {
            let _ = tx.send(cmd);
        }
    }
}

// ------------------------------------------------------------------ commands for the pages

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct HotkeyOption {
    id: String,
    title: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SettingsPage {
    settings: AppSettings,
    launch_at_login: bool,
    hotkeys: Vec<HotkeyOption>,
    silence_choices: Vec<f64>,
    version: String,
    engine_status: String,
    mic_blocked: bool,
    mic_message: String,
    /// The installer ships only Parakeet; the choice is greyed out without the files.
    moonshine_installed: bool,
}

#[tauri::command]
fn get_settings(app: AppHandle, state: tauri::State<'_, AppState>) -> SettingsPage {
    let settings = state.settings.lock().map(|s| s.clone()).unwrap_or_default();
    let (mic_blocked, mic_message) = mic_access();
    SettingsPage {
        settings,
        launch_at_login: app.autolaunch().is_enabled().unwrap_or(false),
        hotkeys: jarvis_win::hotkey::HotkeyChoice::all()
            .into_iter()
            .map(|c| HotkeyOption {
                id: c.id(),
                title: c.title(),
            })
            .collect(),
        silence_choices: settings::SILENCE_CHOICES.to_vec(),
        version: VERSION.into(),
        engine_status: state
            .engine_status
            .lock()
            .map(|s| s.clone())
            .unwrap_or_default(),
        mic_blocked,
        mic_message,
        moonshine_installed: settings::moonshine_installed(),
    }
}

#[tauri::command]
fn save_settings(
    app: AppHandle,
    state: tauri::State<'_, AppState>,
    settings: AppSettings,
    launch_at_login: bool,
) -> Result<(), String> {
    let mut settings = settings
        .normalized()
        .with_installed_engine(settings::moonshine_installed());
    // A page opened earlier holds an older copy: never un-finish the welcome guide.
    settings.onboarding_done |= state
        .settings
        .lock()
        .map(|s| s.onboarding_done)
        .unwrap_or(false);
    settings
        .save(&settings_path())
        .map_err(|e| format!("Couldn't save the settings: {e}"))?;
    let autostart = app.autolaunch();
    let was = autostart.is_enabled().unwrap_or(false);
    if launch_at_login != was {
        let r = if launch_at_login {
            autostart.enable()
        } else {
            autostart.disable()
        };
        r.map_err(|e| format!("Couldn't change \"Open at login\": {e}"))?;
        log(&format!("open at login: {launch_at_login}"));
    }
    if let Ok(mut s) = state.settings.lock() {
        *s = settings.clone();
    }
    state.send(Command::Apply(settings));
    Ok(())
}

#[tauri::command]
fn open_mic_settings() {
    #[cfg(windows)]
    jarvis_win::mic_privacy::open_settings();
}

#[tauri::command]
fn open_welcome(app: AppHandle) {
    open_page(&app, "welcome");
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MicStatus {
    blocked: bool,
    message: String,
    /// The default microphone's name, or empty when there is none.
    device: String,
}

/// Polled every second by the welcome guide's microphone page. `async`: listing the devices
/// can be slow (Bluetooth headsets), so it stays off the UI thread.
#[tauri::command(async)]
fn mic_status() -> MicStatus {
    let (blocked, message) = mic_access();
    #[cfg(windows)]
    let device = jarvis_win::audio::default_input_name().unwrap_or_default();
    #[cfg(not(windows))]
    let device = String::new();
    MicStatus {
        blocked,
        message,
        device,
    }
}

/// Which page of the welcome guide is showing (`welcome`, `mic`, `try`, `voice`, `done`):
/// the mic meter runs only on `mic`, and dictation may type into the guide only on `try`.
#[tauri::command]
fn welcome_page(app: AppHandle, state: tauri::State<'_, AppState>, page: String) {
    log(&format!("welcome page: {page}"));
    if let Ok(mut meter) = state.mic_meter.lock() {
        if page == "mic" {
            if meter.is_none() {
                *meter = Some(mic_meter::MicMeter::start(app.clone()));
            }
        } else {
            *meter = None;
        }
    }
    allow_typing_into_guide(&app, page == "try");
}

fn allow_typing_into_guide(app: &AppHandle, allow: bool) {
    #[cfg(windows)]
    jarvis_win::window::set_typable_own_window(
        allow
            .then(|| app.get_webview_window("welcome").and_then(|w| hwnd(&w)))
            .flatten(),
    );
    #[cfg(not(windows))]
    let _ = (app, allow);
}

/// The guide was closed (finished or not: it stays in the tray menu): stop the mic check and
/// don't show it again at start.
fn welcome_closed(app: &AppHandle) {
    let state = app.state::<AppState>();
    if let Ok(mut meter) = state.mic_meter.lock() {
        *meter = None;
    }
    allow_typing_into_guide(app, false);
    let Ok(mut settings) = state.settings.lock() else {
        return;
    };
    if !settings.onboarding_done {
        settings.onboarding_done = true;
        match settings.save(&settings_path()) {
            Ok(()) => log("welcome guide done"),
            Err(e) => log(&format!("couldn't save the settings: {e}")),
        }
    }
}

/// Writes the tester report to the Desktop and returns its path.
fn save_test_report_now(app: &AppHandle, state: &AppState) -> Result<String, String> {
    let settings = state.settings.lock().map(|s| s.clone()).unwrap_or_default();
    let records = tester::read_all(&tester::records_path(&settings::data_dir()));
    let perf = tester::PERF.lock().map(|p| p.clone()).unwrap_or_default();
    let ram = jarvis_engine::peak_working_set_bytes().map(|b| b as f64 / 1e6);
    let text = tester::render(
        VERSION,
        settings.tester_report,
        &perf,
        ram,
        &diagnostics_text(app, state),
        &records,
    );
    let dir = app
        .path()
        .desktop_dir()
        .unwrap_or_else(|_| settings::data_dir());
    let path = dir.join("Jarvis-test-report.txt");
    std::fs::write(&path, text).map_err(|e| format!("Couldn't save the report: {e}"))?;
    log(&format!("test report saved ({} dictations)", records.len()));
    state.send(Command::Notice(
        "Test report saved to your Desktop: Jarvis-test-report.txt".into(),
    ));
    Ok(path.display().to_string())
}

#[tauri::command]
fn save_test_report(app: AppHandle, state: tauri::State<'_, AppState>) -> Result<String, String> {
    save_test_report_now(&app, &state)
}

/// Deletes the recorded dictations (the Settings button).
#[tauri::command]
fn clear_test_report() -> Result<(), String> {
    let p = tester::records_path(&settings::data_dir());
    match std::fs::remove_file(p) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

#[tauri::command]
fn copy_diagnostics(app: AppHandle, state: tauri::State<'_, AppState>) -> Result<(), String> {
    copy_diagnostics_now(&app, &state)
}

fn mic_access() -> (bool, String) {
    #[cfg(windows)]
    {
        let a = jarvis_win::mic_privacy::check();
        (a.is_blocked(), a.message().to_string())
    }
    #[cfg(not(windows))]
    {
        (
            false,
            "Microphone access is checked on Windows only.".to_string(),
        )
    }
}

fn diagnostics_text(app: &AppHandle, state: &AppState) -> String {
    let settings = state.settings.lock().map(|s| s.clone()).unwrap_or_default();
    #[cfg(windows)]
    let (microphones, default_microphone) = (
        jarvis_win::audio::input_device_names(),
        jarvis_win::audio::default_input_name(),
    );
    #[cfg(not(windows))]
    let (microphones, default_microphone) = (Vec::new(), None);
    let d = diagnostics::Diagnostics {
        version: VERSION.into(),
        settings_json: serde_json::to_string_pretty(&settings).unwrap_or_default(),
        launch_at_login: app.autolaunch().is_enabled().ok(),
        system: jarvis_engine::system_info(),
        engine: state
            .engine_status
            .lock()
            .map(|s| s.clone())
            .unwrap_or_default(),
        microphones,
        default_microphone,
        mic_access: mic_access().1,
        log_lines: logs::tail(diagnostics::LOG_LINES),
    };
    d.render()
}

fn copy_diagnostics_now(app: &AppHandle, state: &AppState) -> Result<(), String> {
    let text = diagnostics_text(app, state);
    #[cfg(windows)]
    jarvis_win::inject::copy_text(&text).map_err(|e| e.to_string())?;
    #[cfg(not(windows))]
    println!("{text}");
    log("diagnostics copied");
    state.send(Command::Notice(
        "Diagnostics copied. Paste them into your message.".into(),
    ));
    Ok(())
}

// ------------------------------------------------------------------ windows

fn open_page(app: &AppHandle, label: &str) {
    if let Some(w) = app.get_webview_window(label) {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        return;
    }
    let (url, title, w, h) = match label {
        "settings" => ("settings.html", "Jarvis Dictate Settings", 600.0, 720.0),
        _ => ("welcome.html", "Welcome to Jarvis Dictate", 780.0, 600.0),
    };
    let built = WebviewWindowBuilder::new(app, label, WebviewUrl::App(url.into()))
        .title(title)
        .inner_size(w, h)
        .resizable(false)
        .maximizable(false)
        .center()
        .build();
    match built {
        Ok(w) if label == "welcome" => {
            let app = app.clone();
            w.on_window_event(move |e| {
                if matches!(e, tauri::WindowEvent::Destroyed) {
                    welcome_closed(&app);
                }
            });
        }
        Ok(_) => {}
        Err(e) => log(&format!("couldn't open {label}: {e}")),
    }
}

/// Native handle of a window, as `isize`.
#[cfg(windows)]
fn hwnd(w: &tauri::WebviewWindow) -> Option<isize> {
    w.hwnd().ok().map(|h| h.0 as isize)
}

fn setup_overlay(app: &AppHandle) {
    let Some(w) = app.get_webview_window("overlay") else {
        return;
    };
    let _ = w.set_ignore_cursor_events(true);
    #[cfg(windows)]
    if let Some(h) = hwnd(&w) {
        jarvis_win::window::make_overlay(h);
    }
}

/// Bottom centre of the screen the mouse is on, 48 px above the taskbar (physical pixels).
fn place_overlay(app: &AppHandle, w: &tauri::WebviewWindow) {
    let monitor = app
        .cursor_position()
        .ok()
        .and_then(|p| app.monitor_from_point(p.x, p.y).ok().flatten())
        .or_else(|| app.primary_monitor().ok().flatten());
    let (Some(m), Ok(size)) = (monitor, w.outer_size()) else {
        return;
    };
    let area = m.work_area();
    let margin = (48.0 * m.scale_factor()) as i32;
    let x = area.position.x + (area.size.width as i32 - size.width as i32) / 2;
    let y = area.position.y + area.size.height as i32 - size.height as i32 - margin;
    let _ = w.set_position(tauri::PhysicalPosition::new(x, y));
}

// ------------------------------------------------------------------ the UI the dictation thread drives

struct TauriUi {
    app: AppHandle,
    icons: Vec<(TrayLook, Image<'static>)>,
    header: MenuItem<tauri::Wry>,
    toggle: MenuItem<tauri::Wry>,
    shown: Arc<Mutex<bool>>,
}

impl Ui for TauriUi {
    fn overlay(&self, view: &OverlayView) {
        let _ = self.app.emit_to("overlay", "overlay", view);
        let visible = view.visible;
        let Ok(mut shown) = self.shown.lock() else {
            return;
        };
        if *shown == visible {
            return;
        }
        *shown = visible;
        let app = self.app.clone();
        let _ = self.app.run_on_main_thread(move || {
            let Some(w) = app.get_webview_window("overlay") else {
                return;
            };
            if visible {
                place_overlay(&app, &w);
                #[cfg(windows)]
                if let Some(h) = hwnd(&w) {
                    jarvis_win::window::show_no_activate(h);
                }
                #[cfg(not(windows))]
                let _ = w.show();
            } else {
                #[cfg(windows)]
                if let Some(h) = hwnd(&w) {
                    jarvis_win::window::hide(h);
                }
                #[cfg(not(windows))]
                let _ = w.hide();
            }
        });
    }

    fn tray(&self, view: &TrayView) {
        if let Some(tray) = self.app.tray_by_id("main") {
            if let Some((_, icon)) = self.icons.iter().find(|(l, _)| *l == view.look) {
                let _ = tray.set_icon(Some(icon.clone()));
            }
            let _ = tray.set_tooltip(Some(format!("Jarvis Dictate: {}", view.header)));
        }
        let _ = self.header.set_text(&view.header);
        let _ = self.toggle.set_text(if view.active {
            "Stop Dictation"
        } else {
            "Start Dictation"
        });
    }
}

fn tray_icons() -> Vec<(TrayLook, Image<'static>)> {
    let Ok(base) = Image::from_bytes(TRAY_ICON) else {
        return Vec::new();
    };
    [TrayLook::Idle, TrayLook::Listening, TrayLook::Dictating]
        .into_iter()
        .map(|look| {
            let mut rgba = base.rgba().to_vec();
            tray_icons::apply(&mut rgba, base.width(), base.height(), look);
            (look, Image::new_owned(rgba, base.width(), base.height()))
        })
        .collect()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let smoke = args.iter().any(|a| a == "--smoke");
    let data = settings::data_dir();
    let _ = logs::init(&data.join("logs"));
    log(&format!("Jarvis Dictate {VERSION} starting"));
    // Before anything of the UI: no tray, no single instance, no windows.
    if let Some(i) = args.iter().position(|a| a == "--self-test") {
        std::process::exit(selftest::run(args.get(i + 1).map(std::path::PathBuf::from)));
    }
    let settings =
        AppSettings::load(&settings_path()).with_installed_engine(settings::moonshine_installed());

    tauri::Builder::default()
        // First: a second launch just opens Settings in the running app.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            open_page(app, "settings");
        }))
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            Some(vec!["--autostart"]),
        ))
        .invoke_handler(tauri::generate_handler![
            get_settings,
            save_settings,
            open_mic_settings,
            open_welcome,
            mic_status,
            welcome_page,
            save_test_report,
            clear_test_report,
            copy_diagnostics
        ])
        .setup(move |app| {
            let handle = app.handle().clone();
            setup_overlay(&handle);

            let header = MenuItem::with_id(app, "header", "Getting ready…", false, None::<&str>)?;
            let toggle = MenuItem::with_id(app, "toggle", "Start Dictation", true, None::<&str>)?;
            let open_settings =
                MenuItem::with_id(app, "settings", "Settings…", true, None::<&str>)?;
            let welcome = MenuItem::with_id(app, "welcome", "Welcome Guide…", true, None::<&str>)?;
            let diagnostics =
                MenuItem::with_id(app, "diagnostics", "Copy Diagnostics", true, None::<&str>)?;
            let report = MenuItem::with_id(app, "report", "Save Test Report", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Quit Jarvis", true, None::<&str>)?;
            let menu = Menu::with_items(
                app,
                &[
                    &header,
                    &toggle,
                    &PredefinedMenuItem::separator(app)?,
                    &open_settings,
                    &welcome,
                    &diagnostics,
                    &report,
                    &PredefinedMenuItem::separator(app)?,
                    &quit,
                ],
            )?;
            let icons = tray_icons();
            let first = icons
                .iter()
                .find(|(l, _)| *l == TrayLook::Idle)
                .map(|(_, i)| i.clone())
                .or_else(|| app.default_window_icon().cloned());
            let mut tray = TrayIconBuilder::with_id("main")
                .tooltip("Jarvis Dictate")
                .menu(&menu)
                .show_menu_on_left_click(true)
                .on_menu_event(|app, e| {
                    let state = app.state::<AppState>();
                    match e.id().as_ref() {
                        "toggle" => state.send(Command::Toggle),
                        "settings" => open_page(app, "settings"),
                        "welcome" => open_page(app, "welcome"),
                        "report" => {
                            if let Err(err) = save_test_report_now(app, &state) {
                                log(&format!("test report: {err}"));
                            }
                        }
                        "diagnostics" => {
                            if let Err(err) = copy_diagnostics_now(app, &state) {
                                log(&format!("diagnostics: {err}"));
                            }
                        }
                        "quit" => {
                            state.send(Command::Quit);
                            log("quit");
                            app.exit(0);
                        }
                        _ => {}
                    }
                });
            if let Some(icon) = first {
                tray = tray.icon(icon);
            }
            tray.build(app)?;

            let engine_status = Arc::new(Mutex::new("loading".to_string()));
            let ui = TauriUi {
                app: handle.clone(),
                icons,
                header,
                toggle,
                shown: Arc::new(Mutex::new(false)),
            };
            let tx = dictation::spawn(ui, settings.clone(), Arc::clone(&engine_status));
            app.manage(AppState {
                tx: Mutex::new(tx),
                settings: Mutex::new(settings.clone()),
                engine_status,
                mic_meter: Mutex::new(None),
            });
            log("tray ready");
            if !settings.onboarding_done {
                open_page(&handle, "welcome");
            }

            if smoke {
                // CI: start everything, wait, quit cleanly.
                let h = handle.clone();
                std::thread::spawn(move || {
                    use std::time::Duration;
                    std::thread::sleep(Duration::from_secs(8));
                    // Walk through the welcome guide (opened because this is a first launch)
                    // so the page's scripts and commands are exercised in the real webview.
                    for page in ["mic", "try", "voice", "done"] {
                        if let Some(w) = h.get_webview_window("welcome") {
                            let _ = w.eval(format!("window.jarvisGoTo('{page}')"));
                        }
                        std::thread::sleep(Duration::from_millis(1500));
                    }
                    if let Some(w) = h.get_webview_window("welcome") {
                        let _ = w.close();
                    }
                    std::thread::sleep(Duration::from_secs(2));
                    let engine = h
                        .state::<AppState>()
                        .engine_status
                        .lock()
                        .map(|s| s.clone())
                        .unwrap_or_default();
                    if let Err(e) = save_test_report_now(&h, &h.state::<AppState>()) {
                        log(&format!("test report: {e}"));
                    }
                    log(&format!("smoke test done (engine: {engine})"));
                    h.state::<AppState>().send(Command::Quit);
                    h.exit(0);
                });
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building Jarvis Dictate")
        .run(|_app, event| {
            // Closing Settings or the guide must not quit the tray app.
            if let RunEvent::ExitRequested { api, code, .. } = event {
                if code.is_none() {
                    api.prevent_exit();
                }
            }
        });
}
