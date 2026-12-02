import { useEffect } from "react";

import { useEngine } from "@/shared/engine";
import { isTyping } from "@/shared/lib";

import { matches, SHORTCUTS } from "./shortcuts";

/** Installs the editor's keyboard shortcuts on the window. */
export function useShortcuts() {
  const engine = useEngine();
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (isTyping(e.target)) return;
      // Space pans while held (Shift+Space plays, in the playback feature).
      if (e.key === " " && !e.shiftKey) {
        e.preventDefault();
        if (!e.repeat) engine.run((app) => app.set_space(true));
        return;
      }
      const shortcut = SHORTCUTS.find((s) => matches(s, e));
      if (!shortcut) return;
      e.preventDefault();
      shortcut.run(engine, e);
    };
    const onKeyUp = (e: KeyboardEvent) => {
      if (e.key === " ") engine.run((app) => app.set_space(false));
    };
    // Releasing Space in another window must not leave panning on.
    const onBlur = () => engine.run((app) => app.set_space(false));
    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("keyup", onKeyUp);
    window.addEventListener("blur", onBlur);
    return () => {
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("keyup", onKeyUp);
      window.removeEventListener("blur", onBlur);
    };
  }, [engine]);
}
