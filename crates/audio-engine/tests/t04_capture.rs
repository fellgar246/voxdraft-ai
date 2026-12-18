use audio_engine::{final_write_count, speech_present, Capture, PushOutcome, QUEUE_FRAMES};

fn stereo_silence(frames: usize) -> Vec<f32> {
    vec![0.0; frames * 2]
}

fn stereo_tone(frames: usize) -> Vec<f32> {
    vec![0.25; frames * 2]
}

fn feed(capture: &mut Capture, rate: u32, frames: usize, tone: bool) {
    let chunk = (rate / 10) as usize;
    let mut index = 0u64;
    let mut sent = 0usize;
    while sent < frames {
        let count = chunk.min(frames - sent);
        let samples = if tone {
            stereo_tone(count)
        } else {
            stereo_silence(count)
        };
        let outcome = capture.push(index, &samples, 0);
        assert!(matches!(
            outcome,
            PushOutcome::Queued | PushOutcome::Warning
        ));
        capture.drain();
        sent += count;
        index += 1;
    }
}

#[test]
fn ten_seconds_of_stereo_becomes_160_000_mono_samples() {
    for rate in [44_100u32, 48_000] {
        let mut capture = Capture::new(rate, 2, QUEUE_FRAMES, 0);
        feed(&mut capture, rate, rate as usize * 10, true);
        let samples = capture.flush(false);
        assert_eq!(samples.len(), 160_000, "rate {rate}");
        assert!(samples.iter().all(|sample| (*sample - 0.25).abs() < 1.0e-5));
        assert!(speech_present(samples));
        assert_eq!(final_write_count(samples), 1);
    }
}

#[test]
fn silence_produces_zero_writes() {
    let mut capture = Capture::new(48_000, 2, QUEUE_FRAMES, 0);
    feed(&mut capture, 48_000, 48_000, false);
    let samples = capture.flush(false);
    assert_eq!(samples.len(), 16_000);
    assert!(samples.iter().all(|sample| *sample == 0.0));
    assert_eq!(final_write_count(samples), 0);
}

#[test]
fn overflow_discards_and_closes_the_device() {
    let mut capture = Capture::new(48_000, 1, 4, 0);
    let first = capture.push(0, &[0.1, 0.1, 0.1, 0.1], 0);
    assert_eq!(first, PushOutcome::Queued);
    let overflow = capture.push(1, &[0.2], 0);
    assert_eq!(overflow, PushOutcome::Discarded);
    assert!(capture.discarded());
    assert!(!capture.device_open());
    assert!(capture.normalised().is_empty());
    assert_eq!(capture.push(2, &[0.3], 0), PushOutcome::Stale);
}

#[test]
fn warning_at_50_seconds_and_review_at_60() {
    let mut capture = Capture::new(16_000, 1, 64, 0);
    assert_eq!(capture.push(0, &[0.2], 50_000), PushOutcome::Warning);
    assert!(capture.warned());
    assert!(capture.device_open());
    capture.drain();
    assert_eq!(capture.push(1, &[0.2], 60_000), PushOutcome::Review);
    assert!(capture.review_required());
    assert!(!capture.device_open());
    assert!(!capture.discarded());
    assert!(!capture.normalised().is_empty());
    assert_eq!(capture.push(2, &[0.2], 61_000), PushOutcome::Stale);
}

#[test]
fn device_change_and_cancel_during_flush_drop_audio() {
    let mut capture = Capture::new(16_000, 1, 64, 0);
    capture.push(0, &[0.4, 0.4], 0);
    capture.device_changed();
    assert!(capture.discarded());
    assert!(!capture.device_open());
    assert!(capture.flush(false).is_empty());

    let mut second = Capture::new(16_000, 1, 64, 0);
    second.push(0, &[0.4, 0.4], 0);
    assert!(second.flush(true).is_empty());
    assert!(!second.device_open());
}

#[test]
fn a_gap_discards_and_a_late_callback_is_stale() {
    let mut capture = Capture::new(16_000, 1, 64, 0);
    capture.push(0, &[0.5], 0);
    assert_eq!(capture.push(2, &[0.5], 0), PushOutcome::Discarded);
    assert_eq!(capture.push(3, &[0.5], 0), PushOutcome::Stale);
    assert!(capture.normalised().is_empty());
}
