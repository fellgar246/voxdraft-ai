use voice_core::{
    Access, CaptureEvent, CommandKind, CommandOutput, Coordinator, DomainCommand, FakeClock,
    ManualRecogniser, MemoryCapture, MemoryInserter, StartBlock, StartGate, StartIntent,
    TargetKind, WindowRole, PROTOCOL_VERSION,
};

const SENTINEL: &str = "SENTINEL_REVIEW_TEXT";

fn harness() -> (Coordinator<FakeClock>, MemoryCapture, ManualRecogniser) {
    let capture = MemoryCapture::new();
    let recogniser = ManualRecogniser::new();
    let coordinator = Coordinator::start(
        FakeClock::new(1_000),
        Box::new(capture.clone()),
        Box::new(MemoryInserter::default()),
        Box::new(recogniser.clone()),
    );
    (coordinator, capture, recogniser)
}

fn gate(microphone: Access, accessibility: Access, target: TargetKind) -> StartGate {
    StartGate {
        microphone,
        accessibility,
        target,
    }
}

fn opens(capture: &MemoryCapture) -> usize {
    capture
        .events()
        .iter()
        .filter(|event| matches!(event, CaptureEvent::Open { .. }))
        .count()
}

#[test]
fn t02_denied_microphone_secure_and_excluded_fields_open_nothing() {
    let cases = [
        (
            gate(Access::Denied, Access::Granted, TargetKind::Eligible),
            StartBlock::MicrophoneDenied,
        ),
        (
            gate(Access::Granted, Access::Granted, TargetKind::Secure),
            StartBlock::SecureField,
        ),
        (
            gate(Access::Granted, Access::Granted, TargetKind::Excluded),
            StartBlock::ExcludedApp,
        ),
    ];
    for (gate, reason) in cases {
        let (mut coordinator, capture, _) = harness();
        let output = coordinator.request_start(StartIntent::Shortcut, gate);
        assert_eq!(output, CommandOutput::StartBlocked { reason });
        assert_eq!(opens(&capture), 0);
        let preview = coordinator.request_start(StartIntent::DeliberatePreview, gate);
        assert!(matches!(preview, CommandOutput::StartBlocked { .. }));
        assert_eq!(opens(&capture), 0);
        assert!(coordinator.session().is_none());
    }
}

#[test]
fn unknown_target_requires_a_deliberate_local_preview() {
    let (mut coordinator, capture, _) = harness();
    let unknown = gate(Access::Granted, Access::Granted, TargetKind::Unknown);
    let blocked = coordinator.request_start(StartIntent::Shortcut, unknown);
    assert_eq!(
        blocked,
        CommandOutput::StartBlocked {
            reason: StartBlock::NeedsDeliberatePreview
        }
    );
    assert_eq!(opens(&capture), 0);

    let started = coordinator.request_start(StartIntent::DeliberatePreview, unknown);
    assert_eq!(started, CommandOutput::Empty);
    assert_eq!(opens(&capture), 1);
    let session = coordinator.session().expect("local preview");
    assert!(session.local_only());
}

#[test]
fn accessibility_denial_blocks_the_shortcut_and_allows_local_preview() {
    let (mut coordinator, capture, _) = harness();
    let eligible = gate(Access::Granted, Access::Denied, TargetKind::Eligible);
    let blocked = coordinator.request_start(StartIntent::Shortcut, eligible);
    assert_eq!(
        blocked,
        CommandOutput::StartBlocked {
            reason: StartBlock::AccessibilityDenied
        }
    );
    assert_eq!(opens(&capture), 0);

    let started = coordinator.request_start(StartIntent::DeliberatePreview, eligible);
    assert_eq!(started, CommandOutput::Empty);
    assert_eq!(opens(&capture), 1);
    assert!(coordinator.session().unwrap().local_only());
}

#[test]
fn overlay_still_cannot_read_review_text() {
    let (mut coordinator, capture, recogniser) = harness();
    let eligible = gate(Access::Granted, Access::Granted, TargetKind::Eligible);
    coordinator.request_start(StartIntent::Shortcut, eligible);
    coordinator.release();
    recogniser.publish(SENTINEL);
    assert!(coordinator.recv_completion(std::time::Duration::from_secs(2)));
    let session = coordinator.session().expect("review");
    let denied = coordinator.submit(DomainCommand {
        version: PROTOCOL_VERSION,
        request_id: "overlay-read".to_string(),
        session_id: Some(session.id()),
        expected_revision: Some(session.revision()),
        native_caller: WindowRole::Overlay,
        claimed_role: WindowRole::Review,
        kind: CommandKind::ReadReview,
    });
    assert_eq!(denied, CommandOutput::Denied);
    assert!(denied.disclosed_text().is_none());
    assert!(!format!("{denied:?}").contains(SENTINEL));
    assert_eq!(opens(&capture), 1);
}
