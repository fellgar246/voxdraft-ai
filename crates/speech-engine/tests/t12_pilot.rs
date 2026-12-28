use speech_engine::{median_ms, parse_cues, read_wav, Language, WavError};

fn wav(tag: u16, channels: u16, rate: u32, bits: u16, data: &[u8], declared: u32) -> Vec<u8> {
    let mut out = b"RIFF\0\0\0\0WAVE".to_vec();
    out.extend(b"LIST");
    out.extend(3u32.to_le_bytes());
    out.extend([0, 0, 0, 0]);
    out.extend(b"fmt ");
    out.extend(16u32.to_le_bytes());
    out.extend(tag.to_le_bytes());
    out.extend(channels.to_le_bytes());
    out.extend(rate.to_le_bytes());
    out.extend((rate * u32::from(channels) * u32::from(bits) / 8).to_le_bytes());
    out.extend((channels * bits / 8).to_le_bytes());
    out.extend(bits.to_le_bytes());
    out.extend(b"data");
    out.extend(declared.to_le_bytes());
    out.extend(data);
    out
}

#[test]
fn cues_keep_language_reference_and_protected_terms() {
    let cues = parse_cues(
        "# id\tlang\treference\tprotected\n\ntune-05\tes\tUsa FastAPI.\tFastAPI | PostgreSQL\ntune-03\ten\tKeep it.\n",
    )
    .expect("cues");
    assert_eq!(cues.len(), 2);
    assert_eq!(cues[0].clip_id, "tune-05");
    assert_eq!(cues[0].language, Language::Es);
    assert_eq!(cues[0].protected, ["FastAPI", "PostgreSQL"]);
    assert_eq!(cues[1].language, Language::En);
    assert!(cues[1].protected.is_empty());
}

#[test]
fn cue_errors_name_the_line_and_not_the_text() {
    for (text, reason) in [
        ("accept-01\tes\tFrase privada.", "not a tuning clip"),
        ("tune-01\tfr\tFrase privada.", "unknown language"),
        ("tune-01\tes\t ", "missing reference"),
        ("tune-01 es Frase privada.", "expected three or four fields"),
        (
            "tune-01\tes\tUna.\ntune-01\tes\tFrase privada.",
            "duplicate",
        ),
    ] {
        let error = parse_cues(text).expect_err(reason);
        assert!(error.contains(reason), "{error}");
        assert!(!error.contains("privada"));
    }
}

#[test]
fn wav_reads_pcm16_and_float_and_resamples_like_capture() {
    let pcm: Vec<u8> = [16_384i16, -16_384]
        .iter()
        .flat_map(|sample| sample.to_le_bytes())
        .collect();
    assert_eq!(
        read_wav(&wav(1, 1, 16_000, 16, &pcm, 4)),
        Ok(vec![0.5, -0.5])
    );
    // Stereo channels are averaged into one frame.
    assert_eq!(read_wav(&wav(1, 2, 16_000, 16, &pcm, 4)), Ok(vec![0.0]));

    let second: Vec<u8> = std::iter::repeat_n(0.25f32.to_le_bytes(), 48_000)
        .flatten()
        .collect();
    let samples = read_wav(&wav(3, 1, 48_000, 32, &second, second.len() as u32)).expect("float");
    assert_eq!(samples.len(), 16_000);
}

#[test]
fn wav_tolerates_a_placeholder_size_and_refuses_other_input() {
    let pcm = 16_384i16.to_le_bytes();
    assert_eq!(
        read_wav(&wav(1, 1, 16_000, 16, &pcm, u32::MAX)),
        Ok(vec![0.5])
    );
    assert_eq!(read_wav(b"not a wav"), Err(WavError::NotWav));
    assert_eq!(
        read_wav(&wav(1, 1, 16_000, 24, &[0; 3], 3)),
        Err(WavError::Unsupported)
    );
    assert_eq!(
        read_wav(&wav(1, 1, 16_000, 16, &[], 0)),
        Err(WavError::Empty)
    );
}

#[test]
fn median_uses_the_middle_warm_run() {
    assert_eq!(median_ms(&[]), None);
    assert_eq!(median_ms(&[30, 10, 20]), Some(20));
    assert_eq!(median_ms(&[40, 10]), Some(10));
}
