import { useEffect, useSyncExternalStore } from "react";

import { useEngine } from "@/shared/engine";
import { projectStore } from "@/shared/lib";

/** Quiet time after the last change before saving (design doc §7.3). */
const DELAY_MS = 1000;

export type AutosaveState =
  | { state: "saved" }
  | { state: "pending" }
  | { state: "saving" }
  | { state: "error"; message: string };

let current: AutosaveState = { state: "saved" };
const listeners = new Set<() => void>();

function set(next: AutosaveState) {
  current = next;
  for (const l of [...listeners]) l();
}

/** Whether the open project is saved in this browser. */
export function useAutosaveState(): AutosaveState {
  return useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => current,
  );
}

/**
 * Saves the open project to the project store 1 s after the last change to
 * anything in the project file, right away when the page is hidden or
 * closed, and when the editor closes.
 */
export function useAutosave(projectId: string) {
  const engine = useEngine();
  useEffect(() => {
    let timer: ReturnType<typeof setTimeout> | undefined;
    let dirty = false;
    // Writes run one after another, in order.
    let writing: Promise<unknown> = Promise.resolve();

    const write = () => {
      clearTimeout(timer);
      timer = undefined;
      if (!dirty) return;
      dirty = false;
      // Taken now: the document may change while the write runs.
      const data = engine.app.project();
      set({ state: "saving" });
      writing = writing
        .then(() => projectStore().save(projectId, data))
        .then(
          () => set(dirty ? { state: "pending" } : { state: "saved" }),
          (err: unknown) =>
            set({
              state: "error",
              message: err instanceof Error ? err.message : String(err),
            }),
        );
    };
    const changed = () => {
      dirty = true;
      if (current.state !== "pending") set({ state: "pending" });
      clearTimeout(timer);
      timer = setTimeout(write, DELAY_MS);
    };
    const onVisibility = () => {
      if (document.visibilityState === "hidden") write();
    };

    set({ state: "saved" });
    const off = engine.store.subscribe("project", changed);
    document.addEventListener("visibilitychange", onVisibility);
    window.addEventListener("pagehide", write);
    return () => {
      off();
      document.removeEventListener("visibilitychange", onVisibility);
      window.removeEventListener("pagehide", write);
      write();
    };
  }, [engine, projectId]);
}
