use std::sync::Mutex;

/// The phase the windows should show, and the one they show now.
///
/// The shortcut thread, the poll, and the interface all move a session along. If each one
/// changed the windows itself, a late "decoding" could hide a Review that was already open.
/// They only record the phase here, and the main thread applies whichever is newest.
pub struct PhaseWindows {
    wanted: Mutex<&'static str>,
    shown: Mutex<&'static str>,
}

impl PhaseWindows {
    pub const fn new() -> Self {
        Self {
            wanted: Mutex::new("idle"),
            shown: Mutex::new("idle"),
        }
    }

    /// Call while holding the shell lock, so an older phase cannot replace a newer one.
    /// True when the main thread has to run `apply`.
    pub fn request(&self, phase: &'static str) -> bool {
        self.wanted
            .lock()
            .is_ok_and(|mut wanted| std::mem::replace(&mut *wanted, phase) != phase)
    }

    /// Call on the main thread only, which runs one change at a time.
    pub fn apply(&self, change: impl FnOnce(&'static str)) {
        let Ok(phase) = self.wanted.lock().map(|wanted| *wanted) else {
            return;
        };
        let changed = self
            .shown
            .lock()
            .is_ok_and(|mut shown| std::mem::replace(&mut *shown, phase) != phase);
        if changed {
            change(phase);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{mpsc, Arc};
    use std::thread;

    use super::*;

    #[test]
    fn a_late_change_shows_the_newest_phase() {
        let windows = PhaseWindows::new();
        assert!(windows.request("recording"));
        windows.apply(|_| {});
        // Both changes are queued before the main thread gets to either.
        assert!(windows.request("decoding"));
        assert!(windows.request("reviewing"));
        let mut seen = Vec::new();
        windows.apply(|phase| seen.push(phase));
        windows.apply(|phase| seen.push(phase));
        assert_eq!(seen, ["reviewing"]);
    }

    #[test]
    fn an_unchanged_phase_leaves_the_windows_alone() {
        let windows = PhaseWindows::new();
        assert!(!windows.request("idle"));
        windows.apply(|phase| panic!("changed to {phase}"));
        assert!(windows.request("reviewing"));
        assert!(!windows.request("reviewing"));
    }

    #[test]
    fn racing_threads_always_end_on_the_session_phase() {
        const PHASES: [&str; 4] = ["recording", "decoding", "reviewing", "idle"];
        for stop in 1..=200 {
            let windows = Arc::new(PhaseWindows::new());
            let session = Arc::new(Mutex::new(0_usize));
            let (queue, main_thread) = mpsc::channel();
            let workers: Vec<_> = (0..3)
                .map(|_| {
                    let (windows, session, queue) =
                        (windows.clone(), session.clone(), queue.clone());
                    thread::spawn(move || loop {
                        let mut step = session.lock().unwrap();
                        if *step == stop {
                            return;
                        }
                        *step += 1;
                        let changed = windows.request(PHASES[*step % PHASES.len()]);
                        drop(step);
                        if changed {
                            queue.send(()).unwrap();
                        }
                    })
                })
                .collect();
            drop(queue);
            let mut shown = "idle";
            for () in main_thread {
                windows.apply(|phase| shown = phase);
            }
            for worker in workers {
                worker.join().unwrap();
            }
            assert_eq!(shown, PHASES[stop % PHASES.len()]);
        }
    }
}
