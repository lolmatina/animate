// SVG import from a file: the picker, the import dialog's state, the
// remembered target, and Ctrl/Cmd+Shift+K (design doc "Milestone 8 plan").
import { useEffect, useSyncExternalStore } from "react";

import { useEngine, type Engine, type SvgInfo } from "@/shared/engine";
import { hasMod, isTyping, openSvgFile } from "@/shared/lib";

/** A file waiting in the import dialog. */
export interface PendingImport {
  name: string;
  bytes: Uint8Array;
  info: SvgInfo;
}

let pending: PendingImport | null = null;
const listeners = new Set<() => void>();

function setPending(p: PendingImport | null) {
  pending = p;
  for (const l of [...listeners]) l();
}

/** The file in the import dialog, if it is open. */
export function usePendingImport(): PendingImport | null {
  return useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => pending,
  );
}

export function closeImportDialog() {
  setPending(null);
}

/**
 * Asks for an SVG file and opens the import dialog with its report. A file
 * that does not parse goes to the status bar instead.
 */
export async function chooseSvgFile(engine: Engine) {
  try {
    const file = await openSvgFile();
    if (!file) return;
    const info = engine.inspectSvg(file.bytes, file.name);
    if ("error" in info) {
      engine.store.setStatus(`${file.name}: ${info.error}`, true);
      return;
    }
    setPending({ name: file.name, bytes: file.bytes, info });
  } catch (err) {
    engine.store.setStatus(err instanceof Error ? err.message : String(err), true);
  }
}

export type ImportTarget = "artboard" | "new";

const TARGET_KEY = "animate.importTarget";

/** The target chosen last time (per browser). */
export function savedTarget(): ImportTarget {
  try {
    return localStorage.getItem(TARGET_KEY) === "new" ? "new" : "artboard";
  } catch {
    return "artboard";
  }
}

export function saveTarget(target: ImportTarget) {
  try {
    localStorage.setItem(TARGET_KEY, target);
  } catch {
    // Storage may be unavailable (private mode); the choice is not kept.
  }
}

/** Ctrl/Cmd+Shift+K: Import SVG… (Ctrl+Shift+I opens the developer tools). */
export function useImportSvgShortcut() {
  const engine = useEngine();
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (!hasMod(e) || !e.shiftKey || e.altKey || e.code !== "KeyK" || isTyping(e.target)) return;
      e.preventDefault();
      void chooseSvgFile(engine);
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [engine]);
}
