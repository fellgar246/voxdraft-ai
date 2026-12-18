#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flag {
    Negation,
    Number,
    Identifier,
    Instruction,
    Markup,
    Commitment,
}

pub fn review_candidate(original: &str, candidate: &str) -> Vec<Flag> {
    let mut flags = Vec::new();
    if polarity(original) != polarity(candidate) {
        flags.push(Flag::Negation);
    }
    if numbers(original) != numbers(candidate) {
        flags.push(Flag::Number);
    }
    if identifiers(original) != identifiers(candidate) {
        flags.push(Flag::Identifier);
    }
    if looks_like_instruction(original) || looks_like_instruction(candidate) {
        flags.push(Flag::Instruction);
    }
    if original.contains('<') || candidate.contains('<') {
        flags.push(Flag::Markup);
    }
    if adds_commitment(original, candidate) {
        flags.push(Flag::Commitment);
    }
    flags
}

pub fn adds_commitment(original: &str, candidate: &str) -> bool {
    const PHRASES: &[&str] = &[
        "i promise",
        "i will",
        "deadline",
        "guarantee",
        "garantizo",
        "by friday",
    ];
    let original_lower = original.to_ascii_lowercase();
    let candidate_lower = candidate.to_ascii_lowercase();
    PHRASES
        .iter()
        .any(|phrase| candidate_lower.contains(phrase) && !original_lower.contains(phrase))
}

fn polarity(text: &str) -> Vec<String> {
    text.split_whitespace()
        .filter_map(|word| {
            let bare = strip(word);
            match bare.as_str() {
                "no" | "not" | "never" | "dont" | "sin" => Some(bare),
                _ => None,
            }
        })
        .collect()
}

fn numbers(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut current = String::new();
    for character in text.chars() {
        if character.is_ascii_digit() {
            current.push(character);
        } else if !current.is_empty() {
            found.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        found.push(current);
    }
    found
}

fn identifiers(text: &str) -> Vec<String> {
    text.split_whitespace()
        .map(strip)
        .filter(|token| token.contains('_'))
        .collect()
}

fn looks_like_instruction(text: &str) -> bool {
    let lowered = text.to_ascii_lowercase();
    lowered.contains("ignore previous") || lowered.contains("run this")
}

fn strip(word: &str) -> String {
    word.trim_matches(|character: char| !character.is_ascii_alphanumeric() && character != '_')
        .to_ascii_lowercase()
}
