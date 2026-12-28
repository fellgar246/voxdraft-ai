export type ShellView = "main" | "overlay" | "review";

export type Phase = "idle" | "recording" | "decoding" | "reviewing" | "committing";

export type AccessState = "granted" | "denied";

export type PromptState = "granted" | "denied" | "undetermined";

export type TargetState =
  | "eligible"
  | "unknown"
  | "secure"
  | "excluded"
  | "terminal"
  | "selection";

export type WritingMode = "raw" | "clean" | "professional" | "translate" | "developer";

export interface PublicStatus {
  state: Phase;
  revision: number;
  localOnly: boolean;
  microphone: AccessState;
  accessibility: AccessState;
  microphonePrompt?: PromptState;
  accessibilityPrompt?: PromptState;
  accessibilityPage?: string;
  accessibilityScope?: "none" | "selected" | "all";
  target: TargetState;
  shortcut: string;
  shortcutNotice?: string | null;
  language: string;
  writingMode: WritingMode;
  widerUse: boolean;
  liveAi: boolean;
  professional: boolean;
  translate: boolean;
  developer: boolean;
  model: "ready" | "unavailable";
  activeModel?: "base" | "small" | null;
  cloud: "disabled";
  message: string;
  reviewWarning?: boolean;
}

export interface CommandResult {
  code?: string;
  message?: string;
  original?: string;
  result?: string;
  recovery?: string;
}

export type ReviewAction =
  | "accept"
  | "accept_candidate"
  | "accept_edit"
  | "copy"
  | "copy_candidate"
  | "copy_edit"
  | "discard";

export interface ReviewText extends CommandResult {
  candidate?: string | null;
  flags?: string[];
  writingMode?: WritingMode;
  expiresSoon?: boolean;
}

export interface DesktopClient {
  getStatus(): Promise<PublicStatus>;
  configure(input: { language: string; shortcut: string }): Promise<CommandResult>;
  startLocalPreview(): Promise<CommandResult>;
  stopCapture(): Promise<CommandResult>;
  requestMicrophone(): Promise<CommandResult>;
  requestAccessibility(): Promise<CommandResult>;
  openPrivacySettings(input: { page: "microphone" | "accessibility" }): Promise<CommandResult>;
  cancel(): Promise<CommandResult>;
  readReview(input?: { active: boolean }): Promise<ReviewText>;
  readPractice(): Promise<CommandResult>;
  installModel(input: { model: "base" | "small"; confirmed: boolean }): Promise<CommandResult>;
  resolveReview(input: { action: ReviewAction; confirmed?: boolean; text?: string }): Promise<CommandResult>;
  getBudget(): Promise<Budget>;
  setCloudConsent(input: { enabled: boolean; policyVersion: number }): Promise<CommandResult>;
  previewWriting(input: { mode: WritingMode; original: string }): Promise<WritingPreview>;
  setWritingMode(input: { mode: WritingMode }): Promise<CommandResult>;
  setWritingSwitch(input: {
    mode: "professional" | "translate" | "developer";
    enabled: boolean;
  }): Promise<CommandResult>;
  listDictionary(): Promise<DictionarySnapshot>;
  addDictionaryEntry(input: { phrase: string; replacement: string }): Promise<DictionarySnapshot>;
  editDictionaryEntry(input: { phrase: string; replacement: string }): Promise<DictionarySnapshot>;
  removeDictionaryEntry(input: { phrase: string }): Promise<DictionarySnapshot>;
  previewDictionary(input: { original: string }): Promise<TermPreview>;
}

export interface WritingPreview {
  code?: string;
  mode?: string;
  original: string;
  candidate?: string;
  flags: string[];
  suppressed: boolean;
  enabled: boolean;
  widerUse: boolean;
  writes: number;
  liveAi: boolean;
}

export interface DictionaryEntry {
  phrase: string;
  replacement: string;
}

export interface DictionarySnapshot {
  code?: string;
  entries: DictionaryEntry[];
}

export interface TermPreview {
  code?: string;
  raw: string;
  developer: string;
  writes: number;
  widerUse: boolean;
  liveAi: boolean;
}

export interface Budget {
  available: boolean;
  month: string;
  settledMicroUsd: number;
  reservedMicroUsd: number;
  remainingMicroUsd: number;
  pauseAtUsd: number;
  budgetUsd: number;
  warningUsd: 5 | 7 | null;
  cloud: "disabled";
  paidCalls: "disabled";
  profile: string;
  rates: "unverified" | "expired" | "verified";
  routing: "unverified" | "verified";
  logging: "unknown" | "off" | "on";
  candidateModel: string;
  candidateRegion: string;
  foundationReady: boolean;
  liveInspection: "pending";
  liveDispatch: "refused";
  code?: string;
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
