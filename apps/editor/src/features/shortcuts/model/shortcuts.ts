import type { Engine } from "@/shared/engine";

/** A shortcut: the key (`KeyboardEvent.key`, lowercase for letters) and modifiers. */
interface Shortcut {
  key: string;
  /** Ctrl, or Cmd on macOS. */
  mod?: boolean;
  shift?: boolean;
  /** Also fires with Shift held (the action reads Shift itself). */
  anyShift?: boolean;
  run: (engine: Engine, e: KeyboardEvent) => void;
}

const nudge = (dx: number, dy: number) => (engine: Engine, e: KeyboardEvent) => {
  const step = e.shiftKey ? 10 : 1;
  engine.run((app) => app.nudge(dx * step, dy * step));
};

/** The core set (design doc §10, milestone 3). */
export const SHORTCUTS: Shortcut[] = [
  { key: "z", mod: true, run: (e) => e.run((app) => app.undo()) },
  { key: "z", mod: true, shift: true, run: (e) => e.run((app) => app.redo()) },
  { key: "y", mod: true, run: (e) => e.run((app) => app.redo()) },
  { key: "Delete", run: (e) => e.run((app) => app.delete_selection()) },
  { key: "Backspace", run: (e) => e.run((app) => app.delete_selection()) },
  { key: "a", mod: true, run: (e) => e.run((app) => app.select_all()) },
  { key: "Escape", run: (e) => e.run((app) => app.escape()) },
  { key: "ArrowLeft", anyShift: true, run: nudge(-1, 0) },
  { key: "ArrowRight", anyShift: true, run: nudge(1, 0) },
  { key: "ArrowUp", anyShift: true, run: nudge(0, -1) },
  { key: "ArrowDown", anyShift: true, run: nudge(0, 1) },
  { key: "0", mod: true, run: (e) => e.run((app) => app.zoom_to_fit()) },
  { key: "1", mod: true, run: (e) => e.run((app) => app.set_zoom(1)) },
  { key: "+", anyShift: true, run: (e) => e.run((app) => app.zoom_by(2)) },
  { key: "=", anyShift: true, run: (e) => e.run((app) => app.zoom_by(2)) },
  { key: "-", run: (e) => e.run((app) => app.zoom_by(0.5)) },
  { key: "v", run: (e) => e.setTool("select") },
  { key: "h", run: (e) => e.setTool("hand") },
];

export function matches(s: Shortcut, e: KeyboardEvent): boolean {
  const key = e.key.length === 1 ? e.key.toLowerCase() : e.key;
  return (
    key === s.key &&
    (e.ctrlKey || e.metaKey) === !!s.mod &&
    (s.anyShift || e.shiftKey === !!s.shift) &&
    !e.altKey
  );
}

/** Keys typed into a field belong to the field. */
export function isTyping(target: EventTarget | null): boolean {
  return (
    target instanceof HTMLElement &&
    (target.isContentEditable || ["INPUT", "TEXTAREA", "SELECT"].includes(target.tagName))
  );
}
