mod phase;

use std::sync::mpsc::{self, Sender};
use std::sync::Mutex;
use std::thread;
use std::time::Duration;

use phase::PhaseWindows;
use platform_macos::{
    exit_now, handle_json, listen_hotkey, set_cancel_hotkey, window_role, DesktopShell,
    HotKeyEvent, DEFAULT_SHORTCUT,
};
use tauri::{AppHandle, Manager, PhysicalPosition};
use voice_core::SystemClock;

struct AppState {
    shell: Mutex<DesktopShell<SystemClock>>,
}

static HOTKEY_TX: Mutex<Option<Sender<HotKeyEvent>>> = Mutex::new(None);
static WINDOWS: PhaseWindows = PhaseWindows::new();

#[tauri::command]
fn dispatch(window: tauri::Window, state: tauri::State<AppState>, body: String) -> String {
    let Some(role) = window_role(window.label()) else {
        return denied();
    };
    let Ok(mut shell) = state.shell.lock() else {
        return denied();
    };
    let before = shell.shortcut().to_string();
    let response = handle_json(&mut shell, role, &body);
    let after = shell.shortcut().to_string();
    let changed = WINDOWS.request(shell.phase_name());
    drop(shell);
    if before != after {
        start_shortcut(window.app_handle(), &after);
    }
    if changed {
        sync_windows(window.app_handle());
    }
    response
}

/// Call without holding the shell lock. The result is shown on Home when macOS refuses.
fn start_shortcut(app: &AppHandle, binding: &str) {
    let sender = HOTKEY_TX.lock().ok().and_then(|slot| slot.clone());
    let active = sender.is_some_and(|tx| listen_hotkey(binding, tx));
    if let Some(state) = app.try_state::<AppState>() {
        if let Ok(mut shell) = state.shell.lock() {
            shell.set_shortcut_active(active);
        }
    }
}

/// A model that is still loaded makes the normal exit abort. Settings are already on disk.
fn close_models(app: &AppHandle) {
    let closed = app.try_state::<AppState>().is_some_and(|state| {
        state
            .shell
            .lock()
            .is_ok_and(|mut shell| shell.close_models(Duration::from_secs(2)))
    });
    if !closed {
        exit_now();
    }
}

fn host_data_dir() -> Option<std::path::PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(std::path::PathBuf::from(home).join("Library/Application Support/com.voxdraft.desktop"))
}

fn denied() -> String {
    serde_json::json!({
        "v": 1,
        "code": "PERMISSION_DENIED",
        "recovery": "guidance"
    })
    .to_string()
}

/// Call without holding the shell lock, after `WINDOWS.request` reports a change.
fn sync_windows(app: &AppHandle) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || WINDOWS.apply(|phase| show_phase(&handle, phase)));
}

fn show_phase(app: &AppHandle, phase: &str) {
    let _ = set_cancel_hotkey(phase == "recording");
    if let Some(overlay) = app.get_webview_window("overlay") {
        if phase == "recording" || phase == "decoding" {
            place_overlay(&overlay);
            let _ = overlay.show();
        } else {
            let _ = overlay.hide();
        }
    }
    if let Some(review) = app.get_webview_window("review") {
        if phase == "reviewing" {
            let _ = review.show();
            let _ = review.set_focus();
        } else {
            let _ = review.hide();
        }
    }
}

fn place_overlay(overlay: &tauri::WebviewWindow) {
    let Ok(Some(monitor)) = overlay.current_monitor() else {
        return;
    };
    let scale = monitor.scale_factor();
    let size = monitor.size();
    let width = 300.0 * scale;
    let height = 48.0 * scale;
    let x = ((size.width as f64) - width) / 2.0;
    let y = (size.height as f64) - height - (48.0 * scale);
    let _ = overlay.set_position(PhysicalPosition::new(x.max(0.0), y.max(0.0)));
}

fn poll_session(app: AppHandle) {
    loop {
        let Some(state) = app.try_state::<AppState>() else {
            thread::sleep(Duration::from_millis(50));
            continue;
        };
        let Ok(mut shell) = state.shell.lock() else {
            thread::sleep(Duration::from_millis(50));
            continue;
        };
        shell.tick();
        let changed = WINDOWS.request(shell.phase_name());
        let restart = shell
            .take_shortcut_restart()
            .then(|| shell.shortcut().to_string());
        drop(shell);
        if let Some(binding) = restart {
            // The listener belongs to the main run loop.
            let handle = app.clone();
            let _ = app.run_on_main_thread(move || start_shortcut(&handle, &binding));
        }
        if changed {
            sync_windows(&app);
        }
        thread::sleep(Duration::from_millis(50));
    }
}

pub fn run() {
    tauri::Builder::default()
        .manage(AppState {
            shell: Mutex::new(DesktopShell::production(host_data_dir().as_deref())),
        })
        .invoke_handler(tauri::generate_handler![dispatch])
        .setup(|app| {
            if let Some(overlay) = app.get_webview_window("overlay") {
                let _ = overlay.hide();
            }
            if let Some(review) = app.get_webview_window("review") {
                let _ = review.hide();
            }
            let (tx, rx) = mpsc::channel();
            if let Ok(mut slot) = HOTKEY_TX.lock() {
                *slot = Some(tx);
            }
            let binding = app
                .state::<AppState>()
                .shell
                .lock()
                .map(|shell| shell.shortcut().to_string())
                .unwrap_or_else(|_| DEFAULT_SHORTCUT.to_string());
            start_shortcut(app.handle(), &binding);
            let handle = app.handle().clone();
            thread::spawn(move || {
                while let Ok(event) = rx.recv() {
                    let Some(state) = handle.try_state::<AppState>() else {
                        continue;
                    };
                    let Ok(mut shell) = state.shell.lock() else {
                        continue;
                    };
                    match event {
                        HotKeyEvent::Pressed => {
                            let _ = shell.hold_shortcut();
                        }
                        HotKeyEvent::Released => {
                            let _ = shell.release_shortcut();
                        }
                        HotKeyEvent::Cancelled => {
                            let _ = shell.cancel();
                        }
                    }
                    shell.drain_decode();
                    let changed = WINDOWS.request(shell.phase_name());
                    drop(shell);
                    if changed {
                        sync_windows(&handle);
                    }
                }
            });
            let poll = app.handle().clone();
            thread::spawn(move || poll_session(poll));
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("run VoxDraft")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                close_models(app);
            }
        });
}
