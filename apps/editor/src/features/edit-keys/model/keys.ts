import { useEffect } from "react";

import { useEngine, type Engine } from "@/shared/engine";
import { hasMod, isTyping } from "@/shared/lib";

export function selectedKeys(engine: Engine): string[] {
  return JSON.parse(engine.app.selected_keys()) as string[];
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
