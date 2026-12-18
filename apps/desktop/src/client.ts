import { invoke } from "@tauri-apps/api/core";

import type { CommandResult, DesktopClient, PublicStatus } from "./types";

async function dispatch(body: Record<string, unknown>): Promise<Record<string, unknown>> {
  const raw = await invoke<string>("dispatch", { body: JSON.stringify(body) });
  return JSON.parse(raw) as Record<string, unknown>;
}

export function createClosedClient(): DesktopClient {
  let current: PublicStatus = {
    state: "idle",
    revision: 0,
    localOnly: true,
    microphone: "denied",
    accessibility: "denied",
    target: "unknown",
    shortcut: "alt+space",
    language: "es",
    message: "Microphone access is off. Recording stays closed.",
  };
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
        code: "MODEL_UNPINNED",
        message: "No pinned model file is on this Mac. Nothing was downloaded.",
      };
    },
    async resolveReview() {
      return { result: "discarded" } as CommandResult;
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
    async cancel() {
      return dispatch({
        v: 1,
        requestId: requestId(),
        command: "cancel",
      }) as Promise<CommandResult>;
    },
    async readReview() {
      return dispatch({
        v: 1,
        requestId: requestId(),
        command: "read_review",
        sessionId: "current",
        expectedRevision: 0,
      }) as Promise<CommandResult>;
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
      }) as Promise<CommandResult>;
    },
  };
}

function requestId(): string {
  return `r-${crypto.randomUUID()}`;
}
