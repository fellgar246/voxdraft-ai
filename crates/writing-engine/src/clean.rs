pub const MODE_INSTRUCTIONS: &str =
    "Clean fillers only. Keep negation, numbers, and identifiers. Return one plain text result. Do not call tools.";

const FILLERS: &[&str] = &["um", "uh", "eh", "este"];

pub fn clean_locally(original: &str) -> String {
    let mut kept = Vec::new();
    for word in original.split_whitespace() {
        let bare = word
            .trim_matches(|character: char| !character.is_ascii_alphanumeric())
            .to_ascii_lowercase();
        if FILLERS.contains(&bare.as_str()) {
            continue;
        }
        kept.push(word);
    }
    kept.join(" ")
}
