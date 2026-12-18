use std::sync::{Arc, Barrier};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use cloud_policy::{Ledger, Reservation, PAUSE_MICRO_USD};

fn path(label: &str) -> std::path::PathBuf {
    let tick = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    std::env::temp_dir().join(format!(
        "voxdraft-ledger-{label}-{tick}-{}.sqlite",
        std::process::id()
    ))
}

fn reservation(id: &str, amount: i64) -> Reservation {
    Reservation {
        id: id.to_string(),
        month: "2026-12".to_string(),
        amount_micro: amount,
        price_version: 1,
    }
}

#[test]
fn one_of_two_reservations_is_admitted_at_the_pause_line() {
    let file = path("race");
    let ledger = Ledger::open(&file).unwrap();
    ledger.reserve(&reservation("opening", 7_990_000)).unwrap();
    ledger.settle("opening", 7_990_000).unwrap();
    drop(ledger);

    let barrier = Arc::new(Barrier::new(2));
    let mut threads = Vec::new();
    for index in 0..2 {
        let file = file.clone();
        let barrier = Arc::clone(&barrier);
        threads.push(thread::spawn(move || {
            let ledger = Ledger::open(&file).unwrap();
            barrier.wait();
            ledger.reserve(&reservation(&format!("race-{index}"), 10_000))
        }));
    }
    let results: Vec<_> = threads
        .into_iter()
        .map(|thread| thread.join().unwrap())
        .collect();
    assert_eq!(results.iter().filter(|result| result.is_ok()).count(), 1);

    let reopened = Ledger::open(&file).unwrap();
    assert_eq!(
        reopened.committed_micro("2026-12").unwrap(),
        PAUSE_MICRO_USD
    );
    drop(reopened);
    let again = Ledger::open(&file).unwrap();
    assert_eq!(again.committed_micro("2026-12").unwrap(), PAUSE_MICRO_USD);
}

#[test]
fn settlement_counts_once_and_stays_in_the_original_month() {
    let file = path("settle");
    let ledger = Ledger::open(&file).unwrap();
    ledger.reserve(&reservation("late", 10_000)).unwrap();
    drop(ledger);
    let ledger = Ledger::open(&file).unwrap();
    assert_eq!(ledger.committed_micro("2026-12").unwrap(), 10_000);
    ledger.settle("late", 4_000).unwrap();
    ledger.settle("late", 9_000).unwrap();
    assert_eq!(ledger.committed_micro("2026-12").unwrap(), 4_000);
    assert_eq!(ledger.committed_micro("2027-01").unwrap(), 0);
    assert_eq!(ledger.month_of("late").unwrap(), "2026-12");
}
