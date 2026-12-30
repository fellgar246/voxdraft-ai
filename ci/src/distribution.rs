/// Distribution evidence for one local bundle. Secret values are never printed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DistributionEvidence {
    pub developer_id_present: bool,
    pub signature_kind: String,
    pub verify_ok: bool,
}

/// A signed beta requires a Developer ID identity, a Developer ID Application
/// signature, and a successful verification. Ad-hoc signatures fail closed.
pub fn check_distribution(evidence: &DistributionEvidence) -> Result<(), String> {
    if !evidence.developer_id_present {
        return Err("distribution requires a Developer ID identity".to_string());
    }
    if evidence.signature_kind != "developer-id" {
        return Err("distribution requires a Developer ID Application signature".to_string());
    }
    if !evidence.verify_ok {
        return Err("distribution requires a verified signature".to_string());
    }
    Ok(())
}

pub fn signature_kind_from_codesign(output: &str) -> &'static str {
    let lowered = output.to_ascii_lowercase();
    if lowered.contains("developer id application") {
        "developer-id"
    } else if lowered.contains("signature=adhoc") || lowered.contains("adhoc") {
        "adhoc"
    } else if lowered.contains("signed") {
        "other"
    } else {
        "unsigned"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adhoc_and_missing_identity_fail_closed() {
        let adhoc = DistributionEvidence {
            developer_id_present: true,
            signature_kind: "adhoc".to_string(),
            verify_ok: true,
        };
        assert!(check_distribution(&adhoc).is_err());

        let missing = DistributionEvidence {
            developer_id_present: false,
            signature_kind: "developer-id".to_string(),
            verify_ok: true,
        };
        let error = check_distribution(&missing).unwrap_err();
        assert!(error.contains("Developer ID identity"));
    }

    #[test]
    fn verified_developer_id_signature_can_pass_the_gate() {
        let ready = DistributionEvidence {
            developer_id_present: true,
            signature_kind: "developer-id".to_string(),
            verify_ok: true,
        };
        check_distribution(&ready).unwrap();
        assert_eq!(
            signature_kind_from_codesign("Authority=Developer ID Application: Example"),
            "developer-id"
        );
        assert_eq!(signature_kind_from_codesign("Signature=adhoc"), "adhoc");
    }
}
