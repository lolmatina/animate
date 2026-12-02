// View options kept per browser (a viewer convenience, not project data):
// snapping switches, rulers and the Canvas2D preview. Applied to the engine
// whenever they change.
import { useEffect, useSyncExternalStore } from "react";

import { useEngine } from "@/shared/engine";
import { hasMod, isTyping } from "@/shared/lib";

export interface ViewOptions {
  /** Round to whole units of the artboard. */
  snapPixels: boolean;
  /** Snap to objects, artboards and guides. */
  snapObjects: boolean;
  rulers: boolean;
  /** The active artboard drawn with Canvas2D, the runtime's default backend. */
  preview: boolean;
  /** The Curves panel above the timeline (Animate mode). */
  curves: boolean;
}

const KEY = "animate.viewOptions";
const DEFAULTS: ViewOptions = {
  snapPixels: true,
  snapObjects: true,
  rulers: true,
  preview: false,
  curves: false,
};

function load(): ViewOptions {
  try {
    const saved = JSON.parse(localStorage.getItem(KEY) ?? "{}") as Partial<ViewOptions>;
    return { ...DEFAULTS, ...saved };
  } catch {
    return DEFAULTS;
  }
}

let current = load();
const listeners = new Set<() => void>();

export function setViewOptions(patch: Partial<ViewOptions>) {
  current = { ...current, ...patch };
  try {
    localStorage.setItem(KEY, JSON.stringify(current));
  } catch {
    // Storage unavailable: the options last for this page.
  }
  for (const l of [...listeners]) l();
}

export function toggleRulers() {
  setViewOptions({ rulers: !current.rulers });
}

export function useViewOptions(): ViewOptions {
  return useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => current,
  );
}

/** Keeps the engine in step with the options; Shift+R toggles the rulers. */
export function useApplyViewOptions() {
  const engine = useEngine();
  const options = useViewOptions();
  useEffect(() => {
    engine.setSnapping(options.snapPixels, options.snapObjects);
    engine.setRulers(options.rulers);
  }, [engine, options]);
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (hasMod(e) || e.altKey || !e.shiftKey || e.key.toLowerCase() !== "r") return;
      if (isTyping(e.target)) return;
      e.preventDefault();
      toggleRulers();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);
}
