pub const MODE_INSTRUCTIONS: &str =
    "Clean fillers only. Keep negation, numbers, and identifiers. Return one plain text result. Do not call tools.";

const FILLERS: &[&str] = &["um", "uh", "eh"];

/// Removes fillers and keeps every other word. `este` is usually a real word, so it is
/// removed only when punctuation sets it apart on both sides, as in `Bueno, este, sí`.
pub fn clean_locally(original: &str) -> String {
    let mut kept = Vec::new();
    let mut after_pause = true;
    for word in original.split_whitespace() {
        let bare = word
            .trim_matches(|character: char| !character.is_ascii_alphanumeric())
            .to_ascii_lowercase();
        let set_apart = after_pause && (word.ends_with([',', '…']) || word.ends_with("..."));
        after_pause = word.ends_with([',', '.', '…', ';', ':', '?', '!']);
        if FILLERS.contains(&bare.as_str()) || (bare == "este" && set_apart) {
            continue;
        }
        kept.push(word);
    }
    kept.join(" ")
}
