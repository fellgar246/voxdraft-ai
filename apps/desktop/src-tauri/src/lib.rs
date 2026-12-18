use std::sync::mpsc::{self, Sender};
use std::sync::Mutex;
use std::thread;

use platform_macos::{handle_json, listen_hotkey, window_role, DesktopShell, HotKeyEvent};
use tauri::Manager;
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
    drop(shell);
    if before != after {
        if let Ok(slot) = HOTKEY_TX.lock() {
            if let Some(tx) = slot.as_ref() {
                let _ = listen_hotkey(&after, tx.clone());
            }
        }
    }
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
            let (tx, rx) = mpsc::channel();
            if let Ok(mut slot) = HOTKEY_TX.lock() {
                *slot = Some(tx.clone());
            }
            let binding = app
                .state::<AppState>()
                .shell
                .lock()
                .map(|shell| shell.shortcut().to_string())
                .unwrap_or_else(|_| "alt+space".to_string());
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
                    }
                }
            });
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("run VoxDraft");
}
