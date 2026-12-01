// Mounts the engine's canvas in a container: sizing (ResizeObserver, device
// pixel ratio) and input forwarding. Pointer, wheel and modifier input go
// straight to Rust; React is not involved (design doc §3).
import type { Engine } from "./engine";

/** Modifier bits of the `flags` argument (crates/editor-wasm/src/app.rs). */
const SHIFT = 1;
const ALT = 2;
const CTRL = 4;
const MIDDLE = 8;

/** Wheel deltas in lines or pages, in CSS px. */
const LINE = 16;

const ROTATE_CURSOR = `url("data:image/svg+xml,${encodeURIComponent(
  '<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24">' +
    '<path d="M6 13a6 6 0 1 0 6-6H9" fill="none" stroke="white" stroke-width="4" stroke-linecap="round"/>' +
    '<path d="M6 13a6 6 0 1 0 6-6H9" fill="none" stroke="black" stroke-width="2" stroke-linecap="round"/>' +
    '<path d="M10 3.5 6 7l4 3.5z" fill="black" stroke="white"/></svg>',
)}") 12 12, crosshair`;

/** The CSS cursor for the engine's cursor name. */
export function cssCursor(name: string): string {
  if (name.startsWith("resize:")) {
    // Angles are counterclockwise from horizontal; resize cursors come in
    // four directions.
    const angle = Number(name.slice(7));
    const bucket = ((Math.round(angle / 45) % 4) + 4) % 4;
    return ["ew-resize", "nesw-resize", "ns-resize", "nwse-resize"][bucket]!;
  }
  if (name === "rotate") return ROTATE_CURSOR;
  return name;
}

function flags(e: PointerEvent | MouseEvent, middle = false): number {
  return (
    (e.shiftKey ? SHIFT : 0) |
    (e.altKey ? ALT : 0) |
    (e.ctrlKey || e.metaKey ? CTRL : 0) |
    (middle ? MIDDLE : 0)
  );
}

/** Mounts the canvas in `container`. Returns the unmount function. */
export function mountCanvas(engine: Engine, container: HTMLElement): () => void {
  const { app, canvas } = engine;
  canvas.style.cssText = "display:block;width:100%;height:100%;touch-action:none;outline:none";
  canvas.tabIndex = 0;
  container.append(canvas);

  // ---- Size ----
  let cssSize = { width: 0, height: 0 };
  let deviceSize: { width: number; height: number } | null = null;
  const resize = () => {
    const ratio = window.devicePixelRatio || 1;
    let width = Math.round(cssSize.width * ratio);
    let height = Math.round(cssSize.height * ratio);
    // The browser's exact device-pixel size avoids blur from rounding, but
    // only trust it when it agrees with the CSS size: some environments (DPR
    // emulation) report CSS pixels there. Same rule as the runtime.
    if (
      deviceSize &&
      Math.abs(deviceSize.width - width) <= 1 &&
      Math.abs(deviceSize.height - height) <= 1
    ) {
      ({ width, height } = deviceSize);
    }
    if (canvas.width !== width || canvas.height !== height) {
      canvas.width = width;
      canvas.height = height;
    }
    app.set_size(width, height, ratio);
    // Draw right away: resizing cleared the canvas.
    engine.frame();
  };
  const observer = new ResizeObserver(([entry]) => {
    if (!entry) return;
    cssSize = { width: entry.contentRect.width, height: entry.contentRect.height };
    const box = entry.devicePixelContentBoxSize?.[0];
    deviceSize = box ? { width: box.inlineSize, height: box.blockSize } : null;
    resize();
  });
  try {
    observer.observe(canvas, { box: "device-pixel-content-box" });
  } catch {
    observer.observe(canvas);
  }
  // A ratio change (zoom, another screen) without a size change.
  let ratioQuery: MediaQueryList | undefined;
  const watchRatio = () => {
    ratioQuery?.removeEventListener("change", onRatio);
    ratioQuery = matchMedia(`(resolution: ${window.devicePixelRatio}dppx)`);
    ratioQuery.addEventListener("change", onRatio);
  };
  const onRatio = () => {
    deviceSize = null;
    resize();
    watchRatio();
  };
  watchRatio();

  // ---- Pointer ----
  const point = (e: MouseEvent): [number, number] => {
    const r = canvas.getBoundingClientRect();
    return [e.clientX - r.left, e.clientY - r.top];
  };
  // The pointer's last position over the canvas, so the cursor can follow
  // changes that come without pointer movement (tool, Space, camera).
  let last: [number, number] | null = null;
  const showCursor = () => {
    canvas.style.cursor = last ? cssCursor(app.cursor(...last)) : "default";
  };
  const updateCursor = (e: MouseEvent) => {
    last = point(e);
    showCursor();
  };
  const onLeave = () => {
    last = null;
  };
  const offView = engine.store.subscribe("view", showCursor);
  let middle = false;

  const onDown = (e: PointerEvent) => {
    if (e.button !== 0 && e.button !== 1) return;
    e.preventDefault();
    // Keyboard shortcuts apply to the canvas, not a focused panel input.
    if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
    canvas.focus({ preventScroll: true });
    canvas.setPointerCapture(e.pointerId);
    middle = e.button === 1;
    const [x, y] = point(e);
    engine.run((a) => a.pointer_down(x, y, flags(e, middle)));
    updateCursor(e);
  };
  const onMove = (e: PointerEvent) => {
    // While dragging, every sample (pen and paths will need them).
    const events = app.is_dragging() && e.getCoalescedEvents ? e.getCoalescedEvents() : [];
    engine.run((a) => {
      for (const c of events.length > 0 ? events : [e]) {
        const [x, y] = point(c);
        a.pointer_move(x, y, flags(c, middle));
      }
    });
    updateCursor(e);
  };
  const onUp = (e: PointerEvent) => {
    if (!canvas.hasPointerCapture(e.pointerId)) return;
    canvas.releasePointerCapture(e.pointerId);
    const [x, y] = point(e);
    engine.run((a) => a.pointer_up(x, y, flags(e, middle)));
    middle = false;
    updateCursor(e);
  };
  const onWheel = (e: WheelEvent) => {
    e.preventDefault();
    const unit = e.deltaMode === 1 ? LINE : e.deltaMode === 2 ? canvas.clientHeight : 1;
    const [x, y] = point(e);
    const zoom = e.ctrlKey || e.metaKey;
    // Shift+wheel scrolls sideways on mice that only scroll vertically.
    const [dx, dy] =
      e.shiftKey && e.deltaX === 0 && !zoom ? [e.deltaY, 0] : [e.deltaX, e.deltaY];
    engine.run((a) => a.wheel(dx * unit, dy * unit, zoom, x, y));
  };
  const noMenu = (e: Event) => e.preventDefault();
  // Middle-button autoscroll.
  const noAutoscroll = (e: MouseEvent) => {
    if (e.button === 1) e.preventDefault();
  };

  canvas.addEventListener("pointerdown", onDown);
  canvas.addEventListener("pointermove", onMove);
  canvas.addEventListener("pointerup", onUp);
  canvas.addEventListener("pointercancel", onUp);
  canvas.addEventListener("pointerleave", onLeave);
  canvas.addEventListener("wheel", onWheel, { passive: false });
  canvas.addEventListener("contextmenu", noMenu);
  canvas.addEventListener("mousedown", noAutoscroll);

  return () => {
    observer.disconnect();
    offView();
    ratioQuery?.removeEventListener("change", onRatio);
    canvas.removeEventListener("pointerleave", onLeave);
    canvas.removeEventListener("pointerdown", onDown);
    canvas.removeEventListener("pointermove", onMove);
    canvas.removeEventListener("pointerup", onUp);
    canvas.removeEventListener("pointercancel", onUp);
    canvas.removeEventListener("wheel", onWheel);
    canvas.removeEventListener("contextmenu", noMenu);
    canvas.removeEventListener("mousedown", noAutoscroll);
    canvas.remove();
  };
}
