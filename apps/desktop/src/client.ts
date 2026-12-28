import { invoke } from "@tauri-apps/api/core";

import type {
  Budget,
  CommandResult,
  DesktopClient,
  DictionaryEntry,
  DictionarySnapshot,
  PublicStatus,
  ReviewText,
  TermPreview,
  WritingPreview,
} from "./types";

async function dispatch(body: Record<string, unknown>): Promise<Record<string, unknown>> {
  const raw = await invoke<string>("dispatch", { body: JSON.stringify(body) });
  return JSON.parse(raw) as Record<string, unknown>;
}

function requestId(): string {
  return `r-${crypto.randomUUID()}`;
}

function unavailableBudget(): Budget {
  return {
    available: false,
    month: "",
    settledMicroUsd: 0,
    reservedMicroUsd: 0,
    remainingMicroUsd: 0,
    pauseAtUsd: 8,
    budgetUsd: 10,
    warningUsd: null,
    cloud: "disabled",
    paidCalls: "disabled",
    profile: "missing",
    rates: "unverified",
    routing: "unverified",
    logging: "unknown",
    candidateModel: "us.amazon.nova-2-lite-v1:0",
    candidateRegion: "us-east-1",
    foundationReady: false,
    liveInspection: "pending",
    liveDispatch: "refused",
    code: "LEDGER_UNAVAILABLE",
  };
}

function readBudget(body: Record<string, unknown>): Budget {
  if (body.code === "LEDGER_UNAVAILABLE" || body.available === false) {
    return { ...unavailableBudget(), ...readFoundation(body), code: "LEDGER_UNAVAILABLE" };
  }
  const settled = body.settledMicroUsd;
  const reserved = body.reservedMicroUsd;
  const remaining = body.remainingMicroUsd;
  const month = body.month;
  const pauseAtUsd = body.pauseAtUsd;
  const budgetUsd = body.budgetUsd;
  if (
    typeof settled !== "number" ||
    typeof reserved !== "number" ||
    typeof remaining !== "number" ||
    typeof month !== "string" ||
    typeof pauseAtUsd !== "number" ||
    typeof budgetUsd !== "number"
  ) {
    return unavailableBudget();
  }
  const warning = body.warningUsd;
  return {
    available: true,
    month,
    settledMicroUsd: settled,
    reservedMicroUsd: reserved,
    remainingMicroUsd: remaining,
    pauseAtUsd,
    budgetUsd,
    warningUsd: warning === 5 || warning === 7 ? warning : null,
    cloud: "disabled",
    paidCalls: "disabled",
    ...readFoundation(body),
  };
}

function readFoundation(body: Record<string, unknown>): Pick<
  Budget,
  | "profile"
  | "rates"
  | "routing"
  | "logging"
  | "candidateModel"
  | "candidateRegion"
  | "foundationReady"
  | "liveInspection"
  | "liveDispatch"
> {
  const rates = body.rates;
  const routing = body.routing;
  const logging = body.logging;
  return {
    profile: typeof body.profile === "string" ? body.profile : "missing",
    rates: rates === "verified" || rates === "expired" ? rates : "unverified",
    routing: routing === "verified" ? "verified" : "unverified",
    logging: logging === "off" || logging === "on" ? logging : "unknown",
    candidateModel:
      typeof body.candidateModel === "string"
        ? body.candidateModel
        : "us.amazon.nova-2-lite-v1:0",
    candidateRegion: typeof body.candidateRegion === "string" ? body.candidateRegion : "us-east-1",
    foundationReady: body.foundationReady === true,
    liveInspection: "pending",
    liveDispatch: "refused",
  };
}

function readEntries(value: unknown): DictionaryEntry[] {
  if (!Array.isArray(value)) {
    return [];
  }
  return value.flatMap((item) => {
    if (item === null || typeof item !== "object") {
      return [];
    }
    const record = item as Record<string, unknown>;
    if (typeof record.phrase !== "string" || typeof record.replacement !== "string") {
      return [];
    }
    return [{ phrase: record.phrase, replacement: record.replacement }];
  });
}

function readDictionary(body: Record<string, unknown>): DictionarySnapshot {
  const code = typeof body.code === "string" ? body.code : undefined;
  return { code, entries: code ? [] : readEntries(body.entries) };
}

function readTermPreview(body: Record<string, unknown>, original: string): TermPreview {
  const code = typeof body.code === "string" ? body.code : undefined;
  return {
    code,
    raw: typeof body.raw === "string" ? body.raw : original,
    developer: typeof body.developer === "string" ? body.developer : "",
    writes: typeof body.writes === "number" ? body.writes : 0,
    widerUse: body.widerUse === true,
    liveAi: body.liveAi === true,
  };
}

function readWriting(body: Record<string, unknown>, original: string): WritingPreview {
  const flags = Array.isArray(body.flags)
    ? body.flags.filter((flag): flag is string => typeof flag === "string")
    : [];
  return {
    code: typeof body.code === "string" ? body.code : undefined,
    mode: typeof body.mode === "string" ? body.mode : undefined,
    original: typeof body.original === "string" ? body.original : original,
    candidate: typeof body.candidate === "string" ? body.candidate : undefined,
    flags,
    suppressed: body.suppressed === true || typeof body.candidate !== "string",
    enabled: body.enabled === true,
    widerUse: body.widerUse === true,
    writes: typeof body.writes === "number" ? body.writes : 0,
    liveAi: body.liveAi === true,
  };
}

function closedStatus(): PublicStatus {
  return {
    state: "idle",
    revision: 0,
    localOnly: true,
    microphone: "denied",
    accessibility: "denied",
    microphonePrompt: "denied",
    accessibilityPrompt: "denied",
    target: "unknown",
    shortcut: "alt+space",
    language: "es",
    writingMode: "raw",
    widerUse: true,
    liveAi: false,
    professional: false,
    translate: false,
    developer: false,
    model: "unavailable",
    cloud: "disabled",
    message: "Microphone access is off. Recording stays closed.",
  };
}

export function createClosedClient(): DesktopClient {
  let current = closedStatus();
  return {
    async getStatus() {
      return current;
    },
    async configure(input) {
      const shortcut = input.shortcut.toLowerCase();
      if (shortcut.includes("meta") && shortcut.includes("space")) {
        return {
          code: "SHORTCUT_CONFLICT",
          message: "That shortcut conflicts with Spotlight.",
        };
      }
      if (shortcut.trim() === "escape") {
        return {
          code: "SHORTCUT_CONFLICT",
          message: "That shortcut conflicts with Cancel.",
        };
      }
      current = { ...current, shortcut: input.shortcut, language: input.language };
      return {};
    },
    async startLocalPreview() {
      return { code: "MICROPHONE_DENIED", message: current.message };
    },
    async stopCapture() {
      current = { ...current, state: "idle" };
      return {};
    },
    async requestMicrophone() {
      return { code: "MICROPHONE_DENIED", message: current.message };
    },
    async requestAccessibility() {
      return { code: "ACCESSIBILITY_DENIED", message: "Accessibility access is off." };
    },
    async openPrivacySettings() {
      return { code: "SETTINGS_UNAVAILABLE" };
    },
    async cancel() {
      current = { ...current, state: "idle" };
      return {};
    },
    async readReview() {
      return { code: "PERMISSION_DENIED" };
    },
    async readPractice() {
      return { original: "" };
    },
    async installModel() {
      return {
        code: "MODEL_MISSING",
        message: "The pinned model file is not on this Mac. Nothing was downloaded.",
      };
    },
    async resolveReview() {
      return { result: "discarded" } as CommandResult;
    },
    async getBudget() {
      return unavailableBudget();
    },
    async setCloudConsent() {
      return {
        code: "CLOUD_DISABLED",
        message: "Paid calls are disabled. Local dictation stays available.",
      };
    },
    async previewWriting(input) {
      return {
        code: "ENGINE_UNAVAILABLE",
        mode: input.mode,
        original: input.original,
        flags: [],
        suppressed: true,
        enabled: false,
        widerUse: false,
        writes: 0,
        liveAi: false,
      };
    },
    async setWritingMode() {
      return { code: "ENGINE_UNAVAILABLE", message: "The writing engine is unavailable." };
    },
    async setWritingSwitch() {
      return { code: "ENGINE_UNAVAILABLE", message: "The writing engine is unavailable." };
    },
    async listDictionary() {
      return { code: "DICTIONARY_UNAVAILABLE", entries: [] };
    },
    async addDictionaryEntry() {
      return { code: "DICTIONARY_UNAVAILABLE", entries: [] };
    },
    async editDictionaryEntry() {
      return { code: "DICTIONARY_UNAVAILABLE", entries: [] };
    },
    async removeDictionaryEntry() {
      return { code: "DICTIONARY_UNAVAILABLE", entries: [] };
    },
    async previewDictionary(input) {
      return {
        code: "DICTIONARY_UNAVAILABLE",
        raw: input.original,
        developer: "",
        writes: 0,
        widerUse: false,
        liveAi: false,
      };
    },
  };
}

export function createTauriClient(): DesktopClient {
  return {
    async getStatus() {
      const body = await dispatch({ v: 1, requestId: requestId(), command: "get_status" });
      return body as unknown as PublicStatus;
    },
    async configure(input) {
      return dispatch({
        v: 1,
        requestId: requestId(),
        command: "configure",
        language: input.language,
        shortcut: input.shortcut,
      }) as Promise<CommandResult>;
    },
    async startLocalPreview() {
      return dispatch({
        v: 1,
        requestId: requestId(),
        command: "start_local_preview",
        confirmed: true,
      }) as Promise<CommandResult>;
    },
    async stopCapture() {
      return dispatch({
        v: 1,
        requestId: requestId(),
        command: "stop_capture",
      }) as Promise<CommandResult>;
    },
    async requestMicrophone() {
      return dispatch({
        v: 1,
        requestId: requestId(),
        command: "request_microphone",
        confirmed: true,
      }) as Promise<CommandResult>;
    },
    async requestAccessibility() {
      return dispatch({
        v: 1,
        requestId: requestId(),
        command: "request_accessibility",
        confirmed: true,
      }) as Promise<CommandResult>;
    },
    async openPrivacySettings(input) {
      return dispatch({
        v: 1,
        requestId: requestId(),
        command: "open_privacy_settings",
        action: input.page,
      }) as Promise<CommandResult>;
    },
    async cancel() {
      return dispatch({
        v: 1,
        requestId: requestId(),
        command: "cancel",
      }) as Promise<CommandResult>;
    },
    async readReview(input) {
      return dispatch({
        v: 1,
        requestId: requestId(),
        command: "read_review",
        sessionId: "current",
        expectedRevision: 0,
        ...(input?.active ? { active: true } : {}),
      }) as Promise<ReviewText>;
    },
    async readPractice() {
      return dispatch({
        v: 1,
        requestId: requestId(),
        command: "read_practice",
      }) as Promise<CommandResult>;
    },
    async installModel(input) {
      return dispatch({
        v: 1,
        requestId: requestId(),
        command: "install_model",
        model: input.model,
        confirmed: input.confirmed,
      }) as Promise<CommandResult>;
    },
    async resolveReview(input) {
      return dispatch({
        v: 1,
        requestId: requestId(),
        command: "resolve_review",
        action: input.action,
        ...(input.text === undefined ? {} : { text: input.text }),
        ...(input.confirmed ? { confirmed: true } : {}),
      }) as Promise<CommandResult>;
    },
    async getBudget() {
      return readBudget(await dispatch({ v: 1, requestId: requestId(), command: "get_budget" }));
    },
    async setCloudConsent(input) {
      return dispatch({
        v: 1,
        requestId: requestId(),
        command: "set_cloud_consent",
        confirmed: input.enabled,
        expectedRevision: input.policyVersion,
      }) as Promise<CommandResult>;
    },
    async previewWriting(input) {
      const body = await dispatch({
        v: 1,
        requestId: requestId(),
        command: "preview_writing",
        mode: input.mode,
        original: input.original,
      });
      return readWriting(body, input.original);
    },
    async setWritingMode(input) {
      return dispatch({
        v: 1,
        requestId: requestId(),
        command: "set_writing_mode",
        mode: input.mode,
      }) as Promise<CommandResult>;
    },
    async setWritingSwitch(input) {
      return dispatch({
        v: 1,
        requestId: requestId(),
        command: "set_writing_switch",
        mode: input.mode,
        enabled: input.enabled,
      }) as Promise<CommandResult>;
    },
    async listDictionary() {
      return readDictionary(
        await dispatch({ v: 1, requestId: requestId(), command: "list_dictionary" }),
      );
    },
    async addDictionaryEntry(input) {
      return readDictionary(
        await dispatch({
          v: 1,
          requestId: requestId(),
          command: "add_dictionary_entry",
          phrase: input.phrase,
          replacement: input.replacement,
        }),
      );
    },
    async editDictionaryEntry(input) {
      return readDictionary(
        await dispatch({
          v: 1,
          requestId: requestId(),
          command: "edit_dictionary_entry",
          phrase: input.phrase,
          replacement: input.replacement,
        }),
      );
    },
    async removeDictionaryEntry(input) {
      return readDictionary(
        await dispatch({
          v: 1,
          requestId: requestId(),
          command: "remove_dictionary_entry",
          phrase: input.phrase,
        }),
      );
    },
    async previewDictionary(input) {
      const body = await dispatch({
        v: 1,
        requestId: requestId(),
        command: "preview_dictionary",
        original: input.original,
      });
      return readTermPreview(body, input.original);
    },
  };
}
