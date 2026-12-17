use std::time::Duration;

use voice_core::{
    CaptureEvent, CommandKind, CommandOutput, Coordinator, DomainCommand, FakeClock, Generation,
    ManualRecogniser, MemoryCapture, MemoryInserter, Phase, WindowRole, PROTOCOL_VERSION,
};

const SENTINEL: &str = "SENTINEL_REVIEW_TEXT";

struct Harness {
    coordinator: Coordinator<FakeClock>,
    capture: MemoryCapture,
    inserter: MemoryInserter,
    recogniser: ManualRecogniser,
}

impl Harness {
    fn new(start_ms: u64) -> Self {
        let capture = MemoryCapture::new();
        let inserter = MemoryInserter::default();
        let recogniser = ManualRecogniser::new();
        let coordinator = Coordinator::start(
            FakeClock::new(start_ms),
            Box::new(capture.clone()),
            Box::new(inserter.clone()),
            Box::new(recogniser.clone()),
        );
        Self {
            coordinator,
            capture,
            inserter,
            recogniser,
        }
    }
}

#[test]
fn t01_duplicate_key_down_release_cancel_and_late_final_writes_nothing() {
    let mut harness = Harness::new(5_000);
    harness.coordinator.key_down();
    harness.coordinator.key_down();
    harness.coordinator.clock_mut().advance(250);
    harness.coordinator.release();
    let decoding = harness.coordinator.session().expect("decoding");
    assert_eq!(decoding.phase(), Phase::Decoding);
    assert_eq!(decoding.generation(), Generation::new(2));
    assert_eq!(decoding.updated_ms(), 5_250);

    harness.coordinator.clock_mut().advance(10);
    harness.coordinator.cancel();
    assert!(harness.coordinator.session().is_none());

    harness.recogniser.publish(SENTINEL);
    assert!(
        harness.coordinator.recv_completion(Duration::from_secs(2)),
        "worker thread should deliver the late final"
    );

    assert!(harness.coordinator.session().is_none());
    assert!(harness.inserter.writes().is_empty());
    let events = harness.capture.events();
    assert_eq!(
        events
            .iter()
            .filter(|event| matches!(event, CaptureEvent::Open { .. }))
            .count(),
        1
    );
    assert!(events.iter().all(|event| match event {
        CaptureEvent::Open { now_ms, .. }
        | CaptureEvent::Close { now_ms, .. }
        | CaptureEvent::Invalidate { now_ms, .. } => *now_ms <= 5_260,
        CaptureEvent::Dispose { now_ms, .. } => *now_ms <= 5_260,
    }));
    assert!(events
        .iter()
        .any(|event| matches!(event, CaptureEvent::Open { now_ms: 5_000, .. })));
}

#[test]
fn forged_overlay_cannot_read_review_text() {
    let mut harness = Harness::new(1_000);
    harness.coordinator.key_down();
    harness.coordinator.release();
    harness.recogniser.publish(format!("  {SENTINEL}  "));
    assert!(harness.coordinator.recv_completion(Duration::from_secs(2)));
    let session = harness.coordinator.session().expect("reviewing");
    assert_eq!(session.phase(), Phase::Reviewing);
    assert_eq!(session.accepted_final(), Some(SENTINEL));

    let denied = harness.coordinator.submit(DomainCommand {
        version: PROTOCOL_VERSION,
        request_id: "forged".to_string(),
        session_id: Some(session.id()),
        expected_revision: Some(session.revision()),
        native_caller: WindowRole::Overlay,
        claimed_role: WindowRole::Review,
        kind: CommandKind::ReadReview,
    });
    assert_eq!(denied, CommandOutput::Denied);
    assert!(denied.disclosed_text().is_none());
    assert!(!format!("{denied:?}").contains(SENTINEL));
    assert!(harness.inserter.writes().is_empty());

    let session = harness.coordinator.session().expect("still reviewing");
    let allowed = harness.coordinator.submit(DomainCommand {
        version: PROTOCOL_VERSION,
        request_id: "native-review".to_string(),
        session_id: Some(session.id()),
        expected_revision: Some(session.revision()),
        native_caller: WindowRole::Review,
        claimed_role: WindowRole::Overlay,
        kind: CommandKind::ReadReview,
    });
    assert_eq!(allowed.disclosed_text(), Some(SENTINEL));
}

#[test]
fn confirm_claims_one_write_and_unknown_result_does_not_retry() {
    let mut harness = Harness::new(1_000);
    harness
        .inserter
        .set_outcome(voice_core::InsertOutcome::Unknown);
    harness.coordinator.key_down();
    harness.coordinator.release();
    harness.recogniser.publish("hello");
    assert!(harness.coordinator.recv_completion(Duration::from_secs(2)));

    harness.coordinator.confirm_write();
    harness.coordinator.confirm_write();
    assert_eq!(harness.inserter.writes().len(), 1);
    let session = harness.coordinator.session().expect("back in review");
    assert!(session.write_blocked());
    assert_eq!(session.phase(), Phase::Reviewing);
    assert!(session.write_claim().is_some());
}
