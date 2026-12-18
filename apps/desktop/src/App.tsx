import { useEffect, useState } from "react";
import {
  BookA,
  Box,
  Home,
  Mic,
  PenLine,
  Shield,
  type LucideIcon,
} from "lucide-react";

import { applyTerms, normalizePhrase, type TermMapping } from "./dictionary";
import type { Budget, DesktopClient, DestinationId, PublicStatus, ShellView } from "./types";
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
    void client.getStatus().then(setStatus);
  }, [client, initialStatus, view]);

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        void client.cancel().then(() => client.getStatus().then(setStatus));
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [client]);

  if (view === "overlay") {
    return <RecorderCapsule status={status} />;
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
        <p className="side-note">Local model not installed</p>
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
    return <Writing client={client} />;
  }
  if (destination === "dictionary") {
    return <DictionaryScreen />;
  }
  if (destination === "models") {
    return <Models client={client} />;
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
  const previewAllowed = canPreview(status);
  return (
    <>
      <p className="tag">Ready on this Mac</p>
      <h1>Ready to dictate</h1>
      <p>Hold {status.shortcut || "the shortcut"} to speak. Release to finish.</p>
      <p role="status">{status.message}</p>
      {status.state === "recording" || status.state === "decoding" ? (
        <RecorderCapsule status={status} />
      ) : null}
        <article className="card">
          <h2>Practice dictation</h2>
          <p>{status.language === "es" ? "Spanish" : "English"} · Raw · Local</p>
          <PracticeField client={client} state={status.state} />
          <div className="row">
          <button
            type="button"
            className="primary"
            disabled={!previewAllowed}
            onClick={() => {
              if (!previewAllowed) {
                return;
              }
              void client.startLocalPreview().then(() => client.getStatus().then(onStatus));
            }}
          >
            Start local preview
          </button>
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

function Models({ client }: { client: DesktopClient }) {
  const [consent, setConsent] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const catalogue = [
    ["base", "Whisper Base", "142 MB", "models/base"],
    ["small", "Whisper Small", "466 MB", "models/small"],
  ] as const;
  return (
    <>
      <h1>Models</h1>
      {catalogue.map(([id, name, size, destination]) => (
        <article className="card" key={id}>
          <h2>{name}</h2>
          <p>Source: local file you choose. Size: {size}. Destination: {destination}.</p>
          <p>Weights stay outside the app. This screen does not download them.</p>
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
          void client.installModel({ model: "base", confirmed: true }).then((result) => {
            setNotice(result.message ?? "The model was not installed.");
          });
        }}
      >
        Install verified file
      </button>
      {notice ? <p className="warning">{notice}</p> : null}
    </>
  );
}

const SAMPLE = "use fast api in rapidapi";

function DictionaryScreen() {
  const [entries, setEntries] = useState<TermMapping[]>([]);
  const [phrase, setPhrase] = useState("fast api");
  const [replacement, setReplacement] = useState("FastAPI");
  const [editing, setEditing] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const developer = applyTerms(SAMPLE, entries);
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
            const key = normalizePhrase(phrase);
            if (!key || !replacement.trim()) {
              setNotice("Enter a whole phrase and a replacement.");
              return;
            }
            if (editing) {
              setEntries((current) =>
                current.map((entry) =>
                  normalizePhrase(entry.phrase) === key ? { phrase: key, replacement: replacement.trim() } : entry,
                ),
              );
              setEditing(false);
              setNotice("Mapping updated. Nothing is inserted automatically.");
              return;
            }
            if (entries.some((entry) => normalizePhrase(entry.phrase) === key)) {
              setNotice("That phrase already exists.");
              return;
            }
            setEntries((current) => [...current, { phrase: key, replacement: replacement.trim() }]);
            setNotice("Mapping added. Nothing is inserted automatically.");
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
                setEntries((current) => current.filter((item) => item.phrase !== entry.phrase));
                setEditing(false);
                setNotice("Mapping removed. Raw stays unchanged.");
              }}
            >
              Remove {entry.phrase}
            </button>
          </p>
        ))}
        <p>{`Raw: ${SAMPLE}`}</p>
        <p>{`Developer: ${developer}`}</p>
        {notice ? <p className="warning">{notice}</p> : null}
      </article>
    </>
  );
}

function ExtendedModes() {
  const [professional, setProfessional] = useState(false);
  const [translate, setTranslate] = useState(false);
  const [developer, setDeveloper] = useState(false);
  return (
    <article className="card">
      <h2>Professional, translate, developer</h2>
      <p>These modes stay off for wider use until the held-out evaluation. Paid calls stay disabled.</p>
      <label>
        <input
          type="checkbox"
          checked={professional}
          onChange={(event) => setProfessional(event.target.checked)}
        />
        Professional
      </label>
      <label>
        <input type="checkbox" checked={translate} onChange={(event) => setTranslate(event.target.checked)} />
        Translate
      </label>
      <label>
        <input type="checkbox" checked={developer} onChange={(event) => setDeveloper(event.target.checked)} />
        Developer
      </label>
      {professional ? (
        <p>Preview: Please review the change. No commitment was added. Nothing is inserted automatically.</p>
      ) : null}
      {translate ? (
        <p>Preview: Translate the field user_id. The identifier stays. Nothing is inserted automatically.</p>
      ) : null}
      {developer ? (
        <p>Developer applies saved whole-term mappings only. Nothing is inserted automatically.</p>
      ) : null}
    </article>
  );
}

function Writing({ client }: { client: DesktopClient }) {
  const [notice, setNotice] = useState<string | null>(null);
  return (
    <>
      <h1>Writing</h1>
      <article className="card">
        <h2>Raw</h2>
        <p>Original wording stays on this Mac.</p>
      </article>
      <article className="card">
        <h2>Clean</h2>
        <p>Local cleanup removes fillers. A candidate is shown beside the original and is not inserted.</p>
        <p>Changed negation, numbers, or identifiers stay in review.</p>
        <button
          type="button"
          onClick={() => {
            void client.previewClean({ original: "um no borres user_id" }).then((result) => {
              if (result.suppressed || !result.candidate) {
                setNotice(`Original kept. ${result.original}`);
                return;
              }
              const flags = result.flags.length > 0 ? ` Flags: ${result.flags.join(", ")}.` : "";
              setNotice(
                `Original: ${result.original} Candidate: ${result.candidate}.${flags} Nothing is inserted automatically.`,
              );
            });
          }}
        >
          Preview local cleanup
        </button>
        {notice ? <p className="warning">{notice}</p> : null}
      </article>
      <ExtendedModes />
    </>
  );
}

function Privacy({ client }: { client: DesktopClient }) {
  const [budget, setBudget] = useState<Budget | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  useEffect(() => {
    void client.getBudget().then(setBudget);
  }, [client]);
  const settled = budget?.settledMicroUsd ?? 0;
  const reserved = budget?.reservedMicroUsd ?? 0;
  return (
    <>
      <h1>Privacy & usage</h1>
      <article className="card">
        <h2>Cloud editing</h2>
        <p>
          Off by default. A later opt-in would send only the final transcript to US East (N.
          Virginia). Paid calls are disabled in this build.
        </p>
        <p>Local dictation stays available.</p>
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
        <p>{`${formatUsd(settled + reserved)} of $${budget?.budgetUsd ?? 10}. Reserved ${formatUsd(reserved)}.`}</p>
        <p className="warning">{`Cloud editing pauses at $${budget?.pauseAtUsd ?? 8}. The $${budget?.budgetUsd ?? 10} project budget keeps $2 unused. Local dictation stays available.`}</p>
      </article>
      <article className="card">
        <h2>Excluded apps</h2>
        <p>Secure fields and apps on this list never open the microphone.</p>
      </article>
    </>
  );
}

function formatUsd(micro: number): string {
  const cents = Math.round(micro / 10_000);
  const whole = Math.trunc(cents / 100);
  const fraction = String(Math.abs(cents % 100)).padStart(2, "0");
  return `$${whole}.${fraction}`;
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

function canPreview(status: PublicStatus): boolean {
  if (status.microphone === "denied") {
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
        {notice ? <p className="warning">{notice}</p> : null}
        <button type="submit" className="primary">
          Save shortcut
        </button>
      </form>
    </>
  );
}

export function RecorderCapsule({ status }: { status: PublicStatus | null }) {
  const label =
    status?.state === "recording"
      ? "Recording"
      : status?.state === "decoding"
        ? "Processing"
        : "Ready";
  return (
    <div className="capsule" role="status">
      <span>{label}</span>
      {status?.state === "recording" ? <span className="timer">00:00</span> : null}
    </div>
  );
}

function Review({ client }: { client: DesktopClient }) {
  const [original, setOriginal] = useState("");
  const [note, setNote] = useState("Loading review…");
  useEffect(() => {
    void client.readReview().then((result) => {
      if (result.code || result.original === undefined) {
        setNote("Review text is unavailable in this window.");
        setOriginal("");
        return;
      }
      setOriginal(result.original);
      setNote("Plain text only. Nothing is inserted from this build.");
    });
  }, [client]);
  return (
    <section className="review">
      <h1>Review your text</h1>
      <p role="status">{note}</p>
      <div className="row">
        <button type="button" className="primary" onClick={() => void client.resolveReview({ action: "accept" })}>
          Accept
        </button>
        <button type="button" onClick={() => void client.resolveReview({ action: "copy" })}>
          Copy
        </button>
        <button type="button" onClick={() => void client.resolveReview({ action: "discard" })}>
          Discard
        </button>
      </div>
      <label>
        Original
        <textarea readOnly value={original} />
      </label>
      <label>
        Edited
        <textarea defaultValue="" />
      </label>
    </section>
  );
}
