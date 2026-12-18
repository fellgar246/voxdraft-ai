use serde_json::{json, Map, Value};

use voice_core::{CommandOutput, WindowRole};

use crate::shell::{block_code, DesktopShell, ShellConfigError};
use voice_core::Clock;

const ALLOWED: &[&str] = &[
    "v",
    "requestId",
    "command",
    "claimedRole",
    "sessionId",
    "expectedRevision",
    "language",
    "shortcut",
    "confirmed",
    "action",
    "model",
];

pub fn window_role(label: &str) -> Option<WindowRole> {
    match label {
        "main" => Some(WindowRole::Main),
        "overlay" => Some(WindowRole::Overlay),
        "review" => Some(WindowRole::Review),
        "settings" => Some(WindowRole::Settings),
        _ => None,
    }
}

pub fn handle_json<C: Clock>(
    shell: &mut DesktopShell<C>,
    native: WindowRole,
    body: &str,
) -> String {
    let value: Value = match serde_json::from_str(body) {
        Ok(value) => value,
        Err(_) => return error("INVALID_PAYLOAD"),
    };
    let Some(object) = value.as_object() else {
        return error("INVALID_PAYLOAD");
    };
    if object.keys().any(|key| !ALLOWED.contains(&key.as_str())) {
        return error("INVALID_PAYLOAD");
    }
    let Some(request_id) = object.get("requestId").and_then(Value::as_str) else {
        return error("INVALID_PAYLOAD");
    };
    if request_id.is_empty() {
        return error("INVALID_PAYLOAD");
    }
    if let Some(cached) = shell.cached(request_id) {
        return cached;
    }
    if object.get("v").and_then(Value::as_u64) != Some(1) {
        return shell.remember(request_id, error("INVALID_PAYLOAD"));
    }
    let Some(command) = object.get("command").and_then(Value::as_str) else {
        return shell.remember(request_id, error("INVALID_PAYLOAD"));
    };
    let response = dispatch(shell, native, object, command);
    shell.remember(request_id, response)
}

fn dispatch<C: Clock>(
    shell: &mut DesktopShell<C>,
    native: WindowRole,
    object: &Map<String, Value>,
    command: &str,
) -> String {
    match command {
        "get_status" => status(shell),
        "configure" => configure(shell, object),
        "start_local_preview" => start_preview(shell, native, object),
        "read_review" => read_review(shell, native, object),
        "cancel" => {
            shell.coordinator_mut().cancel();
            status(shell)
        }
        "stop_capture" => {
            if native != WindowRole::Main && native != WindowRole::Overlay {
                return error("PERMISSION_DENIED");
            }
            shell.coordinator_mut().release();
            status(shell)
        }
        "set_cloud_consent" => error("CLOUD_DISABLED"),
        "install_model" => install_model(native, object),
        "read_practice" => read_practice(shell, native),
        "get_budget" => json!({
            "v": 1,
            "month": "utc",
            "settledMicroUsd": 0,
            "reservedMicroUsd": 0,
            "pauseAtUsd": 8,
            "budgetUsd": 10
        })
        .to_string(),
        "resolve_review" => resolve_review(shell, native, object),
        _ => error("INVALID_PAYLOAD"),
    }
}

fn status<C: Clock>(shell: &DesktopShell<C>) -> String {
    let (phase, revision, local_only) = match shell.coordinator_session() {
        Some(session) => (
            phase_name(session.phase()),
            session.revision().get(),
            session.local_only(),
        ),
        None => ("idle", 0, false),
    };
    json!({
        "v": 1,
        "state": phase,
        "revision": revision,
        "localOnly": local_only,
        "microphone": access_name(shell.probes().microphone),
        "accessibility": access_name(shell.probes().accessibility),
        "target": target_name(shell.probes().target),
        "shortcut": shell.shortcut(),
        "language": shell.language(),
        "message": public_message(shell),
        "reviewWarning": shell
            .coordinator_session()
            .is_some_and(|session| session.review_warning())
    })
    .to_string()
}

fn configure<C: Clock>(shell: &mut DesktopShell<C>, object: &Map<String, Value>) -> String {
    let Some(language) = object.get("language").and_then(Value::as_str) else {
        return error("INVALID_PAYLOAD");
    };
    let Some(shortcut) = object.get("shortcut").and_then(Value::as_str) else {
        return error("INVALID_PAYLOAD");
    };
    match shell.configure(language, shortcut) {
        Ok(()) => status(shell),
        Err(ShellConfigError::Language) => error("INVALID_PAYLOAD"),
        Err(error) => json!({
            "v": 1,
            "code": "SHORTCUT_CONFLICT",
            "message": error.to_string()
        })
        .to_string(),
    }
}

fn start_preview<C: Clock>(
    shell: &mut DesktopShell<C>,
    native: WindowRole,
    object: &Map<String, Value>,
) -> String {
    if native != WindowRole::Main || object.get("confirmed").and_then(Value::as_bool) != Some(true)
    {
        return error("PERMISSION_DENIED");
    }
    let output = shell.confirm_preview();
    match output {
        CommandOutput::StartBlocked { reason } => json!({
            "v": 1,
            "code": block_code(reason),
            "message": public_message(shell)
        })
        .to_string(),
        _ => status(shell),
    }
}

fn read_review<C: Clock>(
    shell: &mut DesktopShell<C>,
    native: WindowRole,
    object: &Map<String, Value>,
) -> String {
    let _claimed = object.get("claimedRole").and_then(Value::as_str);
    let request_id = object
        .get("requestId")
        .and_then(Value::as_str)
        .unwrap_or("review");
    let output = shell.read_review(native, voice_core::WindowRole::Review, request_id);
    match output.disclosed_text() {
        Some(original) if native == WindowRole::Review => json!({
            "v": 1,
            "original": original,
            "candidate": Value::Null,
            "flags": []
        })
        .to_string(),
        _ => error("PERMISSION_DENIED"),
    }
}

fn install_model(native: WindowRole, object: &Map<String, Value>) -> String {
    if native != WindowRole::Main {
        return error("PERMISSION_DENIED");
    }
    if object.get("confirmed").and_then(Value::as_bool) != Some(true) {
        return error("CONSENT_REQUIRED");
    }
    let Some(model) = object.get("model").and_then(Value::as_str) else {
        return error("INVALID_PAYLOAD");
    };
    if model != "base" && model != "small" {
        return error("INVALID_PAYLOAD");
    }
    // Digests for the published weights are not pinned in this build, so the
    // shell refuses the file instead of downloading or activating it.
    error("MODEL_UNPINNED")
}

fn read_practice<C: Clock>(shell: &DesktopShell<C>, native: WindowRole) -> String {
    if native != WindowRole::Main {
        return error("PERMISSION_DENIED");
    }
    let text = shell
        .coordinator_session()
        .and_then(|session| session.accepted_final())
        .unwrap_or("");
    json!({ "v": 1, "original": text }).to_string()
}

fn resolve_review<C: Clock>(
    shell: &mut DesktopShell<C>,
    native: WindowRole,
    object: &Map<String, Value>,
) -> String {
    if native != WindowRole::Review {
        return error("PERMISSION_DENIED");
    }
    let action = object
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or("discard");
    match action {
        "accept" => {
            let result = shell.accept_insertion();
            if result == "TARGET_CHANGED" || result == "WRITE_UNKNOWN" {
                return json!({ "v": 1, "code": result, "recovery": "copy" }).to_string();
            }
            json!({ "v": 1, "result": result }).to_string()
        }
        "copy" => {
            if shell.copy_explicit() {
                json!({ "v": 1, "result": "copied" }).to_string()
            } else {
                error("PERMISSION_DENIED")
            }
        }
        _ => {
            shell.coordinator_mut().cancel();
            json!({ "v": 1, "result": "discarded" }).to_string()
        }
    }
}

fn public_message<C: Clock>(shell: &DesktopShell<C>) -> String {
    use voice_core::{Access, TargetKind};
    let probes = shell.probes();
    if probes.microphone == Access::Denied {
        return "Microphone access is off. Recording stays closed.".to_string();
    }
    match probes.target {
        TargetKind::Secure => "This field is blocked. VoxDraft will not record here.".to_string(),
        TargetKind::Excluded => "This app is excluded. Recording stays closed.".to_string(),
        TargetKind::Unknown | TargetKind::Terminal | TargetKind::Selection => {
            "This destination needs a deliberate local preview.".to_string()
        }
        TargetKind::Eligible if probes.accessibility == Access::Denied => {
            "Accessibility access is off. You can start a local preview.".to_string()
        }
        TargetKind::Eligible => "Hold the shortcut to dictate on this Mac.".to_string(),
    }
}

fn error(code: &str) -> String {
    json!({ "v": 1, "code": code, "recovery": recovery(code) }).to_string()
}

fn recovery(code: &str) -> &'static str {
    match code {
        "REVISION_CONFLICT" | "STALE_SESSION" => "refresh",
        "PERMISSION_DENIED" => "guidance",
        _ => "none",
    }
}

fn phase_name(phase: voice_core::Phase) -> &'static str {
    match phase {
        voice_core::Phase::Recording => "recording",
        voice_core::Phase::Decoding => "decoding",
        voice_core::Phase::Reviewing => "reviewing",
        voice_core::Phase::Rewriting => "reviewing",
        voice_core::Phase::Committing => "committing",
    }
}

fn access_name(access: voice_core::Access) -> &'static str {
    match access {
        voice_core::Access::Granted => "granted",
        voice_core::Access::Denied => "denied",
    }
}

fn target_name(target: voice_core::TargetKind) -> &'static str {
    match target {
        voice_core::TargetKind::Eligible => "eligible",
        voice_core::TargetKind::Unknown => "unknown",
        voice_core::TargetKind::Secure => "secure",
        voice_core::TargetKind::Excluded => "excluded",
        voice_core::TargetKind::Terminal => "terminal",
        voice_core::TargetKind::Selection => "selection",
    }
}

impl std::fmt::Display for ShellConfigError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ShellConfigError::Language => formatter.write_str("Choose English or Spanish."),
            ShellConfigError::Shortcut(crate::shortcut::ShortcutError::Empty) => {
                formatter.write_str("Enter a shortcut.")
            }
            ShellConfigError::Shortcut(crate::shortcut::ShortcutError::Conflict { with }) => {
                write!(formatter, "That shortcut conflicts with {with}.")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::granted;
    use voice_core::TargetKind;

    const SENTINEL: &str = "SENTINEL_REVIEW_TEXT";

    #[test]
    fn forged_overlay_json_returns_no_review_text() {
        let (mut shell, recogniser) = DesktopShell::test(granted(TargetKind::Eligible));
        assert_eq!(shell.hold_shortcut(), CommandOutput::Empty);
        shell.coordinator_mut().release();
        recogniser.publish(SENTINEL);
        assert!(shell
            .coordinator_mut()
            .recv_completion(std::time::Duration::from_secs(2)));
        let body = include_str!("../../../ipc-fixtures/read_review_forged.json");
        let response = handle_json(&mut shell, WindowRole::Overlay, body);
        assert!(!response.contains(SENTINEL));
        assert!(response.contains("PERMISSION_DENIED"));
        assert_eq!(shell.opens(), 1);
    }

    #[test]
    fn invalid_fixtures_fail_closed() {
        let (mut shell, _) = DesktopShell::test(granted(TargetKind::Eligible));
        for fixture in [
            include_str!("../../../ipc-fixtures/unknown_version.json"),
            include_str!("../../../ipc-fixtures/missing_field.json"),
            include_str!("../../../ipc-fixtures/unknown_field.json"),
        ] {
            let response = handle_json(&mut shell, WindowRole::Main, fixture);
            assert!(response.contains("INVALID_PAYLOAD"), "{response}");
            assert!(!response.contains(SENTINEL));
        }
        assert_eq!(shell.opens(), 0);
    }

    #[test]
    fn status_omits_transcript_text() {
        let (mut shell, recogniser) = DesktopShell::test(granted(TargetKind::Eligible));
        shell.hold_shortcut();
        shell.coordinator_mut().release();
        recogniser.publish(SENTINEL);
        assert!(shell
            .coordinator_mut()
            .recv_completion(std::time::Duration::from_secs(2)));
        let response = handle_json(
            &mut shell,
            WindowRole::Overlay,
            include_str!("../../../ipc-fixtures/get_status.json"),
        );
        assert!(!response.contains(SENTINEL));
        assert!(response.contains("\"state\":\"reviewing\""));
    }

    #[test]
    fn practice_text_stays_on_the_main_window() {
        let (mut shell, recogniser) = DesktopShell::test(granted(TargetKind::Eligible));
        shell.hold_shortcut();
        shell.coordinator_mut().release();
        recogniser.publish(SENTINEL);
        assert!(shell
            .coordinator_mut()
            .recv_completion(std::time::Duration::from_secs(2)));
        let body = r#"{"v":1,"requestId":"practice-1","command":"read_practice"}"#;
        let overlay = handle_json(&mut shell, WindowRole::Overlay, body);
        assert!(!overlay.contains(SENTINEL));
        let main = handle_json(
            &mut shell,
            WindowRole::Main,
            r#"{"v":1,"requestId":"practice-2","command":"read_practice"}"#,
        );
        assert!(main.contains(SENTINEL));
    }

    #[test]
    fn install_requires_consent_and_does_not_invent_a_model() {
        let (mut shell, _) = DesktopShell::test(granted(TargetKind::Eligible));
        let missing = handle_json(
            &mut shell,
            WindowRole::Main,
            r#"{"v":1,"requestId":"model-1","command":"install_model","model":"base"}"#,
        );
        assert!(missing.contains("CONSENT_REQUIRED"));
        let unpinned = handle_json(
            &mut shell,
            WindowRole::Main,
            r#"{"v":1,"requestId":"model-2","command":"install_model","model":"base","confirmed":true}"#,
        );
        assert!(unpinned.contains("MODEL_UNPINNED"));
        assert!(!unpinned.contains("http"));
    }

    #[test]
    fn focus_change_stays_copy_only_until_the_user_copies() {
        let (mut shell, recogniser) = DesktopShell::test(granted(TargetKind::Eligible));
        shell.hold_shortcut();
        shell.coordinator_mut().release();
        recogniser.publish(SENTINEL);
        assert!(shell
            .coordinator_mut()
            .recv_completion(std::time::Duration::from_secs(2)));
        shell.move_focus_within_window(9);
        let blocked = handle_json(
            &mut shell,
            WindowRole::Review,
            r#"{"v":1,"requestId":"accept-1","command":"resolve_review","action":"accept"}"#,
        );
        assert!(blocked.contains("TARGET_CHANGED"));
        assert_eq!(shell.clipboard(), "CLIPBOARD_KEEP");
        assert!(!shell.persisted().contains(SENTINEL));
        let copied = handle_json(
            &mut shell,
            WindowRole::Review,
            r#"{"v":1,"requestId":"copy-1","command":"resolve_review","action":"copy"}"#,
        );
        assert!(copied.contains("copied"));
        assert_eq!(shell.clipboard(), SENTINEL);
        let status = handle_json(
            &mut shell,
            WindowRole::Overlay,
            include_str!("../../../ipc-fixtures/get_status.json"),
        );
        assert!(!status.contains(SENTINEL));
    }

    #[test]
    fn lock_clears_review_without_changing_the_clipboard() {
        let (mut shell, recogniser) = DesktopShell::test(granted(TargetKind::Eligible));
        shell.hold_shortcut();
        shell.coordinator_mut().release();
        recogniser.publish(SENTINEL);
        assert!(shell
            .coordinator_mut()
            .recv_completion(std::time::Duration::from_secs(2)));
        shell.lock_session();
        assert!(shell.coordinator_session().is_none());
        assert_eq!(shell.clipboard(), "CLIPBOARD_KEEP");
        assert!(!shell.persisted().contains(SENTINEL));
        let status = handle_json(
            &mut shell,
            WindowRole::Main,
            r#"{"v":1,"requestId":"status-lock","command":"get_status"}"#,
        );
        assert!(!status.contains(SENTINEL));
    }

    #[test]
    fn secure_preview_keeps_the_device_closed() {
        let (mut shell, _) = DesktopShell::test(granted(TargetKind::Secure));
        let response = handle_json(
            &mut shell,
            WindowRole::Main,
            include_str!("../../../ipc-fixtures/start_local_preview.json"),
        );
        assert!(response.contains("SECURE_FIELD"));
        assert_eq!(shell.opens(), 0);
    }
}
