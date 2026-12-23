use serde_json::{json, Map, Value};

use voice_core::{CommandOutput, WindowRole};
use writing_engine::{DictionaryError, Flag, Mode};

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
    "mode",
    "original",
    "phrase",
    "replacement",
    "enabled",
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
    shell.refresh();
    shell.drain_decode();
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
            shell.drain_decode();
            status(shell)
        }
        "set_cloud_consent" => error("CLOUD_DISABLED"),
        "install_model" => install_model(shell, native, object),
        "read_practice" => read_practice(shell, native),
        "get_budget" => budget(shell, native),
        "resolve_review" => resolve_review(shell, native, object),
        "preview_writing" => preview_writing(shell, native, object),
        "preview_dictionary" => preview_dictionary(shell, native, object),
        "list_dictionary" => list_dictionary(shell, native),
        "add_dictionary_entry" => mutate_dictionary(shell, native, object, DictionaryChange::Add),
        "edit_dictionary_entry" => mutate_dictionary(shell, native, object, DictionaryChange::Edit),
        "remove_dictionary_entry" => {
            mutate_dictionary(shell, native, object, DictionaryChange::Remove)
        }
        "set_writing_mode" => set_writing_mode(shell, native, object),
        "set_writing_switch" => set_writing_switch(shell, native, object),
        "request_microphone" => {
            request_permission(shell, native, object, PermissionKind::Microphone)
        }
        "request_accessibility" => {
            request_permission(shell, native, object, PermissionKind::Accessibility)
        }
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
        "microphonePrompt": shell.microphone_prompt().as_str(),
        "accessibilityPrompt": shell.accessibility_prompt().as_str(),
        "target": target_name(shell.probes().target),
        "shortcut": shell.shortcut(),
        "language": shell.language(),
        "writingMode": mode_name(shell.writing_mode()),
        "widerUse": shell.wider_use(),
        "liveAi": false,
        "professional": shell.professional_switch(),
        "translate": shell.translate_switch(),
        "developer": shell.developer_switch(),
        "model": if shell.model_ready() { "ready" } else { "unavailable" },
        "cloud": "disabled",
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
    if shell.live_session() && !shell.model_ready() {
        return error("MODEL_UNAVAILABLE");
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

fn install_model<C: Clock>(
    shell: &mut DesktopShell<C>,
    native: WindowRole,
    object: &Map<String, Value>,
) -> String {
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
    match shell.install_model(model, true) {
        Ok(()) => status(shell),
        Err(code) => error(code),
    }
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
        if shell.microphone_prompt() == crate::probes::PromptState::Undetermined {
            return "Microphone access has not been requested. Recording stays closed.".to_string();
        }
        return "Microphone access is off. Recording stays closed.".to_string();
    }
    if shell.capture_discarded() {
        return "The recording was discarded. Try again.".to_string();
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
        TargetKind::Eligible if !shell.model_ready() => {
            "Dictation needs a local model.".to_string()
        }
        TargetKind::Eligible => "Hold the shortcut to dictate on this Mac.".to_string(),
    }
}

enum PermissionKind {
    Microphone,
    Accessibility,
}

fn request_permission<C: Clock>(
    shell: &mut DesktopShell<C>,
    native: WindowRole,
    object: &Map<String, Value>,
    kind: PermissionKind,
) -> String {
    if native != WindowRole::Main && native != WindowRole::Settings {
        return error("PERMISSION_DENIED");
    }
    if object.get("confirmed").and_then(Value::as_bool) != Some(true) {
        return error("CONSENT_REQUIRED");
    }
    match kind {
        PermissionKind::Microphone => {
            shell.request_microphone();
        }
        PermissionKind::Accessibility => {
            shell.request_accessibility();
        }
    }
    status(shell)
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

enum DictionaryChange {
    Add,
    Edit,
    Remove,
}

fn allows_settings(native: WindowRole) -> bool {
    matches!(native, WindowRole::Main | WindowRole::Settings)
}

fn budget<C: Clock>(shell: &mut DesktopShell<C>, native: WindowRole) -> String {
    if !allows_settings(native) {
        return error("PERMISSION_DENIED");
    }
    match shell.budget() {
        Some(snapshot) => {
            let warning = match snapshot.warning_usd {
                Some(level) => Value::from(level),
                None => Value::Null,
            };
            let mut body = json!({
                "v": 1,
                "available": true,
                "month": snapshot.month,
                "settledMicroUsd": snapshot.settled_micro,
                "reservedMicroUsd": snapshot.pending_micro,
                "remainingMicroUsd": snapshot.remaining_micro,
                "pauseAtUsd": snapshot.pause_usd,
                "budgetUsd": snapshot.budget_usd,
                "warningUsd": warning,
                "cloud": "disabled",
                "paidCalls": "disabled"
            });
            attach_foundation(&mut body, &snapshot.foundation);
            body.to_string()
        }
        None => {
            let foundation = shell.foundation_status();
            let mut body = json!({
                "v": 1,
                "available": false,
                "code": "LEDGER_UNAVAILABLE",
                "cloud": "disabled",
                "paidCalls": "disabled",
                "recovery": "guidance"
            });
            attach_foundation(&mut body, &foundation);
            body.to_string()
        }
    }
}

fn attach_foundation(body: &mut serde_json::Value, foundation: &cloud_policy::FoundationStatus) {
    if let Some(object) = body.as_object_mut() {
        object.insert("profile".to_string(), json!(foundation.profile));
        object.insert("rates".to_string(), json!(foundation.rates));
        object.insert("routing".to_string(), json!(foundation.routing));
        object.insert("logging".to_string(), json!(foundation.logging));
        object.insert(
            "candidateModel".to_string(),
            json!(cloud_policy::CANDIDATE_MODEL),
        );
        object.insert(
            "candidateRegion".to_string(),
            json!(cloud_policy::CANDIDATE_REGION),
        );
        object.insert("foundationReady".to_string(), json!(foundation.ready));
        object.insert("liveInspection".to_string(), json!("pending"));
        object.insert("liveDispatch".to_string(), json!("refused"));
    }
}

fn preview_writing<C: Clock>(
    shell: &mut DesktopShell<C>,
    native: WindowRole,
    object: &Map<String, Value>,
) -> String {
    if !allows_settings(native) {
        return error("PERMISSION_DENIED");
    }
    let Some(mode) = object
        .get("mode")
        .and_then(Value::as_str)
        .and_then(parse_mode)
    else {
        return error("INVALID_PAYLOAD");
    };
    let Some(original) = bounded_text(object, "original", 8_000) else {
        return error("INVALID_PAYLOAD");
    };
    match shell.preview_writing(mode, original) {
        Ok(preview) => {
            let flags: Vec<&str> = preview.flags.iter().copied().map(flag_name).collect();
            json!({
                "v": 1,
                "mode": mode_name(preview.mode),
                "original": preview.original,
                "candidate": preview.candidate,
                "flags": flags,
                "suppressed": preview.candidate.is_none() || !preview.enabled,
                "enabled": preview.enabled,
                "widerUse": preview.wider_use,
                "writes": preview.writes,
                "liveAi": false,
                "cloudRewrite": "disabled"
            })
            .to_string()
        }
        Err(cause) => dictionary_error(cause),
    }
}

fn preview_dictionary<C: Clock>(
    shell: &DesktopShell<C>,
    native: WindowRole,
    object: &Map<String, Value>,
) -> String {
    if !allows_settings(native) {
        return error("PERMISSION_DENIED");
    }
    let Some(original) = bounded_text(object, "original", 8_000) else {
        return error("INVALID_PAYLOAD");
    };
    match shell.preview_terms(original) {
        Ok((raw, developer)) => json!({
            "v": 1,
            "raw": raw,
            "developer": developer,
            "writes": 0,
            "widerUse": false,
            "liveAi": false
        })
        .to_string(),
        Err(cause) => dictionary_error(cause),
    }
}

fn list_dictionary<C: Clock>(shell: &DesktopShell<C>, native: WindowRole) -> String {
    if !allows_settings(native) {
        return error("PERMISSION_DENIED");
    }
    dictionary_body(shell)
}

fn mutate_dictionary<C: Clock>(
    shell: &mut DesktopShell<C>,
    native: WindowRole,
    object: &Map<String, Value>,
    change: DictionaryChange,
) -> String {
    if !allows_settings(native) {
        return error("PERMISSION_DENIED");
    }
    let Some(phrase) = object.get("phrase").and_then(Value::as_str) else {
        return error("INVALID_PAYLOAD");
    };
    let replacement = object.get("replacement").and_then(Value::as_str);
    let result = match change {
        DictionaryChange::Add => {
            let Some(replacement) = replacement else {
                return error("INVALID_PAYLOAD");
            };
            shell.add_dictionary(phrase, replacement)
        }
        DictionaryChange::Edit => {
            let Some(replacement) = replacement else {
                return error("INVALID_PAYLOAD");
            };
            shell.edit_dictionary(phrase, replacement)
        }
        DictionaryChange::Remove => shell.remove_dictionary(phrase),
    };
    if let Err(cause) = result {
        return dictionary_error(cause);
    }
    dictionary_body(shell)
}

fn set_writing_mode<C: Clock>(
    shell: &mut DesktopShell<C>,
    native: WindowRole,
    object: &Map<String, Value>,
) -> String {
    if !allows_settings(native) {
        return error("PERMISSION_DENIED");
    }
    let Some(mode) = object
        .get("mode")
        .and_then(Value::as_str)
        .and_then(parse_mode)
    else {
        return error("INVALID_PAYLOAD");
    };
    shell.set_writing_mode(mode);
    status(shell)
}

fn set_writing_switch<C: Clock>(
    shell: &mut DesktopShell<C>,
    native: WindowRole,
    object: &Map<String, Value>,
) -> String {
    if !allows_settings(native) {
        return error("PERMISSION_DENIED");
    }
    let Some(mode) = object
        .get("mode")
        .and_then(Value::as_str)
        .and_then(parse_mode)
    else {
        return error("INVALID_PAYLOAD");
    };
    let Some(enabled) = object.get("enabled").and_then(Value::as_bool) else {
        return error("INVALID_PAYLOAD");
    };
    if !shell.set_writing_switch(mode, enabled) {
        return error("INVALID_PAYLOAD");
    }
    status(shell)
}

fn dictionary_body<C: Clock>(shell: &DesktopShell<C>) -> String {
    match shell.dictionary_entries() {
        Ok(entries) => json!({ "v": 1, "entries": entry_values(entries) }).to_string(),
        Err(cause) => dictionary_error(cause),
    }
}

fn entry_values(entries: &[(String, String)]) -> Vec<Value> {
    entries
        .iter()
        .map(|(phrase, replacement)| json!({ "phrase": phrase, "replacement": replacement }))
        .collect()
}

fn bounded_text<'a>(object: &'a Map<String, Value>, key: &str, limit: usize) -> Option<&'a str> {
    let text = object.get(key).and_then(Value::as_str)?;
    if text.len() > limit || text.chars().any(|character| character == '\0') {
        None
    } else {
        Some(text)
    }
}

fn dictionary_error(cause: DictionaryError) -> String {
    error(match cause {
        DictionaryError::Empty => "DICTIONARY_EMPTY",
        DictionaryError::Duplicate => "DICTIONARY_DUPLICATE",
        DictionaryError::Missing => "DICTIONARY_MISSING",
        DictionaryError::Unavailable => "DICTIONARY_UNAVAILABLE",
        DictionaryError::Rejected => "DICTIONARY_REJECTED",
    })
}

fn parse_mode(value: &str) -> Option<Mode> {
    match value {
        "raw" => Some(Mode::Raw),
        "clean" => Some(Mode::Clean),
        "professional" => Some(Mode::Professional),
        "translate" => Some(Mode::Translate),
        "developer" => Some(Mode::Developer),
        _ => None,
    }
}

fn mode_name(mode: Mode) -> &'static str {
    match mode {
        Mode::Raw => "raw",
        Mode::Clean => "clean",
        Mode::Professional => "professional",
        Mode::Translate => "translate",
        Mode::Developer => "developer",
    }
}

fn flag_name(flag: Flag) -> &'static str {
    match flag {
        Flag::Negation => "negation",
        Flag::Number => "number",
        Flag::Identifier => "identifier",
        Flag::Instruction => "instruction",
        Flag::Markup => "markup",
        Flag::Commitment => "commitment",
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
    fn a_finished_decode_reaches_review_through_status() {
        let (mut shell, recogniser) = DesktopShell::test(granted(TargetKind::Eligible));
        assert_eq!(shell.hold_shortcut(), CommandOutput::Empty);
        shell.release_shortcut();
        recogniser.publish(SENTINEL);
        let mut reviewing = false;
        for attempt in 0..40 {
            let response = handle_json(
                &mut shell,
                WindowRole::Main,
                &format!(r#"{{"v":1,"requestId":"drain-{attempt}","command":"get_status"}}"#),
            );
            assert!(!response.contains(SENTINEL));
            if response.contains("\"state\":\"reviewing\"") {
                reviewing = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        assert!(reviewing);
        let practice = handle_json(
            &mut shell,
            WindowRole::Main,
            r#"{"v":1,"requestId":"drain-practice","command":"read_practice"}"#,
        );
        assert!(practice.contains(SENTINEL));
        let overlay = handle_json(
            &mut shell,
            WindowRole::Overlay,
            r#"{"v":1,"requestId":"drain-overlay","command":"read_review"}"#,
        );
        assert!(overlay.contains("PERMISSION_DENIED"));
        assert!(!overlay.contains(SENTINEL));
    }

    #[test]
    fn silence_leaves_practice_empty() {
        let (mut shell, recogniser) = DesktopShell::test(granted(TargetKind::Eligible));
        shell.hold_shortcut();
        shell.release_shortcut();
        recogniser.publish("");
        for attempt in 0..40 {
            let response = handle_json(
                &mut shell,
                WindowRole::Main,
                &format!(r#"{{"v":1,"requestId":"silent-{attempt}","command":"get_status"}}"#),
            );
            if response.contains("\"state\":\"idle\"") {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        let practice = handle_json(
            &mut shell,
            WindowRole::Main,
            r#"{"v":1,"requestId":"silent-practice","command":"read_practice"}"#,
        );
        assert!(practice.contains("\"original\":\"\""));
        assert_eq!(shell.opens(), 1);
    }

    #[test]
    fn stop_capture_from_main_releases_a_preview() {
        let (mut shell, _) = DesktopShell::test(granted(TargetKind::Unknown));
        let started = handle_json(
            &mut shell,
            WindowRole::Main,
            include_str!("../../../ipc-fixtures/start_local_preview.json"),
        );
        assert!(started.contains("\"state\":\"recording\""));
        let stopped = handle_json(
            &mut shell,
            WindowRole::Main,
            r#"{"v":1,"requestId":"stop-1","command":"stop_capture"}"#,
        );
        assert!(
            stopped.contains("\"state\":\"decoding\"") || stopped.contains("\"state\":\"idle\"")
        );
        let overlay = handle_json(
            &mut shell,
            WindowRole::Review,
            r#"{"v":1,"requestId":"stop-2","command":"stop_capture"}"#,
        );
        assert!(overlay.contains("PERMISSION_DENIED"));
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
        let missing = handle_json(
            &mut shell,
            WindowRole::Main,
            r#"{"v":1,"requestId":"model-2","command":"install_model","model":"base","confirmed":true}"#,
        );
        assert!(missing.contains("MODEL_MISSING"));
        assert!(!missing.contains("http"));
        let overlay = handle_json(
            &mut shell,
            WindowRole::Overlay,
            r#"{"v":1,"requestId":"model-3","command":"install_model","model":"small","confirmed":true}"#,
        );
        assert!(overlay.contains("PERMISSION_DENIED"));
        let path = handle_json(
            &mut shell,
            WindowRole::Main,
            r#"{"v":1,"requestId":"model-4","command":"install_model","model":"base","confirmed":true,"path":"/tmp/ggml-base.bin"}"#,
        );
        assert!(path.contains("INVALID_PAYLOAD"));
        let status = handle_json(
            &mut shell,
            WindowRole::Main,
            r#"{"v":1,"requestId":"model-5","command":"get_status"}"#,
        );
        assert!(status.contains("\"model\":\"unavailable\""));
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

    #[test]
    fn permission_requests_stay_on_the_main_window() {
        let (mut shell, _) = DesktopShell::test(crate::probes::Probes::fail_closed());
        let overlay = handle_json(
            &mut shell,
            WindowRole::Overlay,
            r#"{"v":1,"requestId":"mic-overlay","command":"request_microphone","confirmed":true}"#,
        );
        assert!(overlay.contains("PERMISSION_DENIED"));
        let review = handle_json(
            &mut shell,
            WindowRole::Review,
            r#"{"v":1,"requestId":"ax-review","command":"request_accessibility","confirmed":true}"#,
        );
        assert!(review.contains("PERMISSION_DENIED"));
        let missing = handle_json(
            &mut shell,
            WindowRole::Main,
            r#"{"v":1,"requestId":"mic-missing","command":"request_microphone"}"#,
        );
        assert!(missing.contains("CONSENT_REQUIRED"));
        let first = handle_json(
            &mut shell,
            WindowRole::Main,
            r#"{"v":1,"requestId":"mic-1","command":"request_microphone","confirmed":true}"#,
        );
        let again = handle_json(
            &mut shell,
            WindowRole::Main,
            r#"{"v":1,"requestId":"mic-1","command":"request_microphone","confirmed":true}"#,
        );
        assert_eq!(first, again);
        assert!(first.contains("\"microphone\":\"denied\""));
        assert_eq!(shell.opens(), 0);
        assert_eq!(shell.prompt_count(), 0);
    }

    fn store_dir(label: &str) -> std::path::PathBuf {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("voxdraft-ipc-{label}-{}-{id}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn status_reports_the_model_and_writing_mode_without_live_ai() {
        let (mut shell, _) = DesktopShell::test(granted(TargetKind::Eligible));
        let response = handle_json(
            &mut shell,
            WindowRole::Overlay,
            r#"{"v":1,"requestId":"status-mode","command":"get_status"}"#,
        );
        assert!(response.contains("\"writingMode\":\"raw\""));
        assert!(response.contains("\"widerUse\":true"));
        assert!(response.contains("\"liveAi\":false"));
        assert!(response.contains("\"model\":\"unavailable\""));
        assert!(response.contains("\"cloud\":\"disabled\""));
        assert!(!response.contains("http"));
    }

    #[test]
    fn writing_preview_comes_from_the_engine_and_does_not_write() {
        let (mut shell, _) = DesktopShell::test(granted(TargetKind::Eligible));
        let clean = handle_json(
            &mut shell,
            WindowRole::Main,
            r#"{"v":1,"requestId":"clean-1","command":"preview_writing","mode":"clean","original":"um no borres user_id"}"#,
        );
        assert!(clean.contains("\"candidate\":\"no borres user_id\""));
        assert!(clean.contains("\"writes\":0"));
        assert!(clean.contains("\"liveAi\":false"));
        assert!(clean.contains("\"cloudRewrite\":\"disabled\""));
        assert!(clean.contains("\"widerUse\":true"));
        assert!(!clean.contains("\"flags\":[\"negation\"]"));

        let denied = handle_json(
            &mut shell,
            WindowRole::Overlay,
            r#"{"v":1,"requestId":"clean-2","command":"preview_writing","mode":"clean","original":"SENTINEL_PREVIEW"}"#,
        );
        assert!(denied.contains("PERMISSION_DENIED"));
        assert!(!denied.contains("SENTINEL_PREVIEW"));

        let switched = handle_json(
            &mut shell,
            WindowRole::Settings,
            r#"{"v":1,"requestId":"switch-1","command":"set_writing_switch","mode":"professional","enabled":true}"#,
        );
        assert!(switched.contains("\"professional\":true"));
        assert!(switched.contains("\"liveAi\":false"));
        let professional = handle_json(
            &mut shell,
            WindowRole::Main,
            r#"{"v":1,"requestId":"pro-1","command":"preview_writing","mode":"professional","original":"please review the change"}"#,
        );
        assert!(professional.contains("\"candidate\":\"Please review the change.\""));
        assert!(professional.contains("\"widerUse\":false"));
        assert!(professional.contains("\"writes\":0"));
        assert!(professional.contains("\"liveAi\":false"));
    }

    #[test]
    fn dictionary_changes_persist_and_keep_raw_and_substrings() {
        let dir = store_dir("dictionary");
        let sample = "use fast api in rapidapi";
        let (mut shell, _) = DesktopShell::test_at(granted(TargetKind::Eligible), &dir);
        let added = handle_json(
            &mut shell,
            WindowRole::Main,
            r#"{"v":1,"requestId":"add-1","command":"add_dictionary_entry","phrase":"fast api","replacement":"FastAPI"}"#,
        );
        assert!(added.contains("\"phrase\":\"fast api\""));
        let again = handle_json(
            &mut shell,
            WindowRole::Main,
            r#"{"v":1,"requestId":"add-1","command":"add_dictionary_entry","phrase":"fast api","replacement":"Other"}"#,
        );
        assert_eq!(added, again);
        let duplicate = handle_json(
            &mut shell,
            WindowRole::Main,
            r#"{"v":1,"requestId":"add-2","command":"add_dictionary_entry","phrase":"fast api","replacement":"Other"}"#,
        );
        assert!(duplicate.contains("DICTIONARY_DUPLICATE"));
        let edited = handle_json(
            &mut shell,
            WindowRole::Main,
            r#"{"v":1,"requestId":"edit-1","command":"edit_dictionary_entry","phrase":"fast api","replacement":"Fast API"}"#,
        );
        assert!(edited.contains("\"replacement\":\"Fast API\""));
        handle_json(
            &mut shell,
            WindowRole::Main,
            r#"{"v":1,"requestId":"edit-2","command":"edit_dictionary_entry","phrase":"fast api","replacement":"FastAPI"}"#,
        );
        let preview = handle_json(
            &mut shell,
            WindowRole::Main,
            &format!(
                r#"{{"v":1,"requestId":"terms-1","command":"preview_dictionary","original":"{sample}"}}"#
            ),
        );
        assert!(preview.contains("\"raw\":\"use fast api in rapidapi\""));
        assert!(preview.contains("\"developer\":\"use FastAPI in rapidapi\""));
        assert!(preview.contains("\"writes\":0"));
        assert!(!preview.contains("aws"));
        assert!(!preview.contains(&dir.display().to_string()));

        let raw = handle_json(
            &mut shell,
            WindowRole::Main,
            &format!(
                r#"{{"v":1,"requestId":"raw-1","command":"preview_writing","mode":"raw","original":"{sample}"}}"#
            ),
        );
        assert!(raw.contains("\"candidate\":\"use fast api in rapidapi\""));
        let held = handle_json(
            &mut shell,
            WindowRole::Main,
            &format!(
                r#"{{"v":1,"requestId":"dev-off","command":"preview_writing","mode":"developer","original":"{sample}"}}"#
            ),
        );
        assert!(held.contains("\"enabled\":false"));
        assert!(!held.contains("FastAPI"));
        handle_json(
            &mut shell,
            WindowRole::Main,
            r#"{"v":1,"requestId":"dev-on","command":"set_writing_switch","mode":"developer","enabled":true}"#,
        );
        let developer = handle_json(
            &mut shell,
            WindowRole::Main,
            &format!(
                r#"{{"v":1,"requestId":"dev-1","command":"preview_writing","mode":"developer","original":"{sample}"}}"#
            ),
        );
        assert!(developer.contains("\"candidate\":\"use FastAPI in rapidapi\""));
        assert!(developer.contains("\"widerUse\":false"));
        assert!(developer.contains("\"writes\":0"));

        drop(shell);
        let (mut reopened, _) = DesktopShell::test_at(granted(TargetKind::Eligible), &dir);
        let listed = handle_json(
            &mut reopened,
            WindowRole::Main,
            r#"{"v":1,"requestId":"list-2","command":"list_dictionary"}"#,
        );
        assert!(listed.contains("\"phrase\":\"fast api\""));
        let removed = handle_json(
            &mut reopened,
            WindowRole::Main,
            r#"{"v":1,"requestId":"remove-1","command":"remove_dictionary_entry","phrase":"fast api"}"#,
        );
        assert!(removed.contains("\"entries\":[]"));
        let hidden = handle_json(
            &mut reopened,
            WindowRole::Review,
            r#"{"v":1,"requestId":"list-hidden","command":"list_dictionary"}"#,
        );
        assert!(hidden.contains("PERMISSION_DENIED"));
        assert!(!hidden.contains("fast api"));
    }

    #[test]
    fn budget_reads_settled_and_pending_rows() {
        let dir = store_dir("budget");
        {
            let ledger = cloud_policy::Ledger::open(&dir.join("ledger.sqlite")).unwrap();
            ledger
                .reserve(&cloud_policy::Reservation {
                    id: "settled-row".to_string(),
                    month: "1970-01".to_string(),
                    amount_micro: 4_000_000,
                    price_version: 1,
                })
                .unwrap();
            ledger.settle("settled-row", 4_000_000).unwrap();
            ledger
                .reserve(&cloud_policy::Reservation {
                    id: "pending-row".to_string(),
                    month: "1970-01".to_string(),
                    amount_micro: 1_000_000,
                    price_version: 1,
                })
                .unwrap();
        }
        let (mut shell, _) = DesktopShell::test_at(granted(TargetKind::Eligible), &dir);
        let response = handle_json(
            &mut shell,
            WindowRole::Main,
            r#"{"v":1,"requestId":"budget-1","command":"get_budget"}"#,
        );
        assert!(response.contains("\"month\":\"1970-01\""));
        assert!(response.contains("\"settledMicroUsd\":4000000"));
        assert!(response.contains("\"reservedMicroUsd\":1000000"));
        assert!(response.contains("\"remainingMicroUsd\":3000000"));
        assert!(response.contains("\"warningUsd\":5"));
        assert!(response.contains("\"pauseAtUsd\":8"));
        assert!(response.contains("\"budgetUsd\":10"));
        assert!(response.contains("\"paidCalls\":\"disabled\""));
        assert!(response.contains("\"profile\":\"missing\""));
        assert!(response.contains("\"rates\":\"unverified\""));
        assert!(response.contains("\"routing\":\"unverified\""));
        assert!(response.contains("\"logging\":\"unknown\""));
        assert!(response.contains("\"candidateModel\":\"us.amazon.nova-2-lite-v1:0\""));
        assert!(response.contains("\"foundationReady\":false"));
        assert!(response.contains("\"liveInspection\":\"pending\""));
        assert!(response.contains("\"liveDispatch\":\"refused\""));
        assert!(!response.contains("aws_secret"));
        assert!(!response.contains(&dir.display().to_string()));
        let denied = handle_json(
            &mut shell,
            WindowRole::Overlay,
            r#"{"v":1,"requestId":"budget-2","command":"get_budget"}"#,
        );
        assert!(denied.contains("PERMISSION_DENIED"));
        assert!(!denied.contains("settledMicroUsd"));
    }

    #[test]
    fn a_corrupt_ledger_stays_unavailable_and_cloud_stays_off() {
        let dir = store_dir("corrupt");
        let ledger_path = dir.join("ledger.sqlite");
        std::fs::write(&ledger_path, b"not a database").unwrap();
        let (mut shell, _) = DesktopShell::test_at(granted(TargetKind::Eligible), &dir);
        let response = handle_json(
            &mut shell,
            WindowRole::Main,
            r#"{"v":1,"requestId":"budget-bad","command":"get_budget"}"#,
        );
        assert!(response.contains("LEDGER_UNAVAILABLE"));
        assert!(response.contains("\"rates\":\"unverified\""));
        assert!(!response.contains("settledMicroUsd"));
        let consent = handle_json(
            &mut shell,
            WindowRole::Main,
            r#"{"v":1,"requestId":"consent-1","command":"set_cloud_consent","confirmed":true,"expectedRevision":1}"#,
        );
        assert!(consent.contains("CLOUD_DISABLED"));
        assert_eq!(std::fs::read(&ledger_path).unwrap(), b"not a database");
        let again = handle_json(
            &mut shell,
            WindowRole::Settings,
            r#"{"v":1,"requestId":"budget-bad-2","command":"get_budget"}"#,
        );
        assert!(again.contains("LEDGER_UNAVAILABLE"));
    }

    #[test]
    fn invalid_writing_payloads_do_not_change_the_dictionary() {
        let dir = store_dir("invalid");
        let (mut shell, _) = DesktopShell::test_at(granted(TargetKind::Eligible), &dir);
        for body in [
            r#"{"v":1,"requestId":"bad-path","command":"add_dictionary_entry","phrase":"fast api","replacement":"FastAPI","path":"/tmp/x"}"#,
            r#"{"v":1,"requestId":"bad-mode","command":"preview_writing","mode":"ship","original":"hello"}"#,
            r#"{"v":1,"requestId":"bad-long","command":"preview_writing","mode":"clean","original":""}"#,
            "{\"v\":1,\"requestId\":\"bad-tab\",\"command\":\"add_dictionary_entry\",\"phrase\":\"fast\tapi\",\"replacement\":\"FastAPI\"}",
            r#"{"v":1,"requestId":"bad-switch","command":"set_writing_switch","mode":"raw","enabled":true}"#,
        ] {
            if body.contains("bad-long") {
                let long = format!(
                    r#"{{"v":1,"requestId":"bad-long","command":"preview_writing","mode":"clean","original":"{}"}}"#,
                    "a".repeat(8_001)
                );
                let response = handle_json(&mut shell, WindowRole::Main, &long);
                assert!(response.contains("INVALID_PAYLOAD"), "{response}");
                continue;
            }
            let response = handle_json(&mut shell, WindowRole::Main, body);
            assert!(
                response.contains("INVALID_PAYLOAD") || response.contains("DICTIONARY_REJECTED"),
                "{response}"
            );
        }
        let listed = handle_json(
            &mut shell,
            WindowRole::Main,
            r#"{"v":1,"requestId":"list-empty","command":"list_dictionary"}"#,
        );
        assert!(listed.contains("\"entries\":[]"));
        assert!(!listed.contains("FastAPI"));
        assert!(!std::fs::read_to_string(dir.join("dictionary.tsv"))
            .unwrap_or_default()
            .contains("FastAPI"));
    }
}
