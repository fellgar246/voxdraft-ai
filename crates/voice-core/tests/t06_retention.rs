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
    assert_eq!(coordinator.copy_text(), None);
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
    assert_eq!(coordinator.copy_text(), None);
}

#[test]
fn activity_restarts_the_idle_time_and_the_warning_is_recorded_once() {
    let mut coordinator = reviewing();
    let revision = coordinator.session().unwrap().revision();
    coordinator.clock_mut().advance(REVIEW_WARN_MS);
    for _ in 0..20 {
        coordinator.expire_review();
    }
    let warnings = |coordinator: &Coordinator<FakeClock>| {
        coordinator
            .audit()
            .iter()
            .filter(|entry| *entry == "review_warning")
            .count()
    };
    assert_eq!(warnings(&coordinator), 1);

    coordinator.keep_review();
    let session = coordinator.session().unwrap();
    assert!(!session.review_warning());
    assert_eq!(session.revision(), revision);
    coordinator.clock_mut().advance(REVIEW_EXPIRE_MS - 1);
    coordinator.expire_review();
    assert!(coordinator.session().unwrap().review_warning());
    assert_eq!(warnings(&coordinator), 2);
    coordinator.clock_mut().advance(1);
    coordinator.expire_review();
    assert!(coordinator.session().is_none());
    coordinator.keep_review();
    assert!(coordinator.session().is_none());
}
