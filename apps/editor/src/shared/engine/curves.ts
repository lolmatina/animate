// Mounts the curve editor's canvas: sizing, theme and input. The graph is
// drawn by Rust from a display list; selecting, dragging keys and ease
// handles, panning and zooming happen in Rust too (milestone 7 plan).
import { hasMod, isTyping } from "@/shared/lib";

import { cssCursor } from "./canvas";
import type { Engine } from "./engine";
import { setTimelineTheme } from "./timeline";

/** Modifier bits (crates/editor-wasm/src/app.rs). */
const SHIFT = 1;
const ALT = 2;
const CTRL = 4;
const MIDDLE = 8;

/** Wheel deltas in lines, in CSS px. */
const LINE = 16;

function flags(e: MouseEvent): number {
  return (
    (e.shiftKey ? SHIFT : 0) |
    (e.altKey ? ALT : 0) |
    (e.ctrlKey || e.metaKey ? CTRL : 0) |
    (e.button === 1 || (e.buttons & 4) !== 0 ? MIDDLE : 0)
  );
}

/** Mounts the curves canvas in `container`. Returns the unmount function. */
export function mountCurves(engine: Engine, container: HTMLElement): () => void {
  const { app, curves: canvas } = engine;
  canvas.style.cssText = "display:block;width:100%;height:100%;touch-action:none";
  canvas.dataset.testid = "curves-canvas";
  container.append(canvas);
  setTimelineTheme(engine);

  const resize = (width: number, height: number) => {
    const ratio = window.devicePixelRatio || 1;
    canvas.width = Math.round(width * ratio);
    canvas.height = Math.round(height * ratio);
    app.set_curves_size(width, height);
    engine.frame();
  };
  const observer = new ResizeObserver(([entry]) => {
    if (entry) resize(entry.contentRect.width, entry.contentRect.height);
  });
  observer.observe(container);

  const point = (e: MouseEvent): [number, number] => {
    const r = canvas.getBoundingClientRect();
    return [e.clientX - r.left, e.clientY - r.top];
  };
  let hovered = false;
  const showCursor = (e: MouseEvent) => {
    canvas.style.cursor = cssCursor(app.curves_cursor(...point(e)));
  };
  const onDown = (e: PointerEvent) => {
    if (e.button !== 0 && e.button !== 1) return;
    e.preventDefault();
    if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
    canvas.setPointerCapture(e.pointerId);
    const [x, y] = point(e);
    engine.run((a) => a.curves_pointer_down(x, y, flags(e)));
    showCursor(e);
  };
  const onMove = (e: PointerEvent) => {
    hovered = true;
    if (canvas.hasPointerCapture(e.pointerId)) {
      const [x, y] = point(e);
      engine.run((a) => a.curves_pointer_move(x, y, flags(e)));
    }
    showCursor(e);
  };
  const onUp = (e: PointerEvent) => {
    if (!canvas.hasPointerCapture(e.pointerId)) return;
    canvas.releasePointerCapture(e.pointerId);
    const [x, y] = point(e);
    engine.run((a) => a.curves_pointer_up(x, y, flags(e)));
    showCursor(e);
  };
  const onLeave = () => {
    hovered = false;
  };
  const onWheel = (e: WheelEvent) => {
    e.preventDefault();
    const unit = e.deltaMode === 1 ? LINE : e.deltaMode === 2 ? canvas.clientHeight : 1;
    const [x, y] = point(e);
    engine.run((a) => a.curves_wheel(e.deltaX * unit, e.deltaY * unit, x, y, flags(e)));
  };
  // A right-click selects what is under it; the engine says whether the
  // keys' menu (a React handler further up) opens.
  const onContextMenu = (e: MouseEvent) => {
    const [x, y] = point(e);
    const open = engine.run((a) => a.curves_context_menu(x, y, flags(e)));
    engine.frame();
    if (!open) {
      e.preventDefault();
      e.stopPropagation();
    }
  };
  // F frames the shown curves while the pointer is over them.
  const onKeyDown = (e: KeyboardEvent) => {
    if (!hovered || hasMod(e) || e.altKey || e.shiftKey || isTyping(e.target)) return;
    if (e.key.toLowerCase() !== "f") return;
    e.preventDefault();
    engine.run((a) => a.fit_curves());
  };
  // The middle button pans; keep the browser's autoscroll out of it.
  const onAuxDown = (e: MouseEvent) => {
    if (e.button === 1) e.preventDefault();
  };

  canvas.addEventListener("pointerdown", onDown);
  canvas.addEventListener("pointermove", onMove);
  canvas.addEventListener("pointerup", onUp);
  canvas.addEventListener("pointercancel", onUp);
  canvas.addEventListener("pointerleave", onLeave);
  canvas.addEventListener("mousedown", onAuxDown);
  canvas.addEventListener("wheel", onWheel, { passive: false });
  canvas.addEventListener("contextmenu", onContextMenu);
  window.addEventListener("keydown", onKeyDown);
  return () => {
    observer.disconnect();
    canvas.removeEventListener("pointerdown", onDown);
    canvas.removeEventListener("pointermove", onMove);
    canvas.removeEventListener("pointerup", onUp);
    canvas.removeEventListener("pointercancel", onUp);
    canvas.removeEventListener("pointerleave", onLeave);
    canvas.removeEventListener("mousedown", onAuxDown);
    canvas.removeEventListener("wheel", onWheel);
    canvas.removeEventListener("contextmenu", onContextMenu);
    window.removeEventListener("keydown", onKeyDown);
    canvas.remove();
    // Hidden: nothing is drawn until the panel mounts again.
    app.set_curves_size(0, 0);
  };
}
