use std::sync::mpsc::{self, Sender};
use std::sync::Mutex;
use std::thread;
use std::time::Duration;

use platform_macos::{
    handle_json, listen_hotkey, set_cancel_hotkey, window_role, DesktopShell, HotKeyEvent,
    DEFAULT_SHORTCUT,
};
use tauri::{AppHandle, Manager, PhysicalPosition};
use voice_core::SystemClock;

struct AppState {
    shell: Mutex<DesktopShell<SystemClock>>,
}

static HOTKEY_TX: Mutex<Option<Sender<HotKeyEvent>>> = Mutex::new(None);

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
    let phase = shell.phase_name();
    drop(shell);
    if before != after {
        if let Ok(slot) = HOTKEY_TX.lock() {
            if let Some(tx) = slot.as_ref() {
                let _ = listen_hotkey(&after, tx.clone());
            }
        }
    }
    sync_windows(window.app_handle(), phase);
    response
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

fn sync_windows(app: &AppHandle, phase: &str) {
    static LAST_PHASE: Mutex<String> = Mutex::new(String::new());
    if let Ok(mut last) = LAST_PHASE.lock() {
        if last.as_str() == phase {
            return;
        }
        *last = phase.to_string();
    }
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
        shell.observe_lock();
        shell.observe_capture_access();
        shell.drain_decode();
        let phase = shell.phase_name().to_string();
        drop(shell);
        sync_windows(&app, &phase);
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
                *slot = Some(tx.clone());
            }
            let binding = app
                .state::<AppState>()
                .shell
                .lock()
                .map(|shell| shell.shortcut().to_string())
                .unwrap_or_else(|_| DEFAULT_SHORTCUT.to_string());
            let _ = listen_hotkey(&binding, tx);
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
                    let phase = shell.phase_name().to_string();
                    drop(shell);
                    sync_windows(&handle, &phase);
                }
            });
            let poll = app.handle().clone();
            thread::spawn(move || poll_session(poll));
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("run VoxDraft");
}
