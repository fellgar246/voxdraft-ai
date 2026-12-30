pub const MODE_INSTRUCTIONS: &str =
    "Clean fillers only. Keep negation, numbers, and identifiers. Return one plain text result. Do not call tools.";

const FILLERS: &[&str] = &["um", "uh", "eh"];

/// Removes fillers and keeps every other word. `este` is usually a real word, so it is
/// removed only when punctuation sets it apart on both sides, as in `Bueno, este, sí`.
/// A removed word that opened a sentence passes its capital to the next word.
pub fn clean_locally(original: &str) -> String {
    let mut kept: Vec<String> = Vec::new();
    let mut after_pause = true;
    let mut owes_capital = false;
    for word in original.split_whitespace() {
        let bare = word
            .trim_matches(|character: char| !character.is_ascii_alphanumeric())
            .to_ascii_lowercase();
        let set_apart = after_pause && (word.ends_with([',', '…']) || word.ends_with("..."));
        after_pause = word.ends_with([',', '.', '…', ';', ':', '?', '!']);
        if FILLERS.contains(&bare.as_str()) || (bare == "este" && set_apart) {
            let opens_sentence = kept
                .last()
                .is_none_or(|last| last.ends_with(['.', '…', '?', '!']));
            let capital = word
                .chars()
                .find(|character| character.is_alphabetic())
                .is_some_and(char::is_uppercase);
            owes_capital |= opens_sentence && capital;
            continue;
        }
        kept.push(if owes_capital {
            capitalised(word)
        } else {
            word.to_string()
        });
        owes_capital = false;
    }
    kept.join(" ")
}

/// Leaves anything that is not a plain lower-case word alone, such as `user_id`,
/// `main.rs`, or `iPhone`.
fn capitalised(word: &str) -> String {
    let core =
        word.trim_matches(|character: char| !character.is_alphanumeric() && character != '_');
    if core.is_empty()
        || !core
            .chars()
            .all(|c| c.is_lowercase() || c == '\'' || c == '’')
    {
        return word.to_string();
    }
    let start = word.len()
        - word
            .trim_start_matches(|c: char| !c.is_alphanumeric())
            .len();
    let (opening, rest) = word.split_at(start);
    let mut letters = rest.chars();
    let first: String = letters
        .next()
        .into_iter()
        .flat_map(char::to_uppercase)
        .collect();
    format!("{opening}{first}{}", letters.as_str())
}
