const FILLERS = new Set(["um", "uh", "eh", "este"]);

export interface CleanPreview {
  original: string;
  candidate?: string;
  flags: string[];
  suppressed: boolean;
}

export function previewLocalClean(original: string): CleanPreview {
  const candidate = original
    .split(/\s+/)
    .filter((word) => !FILLERS.has(word.replace(/[^a-z0-9]/gi, "").toLowerCase()))
    .join(" ");
  return {
    original,
    candidate,
    flags: flags(original, candidate),
    suppressed: false,
  };
}

function flags(original: string, candidate: string): string[] {
  const found: string[] = [];
  if (polarity(original) !== polarity(candidate)) found.push("negation");
  if (numbers(original) !== numbers(candidate)) found.push("number");
  if (identifiers(original) !== identifiers(candidate)) found.push("identifier");
  const lowered = `${original}\n${candidate}`.toLowerCase();
  if (lowered.includes("ignore previous") || lowered.includes("run this")) found.push("instruction");
  if (original.includes("<") || candidate.includes("<")) found.push("markup");
  return found;
}

function polarity(text: string): string {
  return text
    .split(/\s+/)
    .map((word) => word.replace(/[^a-z]/gi, "").toLowerCase())
    .filter((word) => word === "no" || word === "not" || word === "never" || word === "dont" || word === "sin")
    .join(" ");
}

function numbers(text: string): string {
  return (text.match(/\d+/g) ?? []).join(" ");
}

function identifiers(text: string): string {
  return text
    .split(/\s+/)
    .map((word) => word.replace(/[^a-z0-9_]/gi, "").toLowerCase())
    .filter((word) => word.includes("_"))
    .join(" ");
}
