//! Manual Base versus Small run over the private tuning clips.
//!
//! Usage: `pilot <clip-dir> <model-dir>`. The clip directory holds `cues.tsv` and
//! `tune-NN.wav`. Standard output carries clip IDs, counts, and timings only.
//! Frozen transcripts are written to `<clip-dir>/frozen` and stay private.
//! Ten clips are a smoke run. This never chooses a model or claims a pass.

use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::Instant;

use speech_engine::{
    accumulate, evidence_line, median_ms, parse_cues, published_pins, read_wav, score_clip,
    BenchReport, Cue, Installer, Language, ModelId, WhisperRuntime, TUNING_CLIPS,
};

const WARM_RUNS: usize = 3;

fn main() -> ExitCode {
    let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let [clips, models] = args.as_slice() else {
        eprintln!("usage: pilot <clip-dir> <model-dir>");
        return ExitCode::FAILURE;
    };
    match run(clips, models) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("pilot stopped: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run(clips: &Path, models: &Path) -> Result<(), Box<dyn Error>> {
    if !models.is_dir() {
        return Err("model directory is missing".into());
    }
    let cues = parse_cues(&fs::read_to_string(clips.join("cues.tsv"))?)?;
    let mut ready: Vec<(Cue, Vec<f32>)> = Vec::new();
    for cue in cues {
        let path = clips.join(format!("{}.wav", cue.clip_id));
        if !path.is_file() {
            println!("clip={} missing", cue.clip_id);
            continue;
        }
        let samples =
            read_wav(&fs::read(&path)?).map_err(|error| format!("{}: {error:?}", cue.clip_id))?;
        ready.push((cue, samples));
    }
    if ready.is_empty() {
        return Err("no recorded clips".into());
    }
    let frozen = clips.join("frozen");
    fs::create_dir_all(&frozen)?;

    let mut report = BenchReport::pending();
    let mut slices: Vec<(ModelId, Language, u32, u32)> = Vec::new();
    let mut warm_medians: Vec<(ModelId, u64)> = Vec::new();
    for (index, (cue, samples)) in ready.iter().enumerate() {
        // Alternate the order so neither model always runs on a warmer machine.
        let order = if index % 2 == 0 {
            [ModelId::Base, ModelId::Small]
        } else {
            [ModelId::Small, ModelId::Base]
        };
        for model in order {
            let mut installer = Installer::new(models, published_pins(), WhisperRuntime::new());
            let started = Instant::now();
            installer
                .reopen(model)
                .map_err(|error| format!("{}: {error:?}", model.as_str()))?;
            let load_ms = started.elapsed().as_millis() as u64;

            let (text, cold_ms) = decode(&mut installer, samples, cue.language)?;
            let mut warm = Vec::new();
            let mut stable = true;
            for _ in 0..WARM_RUNS {
                let (again, elapsed) = decode(&mut installer, samples, cue.language)?;
                stable &= again == text;
                warm.push(elapsed);
            }
            let warm_ms = median_ms(&warm).unwrap_or_default();
            warm_medians.push((model, warm_ms));

            fs::write(
                frozen.join(format!("{}-{}.txt", cue.clip_id, model.as_str())),
                &text,
            )?;
            let protected: Vec<&str> = cue.protected.iter().map(String::as_str).collect();
            let score = score_clip(cue.clip_id, model, &cue.reference, &text, &protected);
            accumulate(&mut report, &score);
            slices.push((model, cue.language, score.edits, score.reference_words));
            println!(
                "{} lang={} audio_ms={} load_ms={load_ms} cold_decode_ms={cold_ms} warm_decode_ms={warm_ms} rss_mib={} stable={stable}",
                evidence_line(&score),
                cue.language.as_str(),
                samples.len() / 16,
                resident_mib().map_or_else(|| "unknown".to_string(), |mib| mib.to_string()),
            );
        }
    }

    for model in [ModelId::Base, ModelId::Small] {
        let score = match model {
            ModelId::Base => &report.base,
            ModelId::Small => &report.small,
        };
        let warm: Vec<u64> = warm_medians
            .iter()
            .filter(|(id, _)| *id == model)
            .map(|(_, elapsed)| *elapsed)
            .collect();
        println!(
            "summary model={} clips={} wer={} wer_es={} wer_en={} protected={}/{} warm_decode_p50_ms={} warm_decode_max_ms={}",
            model.as_str(),
            score.clips,
            percent(score.edits, score.reference_words),
            slice(&slices, model, Language::Es),
            slice(&slices, model, Language::En),
            score.protected_correct,
            score.protected_expected,
            median_ms(&warm).unwrap_or_default(),
            warm.iter().max().copied().unwrap_or_default(),
        );
    }
    println!(
        "recorded={}/{} choice={:?} acceptance={}",
        report.clips_recorded,
        TUNING_CLIPS.len(),
        report.choice,
        report.counts_as_acceptance
    );
    Ok(())
}

/// A decode without text is scored as an empty hypothesis, so it counts as errors.
fn decode(
    installer: &mut Installer<WhisperRuntime>,
    samples: &[f32],
    language: Language,
) -> Result<(String, u64), String> {
    let started = Instant::now();
    let text = installer
        .transcribe_final(samples, language)
        .map_err(|error| format!("decode: {error:?}"))?;
    Ok((
        text.unwrap_or_default(),
        started.elapsed().as_millis() as u64,
    ))
}

fn slice(rows: &[(ModelId, Language, u32, u32)], model: ModelId, language: Language) -> String {
    let (edits, words) = rows
        .iter()
        .filter(|row| row.0 == model && row.1 == language)
        .fold((0, 0), |sum, row| (sum.0 + row.2, sum.1 + row.3));
    percent(edits, words)
}

fn percent(edits: u32, words: u32) -> String {
    if words == 0 {
        return "none".to_string();
    }
    format!("{:.1}%", f64::from(edits) * 100.0 / f64::from(words))
}

/// Resident size sampled after the decodes. It is not a peak.
fn resident_mib() -> Option<u64> {
    let output = Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .ok()?;
    let kib: u64 = String::from_utf8(output.stdout).ok()?.trim().parse().ok()?;
    Some(kib / 1024)
}
