/// Drop empty output and a whole-utterance non-speech tag such as `[BLANK_AUDIO]`.
pub fn spoken_transcript(text: &str) -> Option<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.starts_with('[')
        && trimmed.ends_with(']')
        && !trimmed[1..trimmed.len() - 1].contains('[')
    {
        return None;
    }
    Some(trimmed.to_string())
}

/// Raw WER after lowercase and punctuation normalisation.
/// Accents, fillers, and negations stay in the token stream.
pub fn word_error(reference: &str, hypothesis: &str) -> (u32, u32) {
    let expected = tokens(reference);
    let observed = tokens(hypothesis);
    (levenshtein(&expected, &observed), expected.len() as u32)
}

pub fn wer_ratio(reference: &str, hypothesis: &str) -> Option<f64> {
    let (edits, words) = word_error(reference, hypothesis);
    if words == 0 {
        None
    } else {
        Some(f64::from(edits) / f64::from(words))
    }
}

/// Case-sensitive protected strings, scored before WER normalisation.
pub fn technical_hits(hypothesis: &str, protected: &[&str]) -> (u32, u32) {
    let expected = protected.len() as u32;
    let correct = protected
        .iter()
        .filter(|term| hypothesis.contains(*term))
        .count() as u32;
    (correct, expected)
}

fn tokens(text: &str) -> Vec<String> {
    let mut normalised = String::new();
    for ch in text.chars() {
        if ch.is_alphanumeric() {
            normalised.extend(ch.to_lowercase());
        } else {
            normalised.push(' ');
        }
    }
    normalised.split_whitespace().map(str::to_string).collect()
}

fn levenshtein(left: &[String], right: &[String]) -> u32 {
    let mut prev: Vec<u32> = (0..=right.len() as u32).collect();
    let mut next = vec![0; right.len() + 1];
    for (i, left_word) in left.iter().enumerate() {
        next[0] = i as u32 + 1;
        for (j, right_word) in right.iter().enumerate() {
            let cost = u32::from(left_word != right_word);
            next[j + 1] = (prev[j + 1] + 1).min(next[j] + 1).min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut next);
    }
    prev[right.len()]
}
