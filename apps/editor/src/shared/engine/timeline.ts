// Mounts the timeline's key lanes canvas: sizing, theme and input. The
// lanes are drawn by Rust from a display list; scrubbing, selecting and
// dragging keys happen in Rust too (design doc §5.2).
import { cssCursor } from "./canvas";
import type { Engine } from "./engine";

/** Modifier bits (crates/editor-wasm/src/app.rs). */
const SHIFT = 1;
const ALT = 2;
const CTRL = 4;

/** Row height and time ruler height in CSS px (crates/editor timeline.rs). */
export const TIMELINE_ROW = 24;
export const TIMELINE_RULER = 24;

/** Wheel deltas in lines, in CSS px. */
const LINE = 16;

function flags(e: MouseEvent): number {
  return (e.shiftKey ? SHIFT : 0) | (e.altKey ? ALT : 0) | (e.ctrlKey || e.metaKey ? CTRL : 0);
}

export interface TimelineMountOptions {
  /** Vertical wheel scrolling over the lanes scrolls the track list. */
  scrollRows: (dy: number) => void;
  /** A key was double-clicked (and is now selected, at the playhead). */
  onKeyDoubleClick?: () => void;
}

/** Mounts the lanes canvas in `container`. Returns the unmount function. */
export function mountTimeline(
  engine: Engine,
  container: HTMLElement,
  options: TimelineMountOptions,
): () => void {
  const { app, timeline: canvas } = engine;
  canvas.style.cssText = "display:block;width:100%;height:100%;touch-action:none";
  canvas.dataset.testid = "timeline-lanes";
  container.append(canvas);
  setTimelineTheme(engine);

  const resize = (width: number, height: number) => {
    const ratio = window.devicePixelRatio || 1;
    canvas.width = Math.round(width * ratio);
    canvas.height = Math.round(height * ratio);
    app.set_timeline_size(width, height);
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
  const showCursor = (e: MouseEvent) => {
    canvas.style.cursor = cssCursor(app.timeline_cursor(...point(e)));
  };
  const onDown = (e: PointerEvent) => {
    if (e.button !== 0) return;
    e.preventDefault();
    if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
    canvas.setPointerCapture(e.pointerId);
    const [x, y] = point(e);
    engine.run((a) => a.timeline_pointer_down(x, y, flags(e)));
    showCursor(e);
  };
  const onMove = (e: PointerEvent) => {
    if (canvas.hasPointerCapture(e.pointerId)) {
      const [x, y] = point(e);
      engine.run((a) => a.timeline_pointer_move(x, y, flags(e)));
    }
    showCursor(e);
  };
  const onUp = (e: PointerEvent) => {
    if (!canvas.hasPointerCapture(e.pointerId)) return;
    canvas.releasePointerCapture(e.pointerId);
    const [x, y] = point(e);
    engine.run((a) => a.timeline_pointer_up(x, y, flags(e)));
    showCursor(e);
  };
  const onWheel = (e: WheelEvent) => {
    e.preventDefault();
    const unit = e.deltaMode === 1 ? LINE : e.deltaMode === 2 ? canvas.clientHeight : 1;
    const [x] = point(e);
    if (e.ctrlKey || e.metaKey) {
      engine.run((a) => a.timeline_wheel(0, e.deltaY * unit, true, x));
    } else if (e.shiftKey || Math.abs(e.deltaX) > Math.abs(e.deltaY)) {
      const dx = e.deltaX !== 0 ? e.deltaX : e.deltaY;
      engine.run((a) => a.timeline_wheel(dx * unit, 0, false, x));
    } else {
      options.scrollRows(e.deltaY * unit);
    }
  };
  // A right-click selects the key under it; the engine says whether the
  // keys' menu (a React handler further up) opens.
  const onContextMenu = (e: MouseEvent) => {
    const [x, y] = point(e);
    const open = engine.run((a) => a.timeline_context_menu(x, y, flags(e)));
    engine.frame();
    if (!open) {
      e.preventDefault();
      e.stopPropagation();
    }
  };

  // A double-click on a key selects it, moves the playhead to it and shows
  // it in the inspector's key panel.
  const onDoubleClick = (e: MouseEvent) => {
    const [x, y] = point(e);
    const hit = engine.run((a) => a.timeline_double_click(x, y, flags(e)));
    engine.frame();
    if (hit) options.onKeyDoubleClick?.();
  };

  canvas.addEventListener("pointerdown", onDown);
  canvas.addEventListener("pointermove", onMove);
  canvas.addEventListener("pointerup", onUp);
  canvas.addEventListener("pointercancel", onUp);
  canvas.addEventListener("wheel", onWheel, { passive: false });
  canvas.addEventListener("contextmenu", onContextMenu);
  canvas.addEventListener("dblclick", onDoubleClick);
  return () => {
    canvas.removeEventListener("dblclick", onDoubleClick);
    observer.disconnect();
    canvas.removeEventListener("pointerdown", onDown);
    canvas.removeEventListener("pointermove", onMove);
    canvas.removeEventListener("pointerup", onUp);
    canvas.removeEventListener("pointercancel", onUp);
    canvas.removeEventListener("wheel", onWheel);
    canvas.removeEventListener("contextmenu", onContextMenu);
    canvas.remove();
  };
}

/**
 * Passes the theme's colors (in `TimelineRole` order) and font to the lanes
 * and the curve editor.
 */
export function setTimelineTheme(engine: Engine) {
  const style = getComputedStyle(document.documentElement);
  const token = (name: string, fallback: string) =>
    style.getPropertyValue(name).trim() || fallback;
  const selection = token("--selection", "#388bfd");
  const alpha = (hex: string, a: string) => (/^#[0-9a-f]{6}$/i.test(hex) ? `${hex}${a}` : hex);
  engine.app.set_timeline_theme(
    [
      token("--background", "#18181b"), // background
      token("--background", "#1c1c1f"), // ruler
      token("--border", "#2e2e33"), // border
      token("--muted-foreground", "#5c5f6a"), // tick
      token("--muted-foreground", "#9a9ca5"), // text
      alpha(selection, "1f"), // row-selected
      "rgba(0,0,0,0.25)", // past-end
      token("--ring", "#4b4e57"), // segment
      token("--foreground", "#c8cad0"), // key
      selection, // key-selected
      token("--playhead", "#f24822"), // playhead
      alpha(selection, "33"), // marquee
      "rgba(255,255,255,0.06)", // grid
      token("--curve", "#b4b6be"), // curve
      token("--curve-x", "#f2545b"), // curve-x
      token("--curve-y", "#3ecf8e"), // curve-y
      token("--foreground", "#e8e8ea"), // handle
      "rgba(255,255,255,0.05)", // flat-box
    ],
    `10px ${getComputedStyle(document.body).fontFamily}`,
  );
}
