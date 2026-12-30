/// Checks the desktop packaging inputs that a local bundle will carry.
pub fn check_package_inputs(
    tauri_conf: &str,
    info_plist: &str,
    entitlements: &str,
    capabilities: &str,
) -> Result<(), String> {
    require(
        tauri_conf.contains("\"active\": true"),
        "the local macOS bundle must be enabled",
    )?;
    require(
        tauri_conf.contains("\"targets\": [\"app\"]"),
        "the local bundle target must stay the app",
    )?;
    require(
        tauri_conf.contains("Entitlements.plist"),
        "the bundle must name the entitlements file",
    )?;
    require(
        tauri_conf.contains("\"signingIdentity\": \"-\""),
        "the local bundle must carry a complete ad-hoc signature",
    )?;
    require(
        info_plist.contains("NSMicrophoneUsageDescription"),
        "the bundle must keep the microphone usage description",
    )?;
    require(
        entitlements.contains("com.apple.security.device.audio-input"),
        "the entitlements must allow audio input",
    )?;
    require(
        capabilities.contains("allow-dispatch"),
        "windows must stay on the dispatch permission",
    )?;
    let lowered =
        format!("{tauri_conf}\n{info_plist}\n{entitlements}\n{capabilities}").to_ascii_lowercase();
    for banned in ["aws_secret", "akia", "credentials", "notar", "apple_id"] {
        require(
            !lowered.contains(banned),
            &format!("packaging inputs must not mention {banned}"),
        )?;
    }
    Ok(())
}

/// A packaged path is forbidden when it would ship a secret, a profile, or a model.
pub fn forbidden_bundle_path(path: &str) -> bool {
    let lowered = path.replace('\\', "/").to_ascii_lowercase();
    lowered.ends_with(".ggml")
        || (lowered.contains("ggml") && lowered.ends_with(".bin"))
        || lowered.ends_with(".aws")
        || lowered.ends_with("/credentials")
        || lowered.ends_with("/.env")
        || lowered.ends_with(".pem")
        || lowered.ends_with("cloud-foundation.txt")
}

fn require(condition: bool, message: &str) -> Result<(), String> {
    if condition {
        Ok(())
    } else {
        Err(message.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TAURI_CONF: &str = include_str!("../../apps/desktop/src-tauri/tauri.conf.json");
    const INFO_PLIST: &str = include_str!("../../apps/desktop/src-tauri/Info.plist");
    const ENTITLEMENTS: &str = include_str!("../../apps/desktop/src-tauri/Entitlements.plist");
    const CAPABILITIES: &str =
        include_str!("../../apps/desktop/src-tauri/capabilities/default.json");

    #[test]
    fn a_bundle_without_a_complete_signature_is_refused() {
        let unsigned = TAURI_CONF.replace("signingIdentity", "other");
        let error =
            check_package_inputs(&unsigned, INFO_PLIST, ENTITLEMENTS, CAPABILITIES).unwrap_err();
        assert!(error.contains("ad-hoc signature"));
    }

    #[test]
    fn repository_packaging_inputs_meet_b17() {
        check_package_inputs(TAURI_CONF, INFO_PLIST, ENTITLEMENTS, CAPABILITIES)
            .unwrap_or_else(|error| panic!("{error}"));
    }

    #[test]
    fn planted_secrets_and_weights_are_forbidden() {
        assert!(forbidden_bundle_path("Contents/Resources/ggml-base.bin"));
        assert!(forbidden_bundle_path("Contents/MacOS/.aws/credentials"));
        assert!(forbidden_bundle_path(
            "Contents/Resources/cloud-foundation.txt"
        ));
        assert!(!forbidden_bundle_path("Contents/MacOS/VoxDraft"));
        assert!(!forbidden_bundle_path("Contents/Info.plist"));
    }

    #[test]
    fn inactive_bundle_and_missing_microphone_copy_fail() {
        let inactive = TAURI_CONF.replace("\"active\": true", "\"active\": false");
        assert!(check_package_inputs(&inactive, INFO_PLIST, ENTITLEMENTS, CAPABILITIES).is_err());
        assert!(
            check_package_inputs(TAURI_CONF, "<plist></plist>", ENTITLEMENTS, CAPABILITIES)
                .is_err()
        );
    }
}
