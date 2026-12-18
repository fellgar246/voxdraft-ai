use std::time::Duration;

use voice_core::{
    Coordinator, FakeClock, ManualRecogniser, MemoryCapture, MemoryInserter, REVIEW_EXPIRE_MS,
    REVIEW_WARN_MS,
};

const SENTINEL: &str = "SENTINEL_REVIEW_TEXT";

fn reviewing() -> Coordinator<FakeClock> {
    let recogniser = ManualRecogniser::new();
    let mut coordinator = Coordinator::start(
        FakeClock::new(1_000),
        Box::new(MemoryCapture::new()),
        Box::new(MemoryInserter::default()),
        Box::new(recogniser.clone()),
    );
    coordinator.key_down();
    coordinator.release();
    recogniser.publish(SENTINEL);
    assert!(coordinator.recv_completion(Duration::from_secs(2)));
    coordinator
}

#[test]
fn lock_clears_the_session_without_touching_retained_records() {
    let mut coordinator = reviewing();
    coordinator.lock();
    assert!(coordinator.session().is_none());
    assert!(coordinator.copies().is_empty());
    let audit = coordinator.audit().join(" ");
    assert!(!audit.contains(SENTINEL));
    assert!(audit.contains("locked"));
}

#[test]
fn review_warns_then_expires_after_five_idle_minutes() {
    let mut coordinator = reviewing();
    coordinator.clock_mut().advance(REVIEW_WARN_MS);
    coordinator.expire_review();
    let session = coordinator.session().expect("still reviewing");
    assert!(session.review_warning());
    assert_eq!(session.accepted_final(), Some(SENTINEL));
    coordinator
        .clock_mut()
        .advance(REVIEW_EXPIRE_MS - REVIEW_WARN_MS);
    coordinator.expire_review();
    assert!(coordinator.session().is_none());
    let audit = coordinator.audit().join(" ");
    assert!(audit.contains("expired"));
    assert!(!audit.contains(SENTINEL));
    assert!(coordinator.copies().is_empty());
}
