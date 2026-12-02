import { useEffect } from "react";

import { useEngine, type Ease, type Engine } from "@/shared/engine";
import { hasMod, isTyping } from "@/shared/lib";

/** The interpolation menu: hold, linear and the CSS ease presets. */
export const EASES: { label: string; ease: Ease }[] = [
  { label: "Hold", ease: "hold" },
  { label: "Linear", ease: "linear" },
  { label: "Ease in", ease: [0.42, 0, 1, 1] },
  { label: "Ease out", ease: [0, 0, 0.58, 1] },
  { label: "Ease in-out", ease: [0.42, 0, 0.58, 1] },
];

export function selectedKeys(engine: Engine): string[] {
  return JSON.parse(engine.app.selected_keys()) as string[];
}

/** Sets the ease of the segments starting at the selected keys. */
export function setEase(engine: Engine, ease: Ease) {
  const keys = selectedKeys(engine);
  if (keys.length > 0) engine.apply([{ type: "setEase", keys, ease }]);
}

export function copyKeys(engine: Engine): number {
  const n = engine.app.copy_keys();
  if (n > 0) engine.store.setStatus(n === 1 ? "Copied 1 key" : `Copied ${n} keys`);
  return n;
}

export function pasteKeys(engine: Engine) {
  engine.run((app) => app.paste_keys());
}

export function deleteKeys(engine: Engine) {
  const keys = selectedKeys(engine);
  if (keys.length > 0) engine.apply([{ type: "deleteKeys", keys }]);
}

/** Animate mode: Ctrl/Cmd+C copies the selected keys, Ctrl/Cmd+V pastes. */
export function useKeyShortcuts() {
  const engine = useEngine();
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (isTyping(e.target) || !hasMod(e) || e.altKey || e.shiftKey) return;
      if (!engine.app.is_animate()) return;
      const key = e.key.toLowerCase();
      if (key === "c" && selectedKeys(engine).length > 0) {
        e.preventDefault();
        copyKeys(engine);
      } else if (key === "v") {
        e.preventDefault();
        pasteKeys(engine);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [engine]);
}
