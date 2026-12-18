import { describe, expect, it } from "vitest";

import forged from "../../../../ipc-fixtures/read_review_forged.json";
import missing from "../../../../ipc-fixtures/missing_field.json";
import unknownField from "../../../../ipc-fixtures/unknown_field.json";
import unknownVersion from "../../../../ipc-fixtures/unknown_version.json";
import { parseCommand } from "./parse";

describe("ipc fixtures", () => {
  it("accepts a status command and ignores a forged role as authority", () => {
    const parsed = parseCommand(forged);
    expect(parsed).toEqual({ ok: true, command: "read_review" });
    expect(parsed).not.toHaveProperty("claimedRole");
    expect(parsed).not.toHaveProperty("role");
  });

  it("rejects unknown versions, missing fields and unknown fields", () => {
    for (const fixture of [unknownVersion, missing, unknownField]) {
      expect(parseCommand(fixture)).toEqual({ ok: false, code: "INVALID_PAYLOAD" });
    }
  });

  it("accepts a confirmed microphone request", () => {
    expect(
      parseCommand({
        v: 1,
        requestId: "r",
        command: "request_microphone",
        confirmed: true,
      }),
    ).toEqual({ ok: true, command: "request_microphone" });
  });

  it("accepts a writing preview and rejects a renderer-supplied path", () => {
    expect(
      parseCommand({
        v: 1,
        requestId: "r",
        command: "preview_writing",
        mode: "clean",
        original: "um",
      }),
    ).toEqual({ ok: true, command: "preview_writing" });
    expect(
      parseCommand({
        v: 1,
        requestId: "r",
        command: "add_dictionary_entry",
        phrase: "fast api",
        path: "/tmp/dictionary.tsv",
      }),
    ).toEqual({ ok: false, code: "INVALID_PAYLOAD" });
  });
});
