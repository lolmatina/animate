import { useEffect } from "react";

import { useEngine } from "@/shared/engine";
import { hasMod, isTyping } from "@/shared/lib";

/**
 * Animate mode: Shift+Space plays and pauses (Space alone pans), `,` and
 * `.` step a frame, Home and End go to the start and the end.
 */
export function usePlaybackShortcuts() {
  const engine = useEngine();
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (isTyping(e.target) || hasMod(e) || e.altKey) return;
      if (!engine.app.is_animate()) return;
      let run: ((app: typeof engine.app) => void) | null = null;
      if (e.key === " " && e.shiftKey) run = (app) => app.toggle_play();
      else if (e.key === "," && !e.shiftKey) run = (app) => app.step(-1);
      else if (e.key === "." && !e.shiftKey) run = (app) => app.step(1);
      else if (e.key === "Home") run = (app) => app.go_to_start();
      else if (e.key === "End") run = (app) => app.go_to_end();
      if (!run) return;
      e.preventDefault();
      e.stopImmediatePropagation();
      engine.run(run);
    };
    // Capture: runs before the canvas shortcuts (Space pans there).
    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
  }, [engine]);
}
