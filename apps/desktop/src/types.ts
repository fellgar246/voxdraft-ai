export type ShellView = "main" | "overlay" | "review";

export type Phase = "idle" | "recording" | "decoding" | "reviewing" | "committing";

export type AccessState = "granted" | "denied";

export type TargetState =
  | "eligible"
  | "unknown"
  | "secure"
  | "excluded"
  | "terminal"
  | "selection";

export interface PublicStatus {
  state: Phase;
  revision: number;
  localOnly: boolean;
  microphone: AccessState;
  accessibility: AccessState;
  target: TargetState;
  shortcut: string;
  language: string;
  message: string;
  reviewWarning?: boolean;
}

export interface CommandResult {
  code?: string;
  message?: string;
  original?: string;
  result?: string;
}

export interface DesktopClient {
  getStatus(): Promise<PublicStatus>;
  configure(input: { language: string; shortcut: string }): Promise<CommandResult>;
  startLocalPreview(): Promise<CommandResult>;
  cancel(): Promise<CommandResult>;
  readReview(): Promise<CommandResult>;
  readPractice(): Promise<CommandResult>;
  installModel(input: { model: "base" | "small"; confirmed: boolean }): Promise<CommandResult>;
  resolveReview(input: { action: "accept" | "copy" | "discard" }): Promise<CommandResult>;
  getBudget(): Promise<Budget>;
  setCloudConsent(input: { enabled: boolean; policyVersion: number }): Promise<CommandResult>;
  previewClean(input: { original: string }): Promise<CleanPreview>;
}

export type { CleanPreview } from "./clean";

export interface Budget {
  month: string;
  settledMicroUsd: number;
  reservedMicroUsd: number;
  pauseAtUsd: number;
  budgetUsd: number;
  paidCalls: "disabled";
}

export const destinations = [
  { id: "home", label: "Home" },
  { id: "dictation", label: "Dictation" },
  { id: "writing", label: "Writing" },
  { id: "dictionary", label: "Dictionary" },
  { id: "models", label: "Models" },
  { id: "privacy", label: "Privacy & usage" },
] as const;

export type DestinationId = (typeof destinations)[number]["id"];
