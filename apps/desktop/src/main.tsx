import { StrictMode } from "react";
import { createRoot } from "react-dom/client";

import { App } from "./App";
import { createClosedClient, createTauriClient } from "./client";
import type { ShellView } from "./types";
import "./styles.css";

const view = readView(window.location.search);

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <App client={desktopClient()} view={view} />
  </StrictMode>,
);

function desktopClient() {
  if ("__TAURI_INTERNALS__" in window) {
    return createTauriClient();
  }
  return createClosedClient();
}

function readView(search: string): ShellView {
  const value = new URLSearchParams(search).get("view");
  if (value === "overlay" || value === "review") {
    return value;
  }
  return "main";
}
