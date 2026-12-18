use std::time::Duration;

use voice_core::{
    CommandOutput, Coordinator, FakeClock, FocusSnapshot, ManualRecogniser, MemoryCapture,
    MemoryInserter, TargetKind,
};

fn reviewing(text: &str) -> (Coordinator<FakeClock>, MemoryInserter, ManualRecogniser) {
    let inserter = MemoryInserter::default();
    let recogniser = ManualRecogniser::new();
    let mut coordinator = Coordinator::start(
        FakeClock::new(1_000),
        Box::new(MemoryCapture::new()),
        Box::new(inserter.clone()),
        Box::new(recogniser.clone()),
    );
    coordinator.key_down();
    coordinator.release();
    recogniser.publish(text);
    assert!(coordinator.recv_completion(Duration::from_secs(2)));
    (coordinator, inserter, recogniser)
}

fn focus(window: u64, field: u64, target: TargetKind) -> FocusSnapshot {
    FocusSnapshot {
        window,
        field,
        target,
    }
}

#[test]
fn same_window_focus_change_blocks_insertion() {
    let (mut coordinator, inserter, _) = reviewing("hello");
    coordinator.bind_focus(focus(4, 1, TargetKind::Eligible));
    let output = coordinator.recheck_focus(focus(4, 2, TargetKind::Eligible));
    assert_eq!(output, CommandOutput::CopyOnly);
    coordinator.confirm_write();
    coordinator.confirm_write();
    assert!(inserter.writes().is_empty());
    assert!(coordinator.session().unwrap().copy_only());
}

#[test]
fn terminal_and_selection_are_copy_only() {
    for target in [
        TargetKind::Terminal,
        TargetKind::Selection,
        TargetKind::Unknown,
    ] {
        let (mut coordinator, inserter, _) = reviewing("hello");
        coordinator.bind_focus(focus(1, 1, target));
        coordinator.confirm_write();
        assert!(inserter.writes().is_empty(), "{target:?}");
        assert_eq!(coordinator.copy_text().as_deref(), Some("hello"));
        assert_eq!(inserter.writes().len(), 0);
    }
}

#[test]
fn duplicate_accept_writes_once_and_unknown_disables_retry() {
    let (mut coordinator, inserter, _) = reviewing("hello");
    coordinator.bind_focus(focus(1, 1, TargetKind::Eligible));
    coordinator.recheck_focus(focus(1, 1, TargetKind::Eligible));
    coordinator.confirm_write();
    coordinator.confirm_write();
    assert_eq!(inserter.writes().len(), 1);
    assert!(coordinator.session().is_none());

    let (mut blocked, inserter, _) = reviewing("hello");
    inserter.set_outcome(voice_core::InsertOutcome::Unknown);
    blocked.bind_focus(focus(1, 1, TargetKind::Eligible));
    blocked.recheck_focus(focus(1, 1, TargetKind::Eligible));
    blocked.confirm_write();
    blocked.confirm_write();
    assert_eq!(inserter.writes().len(), 1);
    assert!(blocked.session().unwrap().write_blocked());
    assert!(blocked.copy_text().is_some());
    assert_eq!(inserter.writes().len(), 1);
}
