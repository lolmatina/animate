import { useCallback, useEffect } from "react";

import { useEngine } from "@/shared/engine";
import { fileName, hasMod, isTyping, RUNTIME_FILE, saveFile } from "@/shared/lib";

function message(err: unknown) {
  return err instanceof Error ? err.message : String(err);
}

/**
 * Exports the runtime file (`.anim`): no editor data, hidden layers left
 * out, minified, checked with the runtime's loader first (design doc §7.2).
 */
export function useExportRuntime(projectName: string) {
  const engine = useEngine();
  return useCallback(async () => {
    let json: string;
    try {
      json = engine.app.export();
    } catch (err) {
      // The editor only holds documents that load, so this is a bug.
      engine.store.setStatus(`Export failed (please report this bug): ${message(err)}`, true);
      return;
    }
    try {
      const result = await saveFile(json, {
        suggestedName: fileName(projectName, ".anim"),
        type: RUNTIME_FILE,
      });
      if (result.kind === "saved") engine.store.setStatus(`Exported ${result.handle.name}`);
      if (result.kind === "downloaded") engine.store.setStatus("Runtime file downloaded");
    } catch (err) {
      engine.store.setStatus(`Could not export: ${message(err)}`, true);
    }
  }, [engine, projectName]);
}

/** Ctrl/Cmd+E exports. */
export function useExportShortcut(projectName: string) {
  const run = useExportRuntime(projectName);
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (!hasMod(e) || e.altKey || e.shiftKey || e.key.toLowerCase() !== "e") return;
      if (isTyping(e.target)) return;
      e.preventDefault();
      void run();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [run]);
}
