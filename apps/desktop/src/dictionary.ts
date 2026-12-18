export interface TermMapping {
  phrase: string;
  replacement: string;
}

export function normalizePhrase(phrase: string): string {
  return phrase
    .trim()
    .split(/\s+/)
    .map((word) => word.toLowerCase())
    .join(" ");
}

export function applyTerms(text: string, mappings: TermMapping[]): string {
  const tokens = text.split(/\s+/).filter((token) => token.length > 0);
  const entries = [...mappings].sort(
    (left, right) => normalizePhrase(right.phrase).split(" ").length - normalizePhrase(left.phrase).split(" ").length,
  );
  let index = 0;
  while (index < tokens.length) {
    const match = entries.find((entry) => {
      const words = normalizePhrase(entry.phrase).split(" ").filter(Boolean);
      if (words.length === 0 || index + words.length > tokens.length) return false;
      return words.every((word, offset) => tokenKey(tokens[index + offset]) === word);
    });
    if (match) {
      const width = normalizePhrase(match.phrase).split(" ").filter(Boolean).length;
      tokens.splice(index, width, match.replacement);
    }
    index += 1;
  }
  return tokens.join(" ");
}

function tokenKey(token: string): string {
  return token.replace(/^[^a-z0-9]+|[^a-z0-9]+$/gi, "").toLowerCase();
}
