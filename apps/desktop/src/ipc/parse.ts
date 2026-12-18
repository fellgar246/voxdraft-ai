const ALLOWED = new Set([
  "v",
  "requestId",
  "command",
  "claimedRole",
  "sessionId",
  "expectedRevision",
  "language",
  "shortcut",
  "confirmed",
  "action",
  "model",
  "mode",
  "original",
  "phrase",
  "replacement",
  "enabled",
]);

export type ParseResult =
  | { ok: true; command: string }
  | { ok: false; code: "INVALID_PAYLOAD" };

/** Validates a command body. The claimed window role is not an authority. */
export function parseCommand(value: unknown): ParseResult {
  if (value === null || typeof value !== "object" || Array.isArray(value)) {
    return { ok: false, code: "INVALID_PAYLOAD" };
  }
  const record = value as Record<string, unknown>;
  for (const key of Object.keys(record)) {
    if (!ALLOWED.has(key)) {
      return { ok: false, code: "INVALID_PAYLOAD" };
    }
  }
  if (record.v !== 1) {
    return { ok: false, code: "INVALID_PAYLOAD" };
  }
  if (typeof record.requestId !== "string" || record.requestId.length === 0) {
    return { ok: false, code: "INVALID_PAYLOAD" };
  }
  if (typeof record.command !== "string" || record.command.length === 0) {
    return { ok: false, code: "INVALID_PAYLOAD" };
  }
  return { ok: true, command: record.command };
}
