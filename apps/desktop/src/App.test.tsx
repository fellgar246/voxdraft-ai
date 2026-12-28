import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { App, RecorderCapsule } from "./App";
import type { Budget, CommandResult, DesktopClient, PublicStatus } from "./types";

const SENTINEL = "SECRET_TRANSCRIPT";

afterEach(() => {
  cleanup();
});

function status(overrides: Partial<PublicStatus> = {}): PublicStatus {
  return {
    state: "idle",
    revision: 1,
    localOnly: false,
    microphone: "granted",
    accessibility: "granted",
    target: "eligible",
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
    message: "Hold the shortcut to dictate on this Mac.",
    ...overrides,
  };
}

function budget(overrides: Partial<Budget> = {}): Budget {
  return {
    available: true,
    month: "2026-12",
    settledMicroUsd: 0,
    reservedMicroUsd: 0,
    remainingMicroUsd: 8_000_000,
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
    ...overrides,
  };
}

function client(overrides: Partial<DesktopClient> = {}): DesktopClient {
  return {
    getStatus: vi.fn(async () => status()),
    configure: vi.fn(async () => ({})),
    startLocalPreview: vi.fn(async () => ({})),
    stopCapture: vi.fn(async () => ({})),
    requestMicrophone: vi.fn(async () => ({})),
    requestAccessibility: vi.fn(async () => ({})),
    openPrivacySettings: vi.fn(async () => ({})),
    cancel: vi.fn(async () => ({})),
    readReview: vi.fn(async () => ({ original: SENTINEL })),
    readPractice: vi.fn(async () => ({ original: "" })),
    installModel: vi.fn(async () => ({
      code: "MODEL_MISSING",
      message: "The pinned model file is not on this Mac. Nothing was downloaded.",
    })),
    resolveReview: vi.fn(async () => ({ result: "discarded" })),
    getBudget: vi.fn(async () => budget()),
    setCloudConsent: vi.fn(async () => ({
      code: "CLOUD_DISABLED",
      message: "Paid calls are disabled. Local dictation stays available.",
    })),
    previewWriting: vi.fn(async (input: { original: string }) => ({
      original: input.original,
      flags: [],
      suppressed: true,
      enabled: false,
      widerUse: false,
      writes: 0,
      liveAi: false,
    })),
    setWritingMode: vi.fn(async () => ({})),
    setWritingSwitch: vi.fn(async () => ({})),
    listDictionary: vi.fn(async () => ({ entries: [] })),
    addDictionaryEntry: vi.fn(async () => ({ entries: [] })),
    editDictionaryEntry: vi.fn(async () => ({ entries: [] })),
    removeDictionaryEntry: vi.fn(async () => ({ entries: [] })),
    previewDictionary: vi.fn(async (input: { original: string }) => ({
      raw: input.original,
      developer: input.original,
      writes: 0,
      widerUse: false,
      liveAi: false,
    })),
    ...overrides,
  };
}

describe("desktop shell", () => {
  it("offers six destinations and no simulation controls", () => {
    render(<App client={client()} initialStatus={status()} />);
    for (const label of [
      "Home",
      "Dictation",
      "Writing",
      "Dictionary",
      "Models",
      "Privacy & usage",
    ]) {
      expect(screen.getByRole("button", { name: label })).toBeTruthy();
    }
    expect(screen.queryByText(/simulation/i)).toBeNull();
    expect(document.querySelector(".dots")).toBeNull();
  });

  it("explains a conflicting shortcut without saving it silently", async () => {
    const desktop = client({
      configure: vi.fn(async () => ({
        code: "SHORTCUT_CONFLICT",
        message: "That shortcut conflicts with Spotlight.",
      })),
    });
    render(<App client={desktop} initialStatus={status()} />);
    fireEvent.click(screen.getByRole("button", { name: "Dictation" }));
    fireEvent.change(screen.getByLabelText("Shortcut"), { target: { value: "meta+space" } });
    fireEvent.click(screen.getByRole("button", { name: "Save shortcut" }));
    expect(await screen.findByText(/conflicts with Spotlight/i)).toBeTruthy();
  });

  it("names the active model and keeps it selected", () => {
    render(<App client={client()} initialStatus={status({ model: "ready", activeModel: "small" })} />);
    fireEvent.click(screen.getByRole("button", { name: "Models" }));
    expect(screen.getByText(/Whisper Small is active/)).toBeTruthy();
    expect(screen.getByRole("button", { name: "Use Whisper Small" }).getAttribute("aria-pressed")).toBe("true");
  });

  it("says on Home why the shortcut did not start", () => {
    const shortcutNotice = "Accessibility access is off.";
    const { unmount } = render(<App client={client()} initialStatus={status({ shortcutNotice })} />);
    expect(screen.getByText(`The shortcut did not start. ${shortcutNotice}`)).toBeTruthy();
    unmount();
    render(<App client={client()} initialStatus={status()} />);
    expect(screen.queryByText(/The shortcut did not start/)).toBeNull();
  });

  it("marks the writing mode in use", async () => {
    const desktop = client({ getStatus: vi.fn(async () => status({ writingMode: "clean" })) });
    render(<App client={desktop} initialStatus={status({ writingMode: "raw" })} />);
    fireEvent.click(screen.getByRole("button", { name: "Writing" }));
    expect(screen.getByRole("button", { name: "Using Raw" }).getAttribute("aria-pressed")).toBe("true");
    fireEvent.click(screen.getByRole("button", { name: "Use Clean" }));
    const chosen = await screen.findByRole("button", { name: "Using Clean" });
    expect(chosen.getAttribute("aria-pressed")).toBe("true");
    expect(screen.getByRole("button", { name: "Use Raw" }).getAttribute("aria-pressed")).toBe("false");
  });

  it("says when a writing mode could not be saved", async () => {
    const desktop = client({
      setWritingMode: vi.fn(async () => ({
        code: "SETTINGS_NOT_SAVED",
        message: "Changed for this session. It could not be saved on this Mac.",
      })),
    });
    render(<App client={desktop} initialStatus={status()} />);
    fireEvent.click(screen.getByRole("button", { name: "Writing" }));
    fireEvent.click(screen.getByRole("button", { name: "Use Clean" }));
    expect(await screen.findByText(/could not be saved on this Mac/i)).toBeTruthy();
  });

  it("keeps recording closed for a denied microphone, a secure field and an excluded app", () => {
    const cases = [
      status({ microphone: "denied", message: "Microphone access is off. Recording stays closed." }),
      status({ target: "secure", message: "This field is blocked. VoxDraft will not record here." }),
      status({ target: "excluded", message: "This app is excluded. Recording stays closed." }),
    ];
    for (const current of cases) {
      const desktop = client();
      const { unmount } = render(<App client={desktop} initialStatus={current} />);
      expect(screen.getByRole("button", { name: "Start local preview" })).toHaveProperty(
        "disabled",
        true,
      );
      fireEvent.click(screen.getByRole("button", { name: "Start local preview" }));
      expect(desktop.startLocalPreview).not.toHaveBeenCalled();
      expect(screen.getByRole("status").textContent).toContain(current.message);
      expect(screen.queryByRole("heading", { name: "Ready to dictate" })).toBeNull();
      unmount();
    }
  });

  it("asks for a deliberate local preview when the field is unknown", () => {
    const desktop = client();
    render(
      <App
        client={desktop}
        initialStatus={status({
          target: "unknown",
          model: "ready",
          message: "This destination needs a deliberate local preview.",
        })}
      />,
    );
    expect(desktop.startLocalPreview).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "Start local preview" }));
    expect(desktop.startLocalPreview).toHaveBeenCalledTimes(1);
  });

  it("offers a microphone request while access is still undetermined", () => {
    const desktop = client();
    render(
      <App
        client={desktop}
        initialStatus={status({
          microphone: "denied",
          microphonePrompt: "undetermined",
          message: "Microphone access has not been requested. Recording stays closed.",
        })}
      />,
    );
    expect(screen.getByText(/not requested/)).toBeTruthy();
    expect(screen.getByRole("button", { name: "Start local preview" })).toHaveProperty(
      "disabled",
      true,
    );
    fireEvent.click(screen.getByRole("button", { name: "Allow microphone" }));
    expect(desktop.requestMicrophone).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole("heading", { name: "Ready to dictate" })).toBeNull();
  });

  it("offers System Settings when macOS does not ask for accessibility again", async () => {
    const denied = status({ microphone: "granted", accessibility: "denied", accessibilityPrompt: "denied" });
    const desktop = client({ getStatus: vi.fn(async () => denied) });
    render(<App client={desktop} initialStatus={denied} />);
    expect(screen.queryByRole("button", { name: "Open Accessibility settings" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Allow accessibility" }));
    const open = await screen.findByRole("button", { name: "Open Accessibility settings" });
    expect(desktop.openPrivacySettings).not.toHaveBeenCalled();
    fireEvent.click(open);
    expect(desktop.openPrivacySettings).toHaveBeenCalledWith({ page: "accessibility" });
    expect(screen.getByText(/Remove it first with the minus button/)).toBeTruthy();
    expect(screen.queryByText(/entire Mac/)).toBeNull();
  });

  it("uses the new page name and suggests choosing apps where macOS allows it", async () => {
    const page = "System & App Protection Override";
    const off = status({ microphone: "granted", accessibilityPrompt: "denied", accessibilityPage: page });
    const desktop = client({ getStatus: vi.fn(async () => off) });
    const { unmount } = render(<App client={desktop} initialStatus={off} />);
    fireEvent.click(screen.getByRole("button", { name: "Allow accessibility" }));
    expect(await screen.findByRole("button", { name: `Open ${page} settings` })).toBeTruthy();
    expect(desktop.requestAccessibility).toHaveBeenCalledTimes(1);
    expect(desktop.openPrivacySettings).toHaveBeenCalledWith({ page: "accessibility" });
    expect(screen.getByText(/does not need to control your entire Mac/)).toBeTruthy();
    unmount();
    const some = status({ accessibilityPrompt: "granted", accessibilityPage: page, accessibilityScope: "selected" });
    render(<App client={client()} initialStatus={some} />);
    expect(screen.getByText(/allowed for the apps you chose/)).toBeTruthy();
  });

  it("sends a refused microphone to System Settings and says when they do not open", async () => {
    const desktop = client({ openPrivacySettings: vi.fn(async () => ({ code: "SETTINGS_UNAVAILABLE" })) });
    render(<App client={desktop} initialStatus={status({ microphone: "denied", microphonePrompt: "denied" })} />);
    expect(screen.queryByRole("button", { name: "Allow microphone" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Open Microphone settings" }));
    expect(desktop.openPrivacySettings).toHaveBeenCalledWith({ page: "microphone" });
    expect(await screen.findByText(/System Settings did not open/)).toBeTruthy();
  });

  it("explains accessibility denial and still offers local preview", () => {
    render(
      <App
        client={client()}
        initialStatus={status({
          accessibility: "denied",
          model: "ready",
          message: "Accessibility access is off. You can start a local preview.",
        })}
      />,
    );
    expect(screen.getByRole("status").textContent).toMatch(/Accessibility access is off/);
    expect(screen.getByRole("button", { name: "Start local preview" })).toHaveProperty(
      "disabled",
      false,
    );
  });

  it("does not show review text in the overlay", () => {
    const desktop = client();
    render(
      <App
        client={desktop}
        view="overlay"
        initialStatus={status({ state: "recording", message: SENTINEL })}
      />,
    );
    expect(screen.getByRole("status").textContent).toContain("Recording");
    expect(screen.queryByText(SENTINEL)).toBeNull();
    expect(desktop.readReview).not.toHaveBeenCalled();
  });

  it("puts the final transcript in the practice field and not in the capsule", async () => {
    const desktop = client({
      readPractice: vi.fn(async () => ({ original: "Buenos días" })),
    });
    const { unmount } = render(
      <App client={desktop} initialStatus={status({ state: "reviewing" })} />,
    );
    expect(await screen.findByDisplayValue("Buenos días")).toBeTruthy();
    unmount();
    render(<RecorderCapsule status={status({ state: "decoding" })} />);
    expect(screen.queryByText("Buenos días")).toBeNull();
    expect(screen.getByText("Closing…")).toBeTruthy();
  });

  it("requires consent and does not download a model", async () => {
    const desktop = client();
    render(<App client={desktop} initialStatus={status()} />);
    fireEvent.click(screen.getByRole("button", { name: "Models" }));
    expect(screen.getByText(/Speech quality stays pending/i)).toBeTruthy();
    expect(screen.getByText(/No model is chosen/i)).toBeTruthy();
    expect(screen.getByText(/Warm latency stays pending/i)).toBeTruthy();
    const install = screen.getByRole("button", { name: "Install verified file" });
    expect(install).toHaveProperty("disabled", true);
    fireEvent.click(screen.getByRole("checkbox"));
    fireEvent.click(install);
    expect(await screen.findByText(/Nothing was downloaded/i)).toBeTruthy();
    expect(desktop.installModel).toHaveBeenCalledWith({ model: "base", confirmed: true });
    fireEvent.click(screen.getByRole("button", { name: "Use Whisper Small" }));
    fireEvent.click(install);
    expect(desktop.installModel).toHaveBeenCalledWith({ model: "small", confirmed: true });
  });

  it("keeps accept off the Enter key and marks reduced motion", () => {
    window.matchMedia = vi.fn().mockImplementation((query: string) => ({
      matches: query.includes("reduced-motion"),
      addEventListener: () => undefined,
      removeEventListener: () => undefined,
    })) as unknown as typeof window.matchMedia;
    const desktop = client();
    const { unmount } = render(<App client={desktop} initialStatus={status()} />);
    expect(document.querySelector(".reduce-motion")).toBeTruthy();
    unmount();
    render(<App client={desktop} view="review" />);
    fireEvent.keyDown(window, { key: "Enter" });
    expect(desktop.resolveReview).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "Copy" }));
    expect(desktop.resolveReview).toHaveBeenCalledWith({ action: "copy" });
  });

  it("shows copy recovery when review accept cannot insert", async () => {
    const desktop = client({
      readReview: vi.fn(async () => ({ original: "Buenos días" })),
      resolveReview: vi.fn(async () => ({ code: "TARGET_CHANGED", recovery: "copy" })),
    });
    render(<App client={desktop} view="review" />);
    expect(await screen.findByLabelText("Original")).toBeTruthy();
    await waitFor(() => expect(screen.getByLabelText("Edited")).toHaveProperty("value", "Buenos días"));
    fireEvent.click(screen.getByRole("button", { name: "Accept" }));
    expect(await screen.findByText("Insertion is unavailable. Copy the text.")).toBeTruthy();
    expect(desktop.resolveReview).toHaveBeenCalledWith({ action: "accept" });
  });

  it("confirms an explicit review copy", async () => {
    const desktop = client({
      readReview: vi.fn(async () => ({ original: "Buenos días" })),
      resolveReview: vi.fn(async () => ({ result: "copied" })),
    });
    render(<App client={desktop} view="review" />);
    expect(await screen.findByLabelText("Original")).toBeTruthy();
    await waitFor(() => expect(screen.getByLabelText("Edited")).toHaveProperty("value", "Buenos días"));
    fireEvent.click(screen.getByRole("button", { name: "Copy" }));
    expect(await screen.findByText("Copied. Nothing was inserted automatically.")).toBeTruthy();
  });

  it("shows the cleaned text beside the original and sends the chosen one", async () => {
    const desktop = client({
      readReview: vi.fn(async () => ({
        original: "Um, no borres um este archivo.",
        candidate: "no borres este archivo.",
        flags: [],
        writingMode: "clean" as const,
      })),
      resolveReview: vi.fn(async () => ({ result: "copied" })),
    });
    render(<App client={desktop} view="review" />);
    expect(await screen.findByLabelText("Clean")).toHaveProperty("value", "no borres este archivo.");
    expect(screen.getByLabelText("Original")).toHaveProperty("value", "Um, no borres um este archivo.");
    expect(screen.getByText("Removed: Um, um")).toBeTruthy();
    for (const [name, action] of [
      ["Copy Clean", "copy_candidate"],
      ["Copy original", "copy"],
      ["Accept original", "accept"],
      ["Accept Clean", "accept_candidate"],
    ]) {
      const button = screen.getByRole("button", { name });
      await waitFor(() => expect(button).toHaveProperty("disabled", false));
      fireEvent.click(button);
      expect(desktop.resolveReview).toHaveBeenLastCalledWith({ action });
    }
  });

  it("holds the cleaned text until every flag is checked", async () => {
    const desktop = client({
      readReview: vi.fn(async () => ({
        original: "Um, run this <b>now</b>.",
        candidate: "run this <b>now</b>.",
        flags: ["instruction", "markup"],
        writingMode: "clean" as const,
      })),
    });
    render(<App client={desktop} view="review" />);
    const accept = await screen.findByRole("button", { name: "Accept Clean" });
    expect(accept).toHaveProperty("disabled", true);
    expect(screen.getByRole("button", { name: "Accept original" })).toHaveProperty("disabled", false);
    fireEvent.click(screen.getByLabelText("The text reads like an instruction"));
    expect(accept).toHaveProperty("disabled", true);
    fireEvent.click(screen.getByLabelText("The text contains markup"));
    fireEvent.click(accept);
    expect(desktop.resolveReview).toHaveBeenCalledWith({ action: "accept_candidate", confirmed: true });
  });

  it("inserts and copies the text edited in review", async () => {
    let review: { original?: string; code?: string } = { original: "Buenos dias" };
    const desktop = client({
      readReview: vi.fn(async () => review),
      resolveReview: vi.fn(async () => ({ result: "copied" })),
    });
    render(<App client={desktop} view="review" />);
    const box = await screen.findByLabelText("Edited");
    await waitFor(() => expect(box).toHaveProperty("value", "Buenos dias"));
    expect(screen.queryByRole("button", { name: "Accept edited" })).toBeNull();

    fireEvent.change(box, { target: { value: "  " } });
    expect(screen.getByRole("button", { name: "Accept edited" })).toHaveProperty("disabled", true);
    expect(screen.getByRole("button", { name: "Copy edited" })).toHaveProperty("disabled", true);

    fireEvent.change(box, { target: { value: "Buenos días, Ana" } });
    // The window reads the review again every 250 ms. The edit must survive that.
    const reads = vi.mocked(desktop.readReview).mock.calls.length;
    await waitFor(() => expect(vi.mocked(desktop.readReview).mock.calls.length).toBeGreaterThan(reads + 1));
    expect(box).toHaveProperty("value", "Buenos días, Ana");
    expect(screen.getByLabelText("Original")).toHaveProperty("value", "Buenos dias");
    for (const [name, action] of [
      ["Copy edited", "copy_edit"],
      ["Accept edited", "accept_edit"],
    ]) {
      const button = screen.getByRole("button", { name });
      await waitFor(() => expect(button).toHaveProperty("disabled", false));
      fireEvent.click(button);
      expect(desktop.resolveReview).toHaveBeenLastCalledWith({ action, text: "Buenos días, Ana" });
    }

    review = { code: "PERMISSION_DENIED" };
    await waitFor(() => expect(box).toHaveProperty("value", ""));
    review = { original: "Buenos dias" };
    await waitFor(() => expect(box).toHaveProperty("value", "Buenos dias"));
  });

  it("warns before an idle review closes and reports only real activity", async () => {
    let expiresSoon = true;
    const readReview = vi.fn(async (input?: { active: boolean }) => {
      if (input?.active) {
        expiresSoon = false;
      }
      return { original: "Buenos días", expiresSoon };
    });
    render(<App client={client({ readReview })} view="review" />);
    expect(await screen.findByRole("alert")).toBeTruthy();
    await waitFor(() => expect(readReview.mock.calls.length).toBeGreaterThan(2));
    expect(readReview).not.toHaveBeenCalledWith({ active: true });
    fireEvent.input(screen.getByLabelText("Edited"), { target: { value: "Buenos días, Ana" } });
    await waitFor(() => expect(screen.queryByRole("alert")).toBeNull());
    expect(readReview.mock.calls.filter(([input]) => input?.active)).toHaveLength(1);
    expect(screen.getByLabelText("Edited")).toHaveProperty("value", "Buenos días, Ana");
  });

  it("asks for every check again after an edit", async () => {
    const desktop = client({
      readReview: vi.fn(async () => ({
        original: "Um, use <b>.",
        candidate: "use <b>.",
        flags: ["markup"],
        writingMode: "clean" as const,
      })),
    });
    render(<App client={desktop} view="review" />);
    const box = await screen.findByLabelText("Clean");
    fireEvent.click(screen.getByLabelText("The text contains markup"));
    expect(screen.getByRole("button", { name: "Accept Clean" })).toHaveProperty("disabled", false);
    fireEvent.change(box, { target: { value: "Use <b>." } });
    const accept = screen.getByRole("button", { name: "Accept edited" });
    expect(accept).toHaveProperty("disabled", true);
    fireEvent.click(screen.getByLabelText("The text contains markup"));
    fireEvent.click(accept);
    expect(desktop.resolveReview).toHaveBeenCalledWith({ action: "accept_edit", text: "Use <b>.", confirmed: true });
  });

  it("says when Clean had nothing to remove", async () => {
    const desktop = client({
      readReview: vi.fn(async () => ({
        original: "Buenos días",
        candidate: null,
        flags: [],
        writingMode: "clean" as const,
      })),
    });
    render(<App client={desktop} view="review" />);
    expect(await screen.findByText("Clean found nothing to remove.")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Accept" })).toBeTruthy();
  });

  it("shows spend and keeps local dictation when cloud consent is refused", async () => {
    const desktop = client({
      getBudget: vi.fn(async () =>
      budget({
        settledMicroUsd: 7_990_000,
        reservedMicroUsd: 10_000,
        remainingMicroUsd: 0,
        warningUsd: 7,
      }),
    ),
    });
    render(<App client={desktop} initialStatus={status()} />);
    fireEvent.click(screen.getByRole("button", { name: "Privacy & usage" }));
    expect(await screen.findByText(/\$8\.00 of \$10/)).toBeTruthy();
    expect(screen.getAllByText(/Local dictation stays available/i).length).toBeGreaterThan(0);
    expect(await screen.findByText("Profile missing")).toBeTruthy();
    expect(screen.getByText("Rates unverified")).toBeTruthy();
    expect(screen.getByText("Routing unverified")).toBeTruthy();
    expect(screen.getByText("Content logging unknown")).toBeTruthy();
    expect(screen.getByText("Live AWS inspection is pending.")).toBeTruthy();
    expect(screen.queryByText(/aws_secret/i)).toBeNull();
    expect(screen.getByText(/It is not a signed beta/i)).toBeTruthy();
    expect(screen.getByText(/This Mac continues with the local ad-hoc package for personal use/i)).toBeTruthy();
    expect(screen.getByText(/Distribution stays refused until a Developer ID signature is verified/i)).toBeTruthy();
    expect(screen.getByText(/physical device checks stay pending/i)).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Review cloud consent" }));
    expect(await screen.findByText(/Paid calls are disabled/i)).toBeTruthy();
    expect(desktop.setCloudConsent).toHaveBeenCalledWith({ enabled: true, policyVersion: 1 });
  });

  it("adds and removes a whole-term mapping without changing raw", async () => {
    const sample = "use fast api in rapidapi";
    let entries: { phrase: string; replacement: string }[] = [];
    const desktop = client({
      listDictionary: vi.fn(async () => ({ entries: entries.map((entry) => ({ ...entry })) })),
      addDictionaryEntry: vi.fn(async (input: { phrase: string; replacement: string }) => {
        entries = [{ phrase: input.phrase, replacement: input.replacement }];
        return { entries: entries.map((entry) => ({ ...entry })) };
      }),
      removeDictionaryEntry: vi.fn(async () => {
        entries = [];
        return { entries: [] };
      }),
      previewDictionary: vi.fn(async () => ({
        raw: sample,
        developer: entries.length > 0 ? "use FastAPI in rapidapi" : sample,
        writes: 0,
        widerUse: false,
        liveAi: false,
      })),
    });
    render(<App client={desktop} initialStatus={status()} />);
    fireEvent.click(screen.getByRole("button", { name: "Dictionary" }));
    expect(await screen.findByText(`Raw: ${sample}`)).toBeTruthy();
    expect(screen.getByText(`Developer: ${sample}`)).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Add mapping" }));
    expect(await screen.findByText("Developer: use FastAPI in rapidapi")).toBeTruthy();
    expect(screen.getByText(`Raw: ${sample}`)).toBeTruthy();
    expect(desktop.addDictionaryEntry).toHaveBeenCalledWith({
      phrase: "fast api",
      replacement: "FastAPI",
    });
    fireEvent.click(screen.getByRole("button", { name: "Remove fast api" }));
    expect(await screen.findByText(`Developer: ${sample}`)).toBeTruthy();
  });

  it("keeps extended modes off for wider use and does not insert", async () => {
    const desktop = client({
      previewWriting: vi.fn(async () => ({
        mode: "professional",
        original: "please review the change",
        candidate: "Please review the change.",
        flags: [],
        suppressed: false,
        enabled: true,
        widerUse: false,
        writes: 0,
        liveAi: false,
      })),
    });
    render(<App client={desktop} initialStatus={status()} />);
    fireEvent.click(screen.getByRole("button", { name: "Writing" }));
    expect(screen.getByText(/stay off for wider use/i)).toBeTruthy();
    expect(screen.getByText(/Rewrite evaluation stays pending/i)).toBeTruthy();
    expect(screen.getByText(/Meaning preservation is not claimed/i)).toBeTruthy();
    expect(screen.getAllByText(/not live AI/i).length).toBeGreaterThan(0);
    fireEvent.click(screen.getByRole("checkbox", { name: "Professional" }));
    expect(await screen.findByText(/Please review the change\./)).toBeTruthy();
    expect(screen.getByText(/Nothing is inserted automatically/)).toBeTruthy();
    expect(screen.getByText(/Not available for wider use/)).toBeTruthy();
    expect(desktop.setWritingSwitch).toHaveBeenCalledWith({ mode: "professional", enabled: true });
    expect(desktop.resolveReview).not.toHaveBeenCalled();
  });

  it("keeps the original when cleanup is suppressed", async () => {
    const desktop = client({
      previewWriting: vi.fn(async (input: { original: string }) => ({
        original: input.original,
        flags: ["negation"],
        suppressed: true,
        enabled: true,
        widerUse: true,
        writes: 0,
        liveAi: false,
      })),
    });
    render(<App client={desktop} initialStatus={status()} />);
    fireEvent.click(screen.getByRole("button", { name: "Writing" }));
    expect(screen.getByText(/Cloud rewrite stays off/i)).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Preview local cleanup" }));
    expect(await screen.findByText(/Original kept/i)).toBeTruthy();
    expect(desktop.resolveReview).not.toHaveBeenCalled();
  });

  it("does not call dictation ready without a model", () => {
    render(<App client={client()} initialStatus={status({ microphone: "granted" })} />);
    expect(screen.queryByRole("heading", { name: "Ready to dictate" })).toBeNull();
    expect(screen.getByRole("heading", { name: "Dictation needs a local model" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Start local preview" })).toHaveProperty(
      "disabled",
      true,
    );
  });

  it("stops a deliberate preview while recording", () => {
    const desktop = client();
    render(
      <App
        client={desktop}
        initialStatus={status({
          microphone: "granted",
          model: "ready",
          state: "recording",
        })}
      />,
    );
    expect(screen.getByRole("button", { name: "Start local preview" })).toHaveProperty(
      "disabled",
      true,
    );
    expect(document.querySelector(".capsule")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Stop capture" }));
    expect(desktop.stopCapture).toHaveBeenCalledTimes(1);
  });

  it("keeps a closing loader visible until decode finishes", async () => {
    let finish: ((value: CommandResult) => void) | undefined;
    let phase: PublicStatus["state"] = "recording";
    const desktop = client({
      stopCapture: vi.fn(
        () =>
          new Promise<CommandResult>((resolve) => {
            finish = resolve;
          }),
      ),
      getStatus: vi.fn(async () =>
        status({ microphone: "granted", model: "ready", state: phase }),
      ),
    });
    render(
      <App
        client={desktop}
        initialStatus={status({
          microphone: "granted",
          model: "ready",
          state: "recording",
        })}
      />,
    );
    fireEvent.click(screen.getByRole("button", { name: "Stop capture" }));
    expect(await screen.findByRole("button", { name: "Closing…" })).toHaveProperty(
      "disabled",
      true,
    );
    expect(screen.getByText("Closing the recording…")).toBeTruthy();
    expect(document.querySelector(".busy")).toBeTruthy();
    phase = "decoding";
    finish?.({});
    expect(await screen.findByRole("button", { name: "Closing…" })).toBeTruthy();
    phase = "idle";
    expect(await screen.findByRole("button", { name: "Start local preview" })).toBeTruthy();
  });

  it("ignores a second start while the first preview is opening", async () => {
    let finish: ((value: CommandResult) => void) | undefined;
    const desktop = client({
      startLocalPreview: vi.fn(
        () =>
          new Promise<CommandResult>((resolve) => {
            finish = resolve;
          }),
      ),
      getStatus: vi.fn(async () =>
        status({ microphone: "granted", model: "ready", state: "recording" }),
      ),
    });
    render(
      <App
        client={desktop}
        initialStatus={status({ microphone: "granted", model: "ready" })}
      />,
    );
    fireEvent.click(screen.getByRole("button", { name: "Start local preview" }));
    expect(await screen.findByRole("button", { name: "Starting…" })).toHaveProperty(
      "disabled",
      true,
    );
    fireEvent.click(screen.getByRole("button", { name: "Starting…" }));
    expect(desktop.startLocalPreview).toHaveBeenCalledTimes(1);
    finish?.({});
    expect(await screen.findByRole("button", { name: "Stop capture" })).toBeTruthy();
  });

  it("shows ready only when the microphone and model are available", () => {
    render(
      <App
        client={client()}
        initialStatus={status({ microphone: "granted", model: "ready" })}
      />,
    );
    expect(screen.getByRole("heading", { name: "Ready to dictate" })).toBeTruthy();
  });

  it("shows an unavailable ledger without treating zero as the balance", async () => {
    const desktop = client({
      getBudget: vi.fn(async () => budget({ available: false, code: "LEDGER_UNAVAILABLE" })),
    });
    render(<App client={desktop} initialStatus={status()} />);
    fireEvent.click(screen.getByRole("button", { name: "Privacy & usage" }));
    expect(await screen.findByText(/ledger is unavailable/i)).toBeTruthy();
    expect(screen.queryByText(/\$0\.00 of \$10/)).toBeNull();
    expect(screen.getAllByText(/Local dictation stays available/i).length).toBeGreaterThan(0);
  });

  it("cancels when Escape is pressed", () => {
    const desktop = client();
    render(<App client={desktop} initialStatus={status()} />);
    fireEvent.keyDown(window, { key: "Escape" });
    expect(desktop.cancel).toHaveBeenCalledTimes(1);
  });
});

describe("capsule", () => {
  it("uses words for the recording state", () => {
    const { rerender } = render(<RecorderCapsule status={status({ state: "recording" })} />);
    expect(screen.getByRole("status").textContent).toContain("Recording");
    rerender(<RecorderCapsule status={status({ state: "decoding" })} />);
    expect(screen.getByRole("status").textContent).toContain("Closing…");
    expect(document.querySelector(".busy")).toBeTruthy();
  });
});
