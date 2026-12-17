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
});
