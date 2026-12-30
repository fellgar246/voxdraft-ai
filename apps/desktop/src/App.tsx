import { useEffect, useRef, useState } from "react";
import {
  BookA,
  Box,
  Home,
  Mic,
  PenLine,
  Shield,
  type LucideIcon,
} from "lucide-react";

import type {
  Budget,
  DesktopClient,
  DestinationId,
  DictionaryEntry,
  PublicStatus,
  ReviewAction,
  ShellView,
  TermPreview,
  WritingMode,
  WritingPreview,
} from "./types";
import { destinations } from "./types";

const icons: Record<DestinationId, LucideIcon> = {
  home: Home,
  dictation: Mic,
  writing: PenLine,
  dictionary: BookA,
  models: Box,
  privacy: Shield,
};

interface AppProps {
  client: DesktopClient;
  view?: ShellView;
  initialStatus?: PublicStatus;
}

export function App({ client, view = "main", initialStatus }: AppProps) {
  const [status, setStatus] = useState<PublicStatus | null>(initialStatus ?? null);
  const [destination, setDestination] = useState<DestinationId>("home");
  const reducedMotion = useReducedMotion();

  useEffect(() => {
    if (initialStatus || view === "review") {
      return;
    }
    let cancelled = false;
    const refresh = () => {
      void client.getStatus().then((next) => {
        if (!cancelled) {
          setStatus(next);
        }
      });
    };
    refresh();
    const timer = window.setInterval(refresh, view === "overlay" ? 50 : 250);
    return () => {
      cancelled = true;
      window.clearInterval(timer);
    };
  }, [client, initialStatus, view]);

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      // While an accent is being composed, Escape belongs to the text field.
      if (event.key === "Escape" && !event.isComposing) {
        void client.cancel().then(() => client.getStatus().then(setStatus));
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [client]);

  if (view === "overlay") {
    return (
      <div className="overlay-shell">
        <RecorderCapsule status={status} />
      </div>
    );
  }
  if (view === "review") {
    return <Review client={client} />;
  }

  return (
    <main className={reducedMotion ? "shell reduce-motion" : "shell"}>
      <aside>
        <div className="brand">
          <span className="mark" aria-hidden="true">
            V
          </span>
          VoxDraft
        </div>
        <nav aria-label="Sections">
          {destinations.map((item) => {
            const Icon = icons[item.id];
            return (
              <button
                key={item.id}
                type="button"
                aria-pressed={destination === item.id}
                onClick={() => setDestination(item.id)}
              >
                <Icon aria-hidden="true" size={16} />
                {item.label}
              </button>
            );
          })}
        </nav>
        <p className="side-note">
          {status?.model === "ready" ? "Local model ready" : "Local model not installed"}
        </p>
      </aside>
      <section>
        {status ? (
          <Screen
            destination={destination}
            status={status}
            client={client}
            onStatus={setStatus}
            onNavigate={setDestination}
          />
        ) : (
          <p>Loading status…</p>
        )}
      </section>
    </main>
  );
}

function Screen({
  destination,
  status,
  client,
  onStatus,
  onNavigate,
}: {
  destination: DestinationId;
  status: PublicStatus;
  client: DesktopClient;
  onStatus: (status: PublicStatus) => void;
  onNavigate: (destination: DestinationId) => void;
}) {
  if (destination === "dictation") {
    return <Dictation client={client} status={status} onStatus={onStatus} />;
  }
  if (destination === "writing") {
    return <Writing client={client} status={status} onStatus={onStatus} />;
  }
  if (destination === "dictionary") {
    return <DictionaryScreen client={client} />;
  }
  if (destination === "models") {
    return <Models client={client} status={status} onStatus={onStatus} />;
  }
  if (destination === "privacy") {
    return <Privacy client={client} />;
  }
  return <HomeScreen status={status} client={client} onStatus={onStatus} onNavigate={onNavigate} />;
}

function HomeScreen({
  status,
  client,
  onStatus,
  onNavigate,
}: {
  status: PublicStatus;
  client: DesktopClient;
  onStatus: (status: PublicStatus) => void;
  onNavigate: (destination: DestinationId) => void;
}) {
  const [pending, setPending] = useState<"start" | "stop" | null>(null);
  const sessionBusy = status.state !== "idle" || pending !== null;
  const previewAllowed = canPreview(status) && !sessionBusy;
  const readiness = describeReadiness(status);
  const activity = homeActivity(status, pending);
  return (
    <>
      <p className="tag">{readiness.tag}</p>
      <h1>{readiness.title}</h1>
      <p>Hold {shortcutLabel(status.shortcut)} to speak. Release to finish.</p>
      <p role="status">{activity ?? status.message}</p>
      {status.shortcutNotice ? (
        <p className="warning">The shortcut did not start. {status.shortcutNotice}</p>
      ) : null}
      <PermissionRows status={status} client={client} onStatus={onStatus} />
      <article className="card">
        <h2>Practice dictation</h2>
        <p>
          {status.language === "es" ? "Spanish" : "English"} · {modeLabel(status.writingMode)}
          {status.widerUse ? "" : " · not for wider use"} · Local ·{" "}
          {status.liveAi ? "Live AI is not available in this build." : "Live AI off"}
        </p>
        <PracticeField client={client} state={status.state} />
        <div className="row">
          <button
            type="button"
            className="primary"
            disabled={!previewAllowed}
            aria-busy={pending === "start"}
            onClick={() => {
              if (!previewAllowed) {
                return;
              }
              setPending("start");
              void (async () => {
                try {
                  await client.startLocalPreview();
                  onStatus(await client.getStatus());
                } finally {
                  setPending(null);
                }
              })();
            }}
          >
            {pending === "start" ? "Starting…" : "Start local preview"}
          </button>
          {status.state === "recording" ||
          status.state === "decoding" ||
          pending === "stop" ? (
            <button
              type="button"
              disabled={pending === "stop" || status.state === "decoding"}
              aria-busy={pending === "stop" || status.state === "decoding"}
              onClick={() => {
                if (pending === "stop" || status.state !== "recording") {
                  return;
                }
                setPending("stop");
                void (async () => {
                  try {
                    await client.stopCapture();
                    let next = await client.getStatus();
                    onStatus(next);
                    while (next.state === "decoding") {
                      await wait(100);
                      next = await client.getStatus();
                      onStatus(next);
                    }
                  } finally {
                    setPending(null);
                  }
                })();
              }}
            >
              {pending === "stop" || status.state === "decoding" ? "Closing…" : "Stop capture"}
            </button>
          ) : null}
          {pending !== null || status.state === "decoding" ? (
            <span className="busy" aria-hidden="true" />
          ) : null}
          <button type="button" onClick={() => onNavigate("dictation")}>
            Dictation settings
          </button>
        </div>
      </article>
      <h2>Current setup</h2>
      <p>Local processing · History off · Cloud off</p>
    </>
  );
}

function homeActivity(
  status: PublicStatus,
  pending: "start" | "stop" | null,
): string | null {
  if (pending === "start") {
    return "Starting local preview…";
  }
  if (pending === "stop" || status.state === "decoding") {
    return "Closing the recording…";
  }
  if (status.state === "recording") {
    return "Recording. Stop capture when you finish.";
  }
  return null;
}

function PracticeField({ client, state }: { client: DesktopClient; state: PublicStatus["state"] }) {
  const [text, setText] = useState("");
  useEffect(() => {
    void client.readPractice().then((result) => {
      if (!result.code && result.original !== undefined) {
        setText(result.original);
      }
    });
  }, [client, state]);
  return (
    <label>
      Practice text
      <textarea readOnly value={text} />
    </label>
  );
}

function Models({
  client,
  status,
  onStatus,
}: {
  client: DesktopClient;
  status: PublicStatus;
  onStatus: (status: PublicStatus) => void;
}) {
  const [consent, setConsent] = useState(false);
  const [selected, setSelected] = useState<"base" | "small">(status.activeModel ?? "base");
  const [notice, setNotice] = useState<string | null>(null);
  const catalogue = [
    [
      "base",
      "Whisper Base",
      "148 MB",
      "models/ggml-base.bin",
      "60ed5bc3dd14eea856493d334349b405782ddcaf0028d4b5df4088345fba2efe",
    ],
    [
      "small",
      "Whisper Small",
      "488 MB",
      "models/ggml-small.bin",
      "1be3a9b2063867b937e64e2ec7483364a79917e157fa98c5d94b5c1fffea987b",
    ],
  ] as const;
  return (
    <>
      <h1>Models</h1>
      <p>
        {status.model === "ready"
          ? `${activeModelName(status.activeModel)} is active.`
          : "No local model is installed. Recognition stays unavailable until a verified file is activated."}
      </p>
      <p>Speech quality stays pending. The ten-clip comparison is not an acceptance pass. No model is chosen.</p>
      <p>Warm latency stays pending.</p>
      {catalogue.map(([id, name, size, destination, digest]) => (
        <article className="card" key={id}>
          <h2>{name}</h2>
          <p>
            Source: https://huggingface.co/ggerganov/whisper.cpp. Size: {size}. Destination:{" "}
            {destination}.
          </p>
          <p>SHA-256: {digest}</p>
          <p>
            After consent, a matching local file is activated. If that file is missing, only this
            pinned object is downloaded.
          </p>
          <button type="button" aria-pressed={selected === id} onClick={() => setSelected(id)}>
            Use {name}
          </button>
        </article>
      ))}
      <label>
        <input
          type="checkbox"
          checked={consent}
          onChange={(event) => setConsent(event.target.checked)}
        />
        Install only a file whose digest is already pinned
      </label>
      <button
        type="button"
        disabled={!consent}
        onClick={() => {
          if (!consent) {
            return;
          }
          void client.installModel({ model: selected, confirmed: true }).then(async (result) => {
            if (result.code) {
              setNotice(result.message ?? installMessage(result.code));
              return;
            }
            setNotice("The verified model is active.");
            onStatus(await client.getStatus());
          });
        }}
      >
        Install verified file
      </button>
      {notice ? <p className="warning">{notice}</p> : null}
    </>
  );
}

function activeModelName(model: PublicStatus["activeModel"]): string {
  switch (model) {
    case "base":
      return "Whisper Base";
    case "small":
      return "Whisper Small";
    default:
      return "A local model";
  }
}

function installMessage(code: string): string {
  switch (code) {
    case "MODEL_MISSING":
      return "The pinned model file is not on this Mac. Nothing was downloaded.";
    case "MODEL_DIGEST":
      return "The file did not match the pinned digest. The previous model was kept.";
    case "MODEL_DOWNLOAD":
      return "The pinned file could not be downloaded. Nothing was activated.";
    case "MODEL_LOAD":
      return "The verified file could not be loaded. The previous model was kept.";
    case "CONSENT_REQUIRED":
      return "Install needs explicit consent.";
    default:
      return "The model was not installed.";
  }
}

const SAMPLE = "use fast api in rapidapi";

function DictionaryScreen({ client }: { client: DesktopClient }) {
  const [entries, setEntries] = useState<DictionaryEntry[]>([]);
  const [phrase, setPhrase] = useState("fast api");
  const [replacement, setReplacement] = useState("FastAPI");
  const [editing, setEditing] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const [preview, setPreview] = useState<TermPreview | null>(null);

  async function refresh() {
    const listed = await client.listDictionary();
    if (listed.code) {
      setEntries([]);
      setPreview(null);
      setNotice(dictionaryMessage(listed.code));
      return;
    }
    setEntries(listed.entries);
    const terms = await client.previewDictionary({ original: SAMPLE });
    if (terms.code || terms.writes !== 0 || terms.liveAi) {
      setPreview(null);
      setNotice(dictionaryMessage(terms.code ?? "DICTIONARY_UNAVAILABLE"));
      return;
    }
    setPreview(terms);
  }

  useEffect(() => {
    void refresh();
  }, [client]);

  return (
    <>
      <h1>Dictionary</h1>
      <p>Whole phrases replace exact speech. Substrings stay unchanged. Raw stays unchanged.</p>
      <article className="card">
        <label>
          Phrase
          <input value={phrase} onChange={(event) => setPhrase(event.target.value)} />
        </label>
        <label>
          Replacement
          <input value={replacement} onChange={(event) => setReplacement(event.target.value)} />
        </label>
        <button
          type="button"
          onClick={() => {
            void (async () => {
              const result = editing
                ? await client.editDictionaryEntry({ phrase, replacement })
                : await client.addDictionaryEntry({ phrase, replacement });
              if (result.code) {
                setNotice(dictionaryMessage(result.code));
                return;
              }
              setEditing(false);
              setNotice(
                editing
                  ? "Mapping updated. Nothing is inserted automatically."
                  : "Mapping added. Nothing is inserted automatically.",
              );
              await refresh();
            })();
          }}
        >
          {editing ? "Save mapping" : "Add mapping"}
        </button>
        {entries.map((entry) => (
          <p key={entry.phrase}>
            {entry.phrase} → {entry.replacement}{" "}
            <button
              type="button"
              onClick={() => {
                setPhrase(entry.phrase);
                setReplacement(entry.replacement);
                setEditing(true);
              }}
            >
              Edit {entry.phrase}
            </button>
            <button
              type="button"
              onClick={() => {
                void (async () => {
                  const result = await client.removeDictionaryEntry({ phrase: entry.phrase });
                  if (result.code) {
                    setNotice(dictionaryMessage(result.code));
                    return;
                  }
                  setEditing(false);
                  setNotice("Mapping removed. Raw stays unchanged.");
                  await refresh();
                })();
              }}
            >
              Remove {entry.phrase}
            </button>
          </p>
        ))}
        {preview ? (
          <>
            <p>{`Raw: ${preview.raw}`}</p>
            <p>{`Developer: ${preview.developer}`}</p>
          </>
        ) : null}
        {notice ? <p className="warning">{notice}</p> : null}
      </article>
    </>
  );
}

function Writing({
  client,
  status,
  onStatus,
}: {
  client: DesktopClient;
  status: PublicStatus;
  onStatus: (status: PublicStatus) => void;
}) {
  const [notice, setNotice] = useState<string | null>(null);
  const [modeNotice, setModeNotice] = useState<string | null>(null);
  const [extended, setExtended] = useState<WritingPreview | null>(null);
  return (
    <>
      <h1>Writing</h1>
      <p>
        Selected mode: {modeLabel(status.writingMode)}.{" "}
        {status.widerUse ? "Available for local use." : "Not available for wider use."}{" "}
        {status.liveAi ? "Live AI is not available in this build." : "This is not live AI."}
      </p>
      {modeNotice ? <p className="warning">{modeNotice}</p> : null}
      <article className="card">
        <h2>Raw</h2>
        <p>Original wording stays on this Mac.</p>
        <button
          type="button"
          aria-pressed={status.writingMode === "raw"}
          onClick={() => void chooseMode(client, "raw", onStatus).then(setModeNotice)}
        >
          {status.writingMode === "raw" ? "Using Raw" : "Use Raw"}
        </button>
      </article>
      <article className="card">
        <h2>Clean</h2>
        <p>Local cleanup removes fillers. Review shows the result beside the original, and you choose which one to use.</p>
        <p>Cloud rewrite stays off. Local cleanup is shown.</p>
        <p>Changed negation, numbers, or identifiers stay in review.</p>
        <button
          type="button"
          aria-pressed={status.writingMode === "clean"}
          onClick={() => void chooseMode(client, "clean", onStatus).then(setModeNotice)}
        >
          {status.writingMode === "clean" ? "Using Clean" : "Use Clean"}
        </button>
        <button
          type="button"
          onClick={() => {
            void client.previewWriting({ mode: "clean", original: "um no borres user_id" }).then((result) => {
              setNotice(previewCopy(result));
            });
          }}
        >
          Preview local cleanup
        </button>
        {notice ? <p className="warning">{notice}</p> : null}
      </article>
      <ExtendedModes client={client} status={status} onStatus={onStatus} preview={extended} onPreview={setExtended} />
    </>
  );
}

function ExtendedModes({
  client,
  status,
  onStatus,
  preview,
  onPreview,
}: {
  client: DesktopClient;
  status: PublicStatus;
  onStatus: (status: PublicStatus) => void;
  preview: WritingPreview | null;
  onPreview: (preview: WritingPreview | null) => void;
}) {
  const samples = {
    professional: "please review the change",
    translate: "Traduce el campo user_id",
    developer: SAMPLE,
  } as const;
  async function toggle(mode: keyof typeof samples, enabled: boolean) {
    const result = await client.setWritingSwitch({ mode, enabled });
    if (result.code) {
      onPreview({
        code: result.code,
        original: samples[mode],
        flags: [],
        suppressed: true,
        enabled: false,
        widerUse: false,
        writes: 0,
        liveAi: false,
      });
      return;
    }
    onStatus(await client.getStatus());
    if (!enabled) {
      onPreview(null);
      return;
    }
    onPreview(await client.previewWriting({ mode, original: samples[mode] }));
  }
  return (
    <article className="card">
      <h2>Professional, translate, developer</h2>
      <p>These modes stay off for wider use until the held-out evaluation. Paid calls stay disabled. This is not live AI.</p>
      <p>Rewrite evaluation stays pending. Synthetic fixtures are not an acceptance pass.</p>
      <p>Meaning preservation is not claimed.</p>
      <label>
        <input
          type="checkbox"
          checked={status.professional}
          onChange={(event) => void toggle("professional", event.target.checked)}
        />
        Professional
      </label>
      <label>
        <input
          type="checkbox"
          checked={status.translate}
          onChange={(event) => void toggle("translate", event.target.checked)}
        />
        Translate
      </label>
      <label>
        <input
          type="checkbox"
          checked={status.developer}
          onChange={(event) => void toggle("developer", event.target.checked)}
        />
        Developer
      </label>
      {preview ? <p>{previewCopy(preview)}</p> : null}
    </article>
  );
}

function Privacy({ client }: { client: DesktopClient }) {
  const [budget, setBudget] = useState<Budget | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  useEffect(() => {
    void client.getBudget().then(setBudget);
  }, [client]);
  return (
    <>
      <h1>Privacy & usage</h1>
      <article className="card">
        <h2>Cloud editing</h2>
        <p>
          Off by default. A later opt-in would send only the final transcript to US East (N.
          Virginia). Paid calls are disabled in this build.
        </p>
        <p>Cloud editing is off. Local dictation stays available.</p>
        {budget ? (
          <>
            <p>{`Profile ${budget.profile}`}</p>
            <p>{`Rates ${budget.rates}`}</p>
            <p>{`Routing ${budget.routing}`}</p>
            <p>{`Content logging ${budget.logging}`}</p>
            <p>{`Candidate ${budget.candidateModel} from ${budget.candidateRegion}`}</p>
            <p>The foundation is incomplete. Paid calls stay disabled.</p>
            <p>Live AWS inspection is pending.</p>
          </>
        ) : null}
        <button
          type="button"
          onClick={() => {
            void client.setCloudConsent({ enabled: true, policyVersion: 1 }).then((result) => {
              setNotice(result.message ?? "Cloud editing stayed off.");
            });
          }}
        >
          Review cloud consent
        </button>
        {notice ? <p className="warning">{notice}</p> : null}
      </article>
      <article className="card">
        <h2>Speech history</h2>
        <p>Off. Audio and transcripts stay in memory for the current attempt.</p>
      </article>
      <article className="card">
        <h2>Estimated spend</h2>
        {budget?.available ? (
          <>
            <p>{`Billing month ${budget.month} UTC`}</p>
            <p>{`Settled ${formatUsd(budget.settledMicroUsd)}`}</p>
            <p>{`Pending ${formatUsd(budget.reservedMicroUsd)}`}</p>
            <p>{`Remaining operational allowance ${formatUsd(budget.remainingMicroUsd)}`}</p>
            <p>{`Monthly project budget $${budget.budgetUsd}`}</p>
            <p>{`${formatUsd(budget.settledMicroUsd + budget.reservedMicroUsd)} of $${budget.budgetUsd}. Reserved ${formatUsd(budget.reservedMicroUsd)}.`}</p>
            {budget.warningUsd ? <p className="warning">{`Spend has reached $${budget.warningUsd}.`}</p> : null}
            <p className="warning">{`Cloud editing pauses at $${budget.pauseAtUsd}. The $${budget.budgetUsd} project budget keeps $2 unused. Local dictation stays available.`}</p>
          </>
        ) : (
          <p className="warning">
            The spend ledger is unavailable. Cloud editing stays off. Accounting was not reset.
          </p>
        )}
      </article>
      <article className="card">
        <h2>Excluded apps</h2>
        <p>Secure fields and apps on this list never open the microphone.</p>
      </article>
      <article className="card">
        <h2>Local package</h2>
        <p>A local macOS bundle can be inspected on this Mac. It is not a signed beta.</p>
        <p>This Mac continues with the local ad-hoc package for personal use.</p>
        <p>Distribution stays refused until a Developer ID signature is verified.</p>
        <p>Signing, notarisation, and the physical device checks stay pending.</p>
      </article>
    </>
  );
}

async function chooseMode(
  client: DesktopClient,
  mode: WritingMode,
  onStatus: (status: PublicStatus) => void,
): Promise<string | null> {
  const result = await client.setWritingMode({ mode });
  onStatus(await client.getStatus());
  return result.code ? (result.message ?? "The writing mode could not be changed.") : null;
}

function previewCopy(result: WritingPreview): string {
  if (result.writes !== 0 || result.liveAi) {
    return "This preview was refused. Nothing is inserted automatically.";
  }
  if (result.code) {
    return "The writing engine is unavailable. Nothing is inserted automatically. This is not live AI.";
  }
  if (result.suppressed || !result.candidate) {
    const reason = result.widerUse ? "" : " Not available for wider use.";
    return `Original kept. ${result.original}.${reason} Nothing is inserted automatically. This is not live AI.`;
  }
  const flags = result.flags.length > 0 ? ` Flags: ${result.flags.join(", ")}.` : "";
  const gate = result.widerUse ? "" : " Not available for wider use.";
  return `Original: ${result.original} Candidate: ${result.candidate}.${flags}${gate} Nothing is inserted automatically. This is not live AI.`;
}

function dictionaryMessage(code: string): string {
  switch (code) {
    case "DICTIONARY_DUPLICATE":
      return "That phrase already exists.";
    case "DICTIONARY_EMPTY":
      return "Enter a whole phrase and a replacement.";
    case "DICTIONARY_MISSING":
      return "That phrase is not in the dictionary.";
    case "DICTIONARY_UNAVAILABLE":
      return "The dictionary is unavailable on this Mac.";
    case "DICTIONARY_REJECTED":
      return "That phrase cannot be saved.";
    default:
      return "The dictionary could not be changed.";
  }
}

function modeLabel(mode: WritingMode): string {
  switch (mode) {
    case "clean":
      return "Clean";
    case "professional":
      return "Professional";
    case "translate":
      return "Translate";
    case "developer":
      return "Developer";
    default:
      return "Raw";
  }
}

function describeReadiness(status: PublicStatus): { tag: string; title: string } {
  if (status.microphone !== "granted") {
    return { tag: "Microphone off", title: "Recording stays closed" };
  }
  if (status.model !== "ready") {
    return { tag: "Model not installed", title: "Dictation needs a local model" };
  }
  if (status.target === "secure" || status.target === "excluded") {
    return { tag: "Recording closed", title: "This destination is blocked" };
  }
  return { tag: "Ready on this Mac", title: "Ready to dictate" };
}

function formatUsd(micro: number): string {
  const cents = Math.round(micro / 10_000);
  const whole = Math.trunc(cents / 100);
  const fraction = String(Math.abs(cents % 100)).padStart(2, "0");
  return `$${whole}.${fraction}`;
}

function wait(ms: number): Promise<void> {
  return new Promise((resolve) => {
    window.setTimeout(resolve, ms);
  });
}

function reviewResult(
  action: ReviewAction,
  result: { code?: string; result?: string; recovery?: string },
): string {
  if (result.code === "TARGET_CHANGED" || result.recovery === "copy") {
    return "Insertion is unavailable. Copy the text.";
  }
  if (result.code === "WRITE_UNKNOWN") {
    return "The write could not be confirmed. Copy the text. Accept will not retry.";
  }
  if (result.code === "REVIEW_REQUIRED") {
    return "Check each flagged change before you accept the cleaned text.";
  }
  if (result.code) {
    return "That review action was refused. Copy the text if it is still visible.";
  }
  if (action === "copy" || action === "copy_candidate" || action === "copy_edit" || result.result === "copied") {
    return "Copied. Nothing was inserted automatically.";
  }
  if (action === "discard" || result.result === "discarded") {
    return "Discarded. Nothing was inserted.";
  }
  if (result.result === "written") {
    return "Inserted once into the original field.";
  }
  return "Accept inserts once if the original field is unchanged. Otherwise copy the text.";
}

function useReducedMotion(): boolean {
  const [reduced, setReduced] = useState(false);
  useEffect(() => {
    if (typeof window.matchMedia !== "function") {
      return;
    }
    const query = window.matchMedia("(prefers-reduced-motion: reduce)");
    setReduced(query.matches);
  }, []);
  return reduced;
}

function PermissionRows({
  status,
  client,
  onStatus,
}: {
  status: PublicStatus;
  client: DesktopClient;
  onStatus: (status: PublicStatus) => void;
}) {
  const microphone = status.microphonePrompt ?? status.microphone;
  const accessibility = status.accessibilityPrompt ?? status.accessibility;
  const page = status.accessibilityPage ?? "Accessibility";
  const perApp = page !== "Accessibility";
  const [asked, setAsked] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const openSettings = (page: "microphone" | "accessibility") => {
    void client.openPrivacySettings({ page }).then((result) => {
      setNotice(
        result.code
          ? "System Settings did not open. Open it yourself, then choose Privacy & Security."
          : null,
      );
    });
  };
  return (
    <div className="card">
      <p>
        Microphone access:{" "}
        {microphone === "granted"
          ? "allowed"
          : microphone === "undetermined"
            ? "not requested"
            : "off"}
      </p>
      {microphone === "denied" ? (
        <>
          <p>macOS asks only once. Turn on VoxDraft in Microphone settings.</p>
          <button type="button" onClick={() => openSettings("microphone")}>
            Open Microphone settings
          </button>
        </>
      ) : null}
      {microphone === "undetermined" ? (
        <button
          type="button"
          onClick={() => {
            void client.requestMicrophone().then(() => client.getStatus().then(onStatus));
          }}
        >
          Allow microphone
        </button>
      ) : null}
      <p>
        Accessibility access:{" "}
        {accessibility !== "granted"
          ? "off"
          : status.accessibilityScope === "selected"
            ? `allowed for the apps you chose. Add others in ${page}.`
            : "allowed"}
      </p>
      {accessibility !== "granted" ? (
        <button
          type="button"
          onClick={() => {
            void client.requestAccessibility().then(() => {
              setAsked(true);
              // From macOS 27.3 the request shows no dialog. It only lists VoxDraft as recently requested.
              if (perApp) {
                openSettings("accessibility");
              }
              return client.getStatus().then(onStatus);
            });
          }}
        >
          Allow accessibility
        </button>
      ) : null}
      {accessibility !== "granted" && asked ? (
        <div role="status">
          {perApp ? (
            <p>
              This version of macOS does not ask in a dialog. In {page}, press the plus button and add VoxDraft. Then
              choose only the apps where you want to dictate. VoxDraft does not need to control your entire Mac.
            </p>
          ) : (
            <p>If macOS did not ask, open {page} in System Settings and add VoxDraft with the plus button.</p>
          )}
          <p>If VoxDraft is already listed, that entry can belong to an earlier build. Remove it first with the minus button.</p>
          <button type="button" onClick={() => openSettings("accessibility")}>
            Open {page} settings
          </button>
        </div>
      ) : null}
      {notice ? <p className="warning">{notice}</p> : null}
      <p>
        Accessibility is used only to inspect the destination and insert text. The shortcut needs it. Preview stays
        available without it.
      </p>
    </div>
  );
}

function canPreview(status: PublicStatus): boolean {
  if (status.microphone === "denied" || status.model !== "ready") {
    return false;
  }
  return status.target !== "secure" && status.target !== "excluded";
}

function Dictation({
  client,
  status,
  onStatus,
}: {
  client: DesktopClient;
  status: PublicStatus;
  onStatus: (status: PublicStatus) => void;
}) {
  const [shortcut, setShortcut] = useState(status.shortcut);
  const [language, setLanguage] = useState(status.language);
  const [notice, setNotice] = useState<string | null>(null);
  return (
    <>
      <h1>Dictation</h1>
      <form
        className="card"
        onSubmit={(event) => {
          event.preventDefault();
          void client.configure({ language, shortcut }).then(async (result) => {
            if (result.code) {
              setNotice(result.message ?? "That shortcut is unavailable.");
              return;
            }
            setNotice(null);
            onStatus(await client.getStatus());
          });
        }}
      >
        <label>
          Shortcut
          <input value={shortcut} onChange={(event) => setShortcut(event.target.value)} />
        </label>
        <label>
          Language
          <select value={language} onChange={(event) => setLanguage(event.target.value)}>
            <option value="es">Spanish</option>
            <option value="en">English</option>
          </select>
        </label>
        <p>Microphone: {status.microphone === "granted" ? "allowed" : "off"}</p>
        <PermissionRows status={status} client={client} onStatus={onStatus} />
        {notice ? <p className="warning">{notice}</p> : null}
        <button type="submit" className="primary">
          Save shortcut
        </button>
      </form>
    </>
  );
}

export function RecorderCapsule({ status }: { status: PublicStatus | null }) {
  const decoding = status?.state === "decoding";
  return (
    <div className="capsule" role="status">
      {decoding ? <span className="busy" aria-hidden="true" /> : null}
      <span>{capsuleLabel(status)}</span>
    </div>
  );
}

function capsuleLabel(status: PublicStatus | null): string {
  if (status?.state === "recording") {
    return "Recording";
  }
  if (status?.state === "decoding") {
    return "Closing…";
  }
  if (status?.state === "reviewing") {
    return "Review";
  }
  if (status?.state === "committing") {
    return "Saving";
  }
  if (!status || status.microphone !== "granted" || status.model !== "ready") {
    return "Unavailable";
  }
  return "Idle";
}

function Review({ client }: { client: DesktopClient }) {
  const [original, setOriginal] = useState("");
  const [note, setNote] = useState("Loading review…");
  const [busy, setBusy] = useState(false);
  const [candidate, setCandidate] = useState<string | null>(null);
  const [cleanMode, setCleanMode] = useState(false);
  const [flags, setFlags] = useState<string[]>([]);
  const [checked, setChecked] = useState<string[]>([]);
  const [draft, setDraft] = useState<string | null>(null);
  const [expiresSoon, setExpiresSoon] = useState(false);
  const used = useRef(false);
  useEffect(() => {
    setChecked([]);
    setDraft(null);
  }, [original, candidate]);
  useEffect(() => {
    let cancelled = false;
    const refresh = () => {
      const active = used.current;
      used.current = false;
      void client.readReview(active ? { active } : undefined).then((result) => {
        if (cancelled) {
          return;
        }
        if (result.code || result.original === undefined) {
          setNote("Review text is unavailable in this window.");
          setOriginal("");
          setCandidate(null);
          setExpiresSoon(false);
          return;
        }
        setOriginal(result.original);
        setCandidate(result.candidate ?? null);
        setCleanMode(result.writingMode === "clean");
        setFlags(result.flags ?? []);
        setExpiresSoon(result.expiresSoon === true);
        setNote((current) =>
          current === "Loading review…"
            ? "Accept inserts once if the original field is unchanged. Otherwise copy the text."
            : current,
        );
      });
    };
    refresh();
    const timer = window.setInterval(refresh, 250);
    return () => {
      cancelled = true;
      window.clearInterval(timer);
    };
  }, [client]);
  useEffect(() => {
    // Real use of this window only. The regular reading of the text does not count.
    const mark = () => {
      used.current = true;
    };
    const events = ["keydown", "pointerdown", "wheel", "input"];
    events.forEach((name) => window.addEventListener(name, mark, { passive: true }));
    return () => events.forEach((name) => window.removeEventListener(name, mark));
  }, []);
  const outstanding = flags.some((flag) => !checked.includes(flag));
  const proposed = candidate ?? original;
  const text = draft ?? proposed;
  const edited = text !== proposed;
  const blank = edited && text.trim() === "";
  const variant = edited ? "edited" : "Clean";
  const resolve = (action: ReviewAction) => {
    if (busy) {
      return;
    }
    setBusy(true);
    const input: Parameters<DesktopClient["resolveReview"]>[0] = { action };
    if (action === "accept_edit" || action === "copy_edit") {
      input.text = text;
    }
    if ((action === "accept_candidate" || action === "accept_edit") && flags.length > 0) {
      input.confirmed = !outstanding;
    }
    void client
      .resolveReview(input)
      .then((result) => {
        setNote(reviewResult(action, result));
      })
      .finally(() => setBusy(false));
  };
  return (
    <section className="review">
      <h1>Review your text</h1>
      <p role="status">{note}</p>
      {expiresSoon ? (
        <p role="alert" className="warning">
          This review closes in less than a minute and its text is cleared. Click or type here to keep it open.
        </p>
      ) : null}
      {cleanMode && candidate === null && original ? <p>Clean found nothing to remove.</p> : null}
      {candidate === null && !edited ? (
        <div className="row">
          <button type="button" className="primary" disabled={busy} onClick={() => resolve("accept")}>
            Accept
          </button>
          <button type="button" disabled={busy} onClick={() => resolve("copy")}>
            Copy
          </button>
          <button type="button" disabled={busy} onClick={() => resolve("discard")}>
            Discard
          </button>
        </div>
      ) : (
        <div className="row">
          <button
            type="button"
            className="primary"
            disabled={busy || outstanding || blank}
            onClick={() => resolve(edited ? "accept_edit" : "accept_candidate")}
          >
            Accept {variant}
          </button>
          <button type="button" disabled={busy} onClick={() => resolve("accept")}>
            Accept original
          </button>
          <button
            type="button"
            disabled={busy || blank}
            onClick={() => resolve(edited ? "copy_edit" : "copy_candidate")}
          >
            Copy {variant}
          </button>
          <button type="button" disabled={busy} onClick={() => resolve("copy")}>
            Copy original
          </button>
          <button type="button" disabled={busy} onClick={() => resolve("discard")}>
            Discard
          </button>
        </div>
      )}
      {candidate !== null && flags.length > 0 ? (
        <fieldset>
          <legend>Check before you accept {variant}</legend>
          {flags.map((flag) => (
            <label key={flag}>
              <input
                type="checkbox"
                checked={checked.includes(flag)}
                onChange={(event) =>
                  setChecked((current) =>
                    event.target.checked ? [...current, flag] : current.filter((item) => item !== flag),
                  )
                }
              />
              {flagLabel(flag)}
            </label>
          ))}
        </fieldset>
      ) : null}
      {candidate !== null ? <p>Removed: {removedWords(original, candidate).join(" ")}</p> : null}
      <div className="review-texts">
        <label>
          Original
          <textarea readOnly value={original} />
        </label>
        <label>
          {candidate === null || edited ? "Edited" : "Clean"}
          <textarea
            value={text}
            readOnly={busy || original === ""}
            onChange={(event) => {
              setDraft(event.target.value);
              setChecked([]);
            }}
          />
        </label>
      </div>
    </section>
  );
}

/**
 * Cleanup only drops words, so walking both texts in order finds each one. Case is
 * ignored because a removed first word passes its capital to the next one.
 */
function removedWords(original: string, candidate: string): string[] {
  const kept = candidate.toLowerCase().split(/\s+/);
  let next = 0;
  return original.split(/\s+/).filter((word) => {
    if (word.toLowerCase() === kept[next]) {
      next += 1;
      return false;
    }
    return word !== "";
  });
}

function flagLabel(flag: string): string {
  switch (flag) {
    case "negation":
      return "A negation changed";
    case "number":
      return "A number changed";
    case "identifier":
      return "An identifier changed";
    case "instruction":
      return "The text reads like an instruction";
    case "markup":
      return "The text contains markup";
    case "commitment":
      return "A commitment was added";
    default:
      return "Another change needs a check";
  }
}

function shortcutLabel(binding: string): string {
  if (!binding) {
    return "the shortcut";
  }
  return binding
    .split("+")
    .map((part) => {
      if (part === "alt") {
        return "option";
      }
      if (part === "meta") {
        return "command";
      }
      if (part === "ctrl") {
        return "control";
      }
      return part;
    })
    .join("+");
}
