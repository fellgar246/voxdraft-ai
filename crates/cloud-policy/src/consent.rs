#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Consent {
    revision: u64,
    enabled: bool,
    policy_version: u32,
    routing_verified: bool,
    content_logging: bool,
}

impl Consent {
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn enabled(&self) -> bool {
        self.enabled
    }

    pub fn allows(&self, seen_revision: u64) -> bool {
        self.enabled && self.revision == seen_revision
    }

    /// A consent change counts only after a native confirmation.
    pub fn grant(
        &mut self,
        native_confirmed: bool,
        policy_version: u32,
        routing_verified: bool,
        content_logging: bool,
    ) -> Result<u64, ConsentError> {
        if !native_confirmed {
            return Err(ConsentError::NativeConfirmation);
        }
        if content_logging {
            return Err(ConsentError::ContentLogging);
        }
        if !routing_verified {
            return Err(ConsentError::UnverifiedRouting);
        }
        self.revision = self.revision.saturating_add(1);
        self.enabled = true;
        self.policy_version = policy_version;
        self.routing_verified = true;
        self.content_logging = false;
        Ok(self.revision)
    }

    pub fn revoke(&mut self) {
        self.revision = self.revision.saturating_add(1);
        self.enabled = false;
    }

    pub fn policy_version(&self) -> u32 {
        self.policy_version
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConsentError {
    NativeConfirmation,
    ContentLogging,
    UnverifiedRouting,
}
