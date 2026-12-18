use std::sync::Mutex;

use platform_macos::{handle_json, window_role, DesktopShell};
use tauri::Manager;
use voice_core::SystemClock;

struct AppState {
    shell: Mutex<DesktopShell<SystemClock>>,
}

#[tauri::command]
fn dispatch(window: tauri::Window, state: tauri::State<AppState>, body: String) -> String {
    let Some(role) = window_role(window.label()) else {
        return denied();
    };
    let Ok(mut shell) = state.shell.lock() else {
        return denied();
    };
    handle_json(&mut shell, role, &body)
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
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("run VoxDraft");
}
