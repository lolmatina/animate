// The shared scheduler: one requestAnimationFrame loop for every instance,
// one ResizeObserver for canvas sizes, one IntersectionObserver for
// visibility. The loop stops when nothing plays and restarts on demand.
import type { Engine } from "./wasm";

/** Longest step per frame, in seconds; absorbs long frames. */
const MAX_DT = 0.1;

export interface Client {
  readonly id: number;
  readonly canvas: HTMLCanvasElement;
  /** Artboard size, for pinning an unsized canvas. */
  readonly artboardSize: readonly [number, number];
  visible: boolean;
  /** Whether the canvas was checked for a CSS size (see `pinUnsized`). */
  layoutChecked: boolean;
  onEvent(kind: number): void;
}

/** Timing of one engine tick (see `@ani-mate/runtime/debug`). */
export interface TickStats {
  /** CPU time of the tick (advance + render of every instance), ms. */
  ms: number;
  /** Loaded instances. */
  instances: number;
  /** Instances on screen. */
  active: number;
  /** On-screen instances still playing after the tick. */
  playing: number;
}

let engine: Engine | undefined;
const clients = new Map<number, Client>();
const byCanvas = new Map<Element, Client>();
const tickListeners = new Set<(stats: TickStats) => void>();
let raf = 0;
/** Timestamp of the previous frame, or -1 when the next `dt` must be 0. */
let last = -1;
let resizeObserver: ResizeObserver | undefined;
let intersectionObserver: IntersectionObserver | undefined;
let pageListeners = false;

export function attach(e: Engine, client: Client): void {
  engine = e;
  clients.set(client.id, client);
  byCanvas.set(client.canvas, client);
  listenToPage();
  resizeObserver ??= new ResizeObserver((entries) => {
    for (const entry of entries) {
      const c = byCanvas.get(entry.target);
      if (c) measure(c, entry);
    }
  });
  intersectionObserver ??= new IntersectionObserver((entries) => {
    for (const entry of entries) {
      const c = byCanvas.get(entry.target);
      if (!c) continue;
      c.visible = entry.isIntersecting;
      engine?.set_active(c.id, c.visible);
      if (c.visible) wake();
    }
  });
  measure(client);
  resizeObserver.observe(client.canvas);
  intersectionObserver.observe(client.canvas);
}

export function detach(client: Client): void {
  clients.delete(client.id);
  byCanvas.delete(client.canvas);
  resizeObserver?.unobserve(client.canvas);
  intersectionObserver?.unobserve(client.canvas);
}

/** Makes sure a frame is coming. */
export function wake(): void {
  if (!raf && engine) raf = requestAnimationFrame(frame);
}

/**
 * Sizes the canvas backing store to its CSS content size × devicePixelRatio
 * and renders right away, so a canvas cleared by resizing is never shown.
 */
export function measure(client: Client, entry?: ResizeObserverEntry): void {
  if (!engine) return;
  const { canvas } = client;
  if (!client.layoutChecked && (canvas.clientWidth > 0 || canvas.clientHeight > 0)) {
    client.layoutChecked = true;
    if (pinUnsized(canvas, client.artboardSize)) entry = undefined;
  }
  const dpr = window.devicePixelRatio || 1;
  const css = entry?.contentBoxSize?.[0];
  let width = Math.round((css ? css.inlineSize : canvas.clientWidth) * dpr);
  let height = Math.round((css ? css.blockSize : canvas.clientHeight) * dpr);
  // The browser's exact device-pixel size avoids blur from rounding, but
  // only trust it when it agrees with the CSS size: some environments
  // (DPR emulation) report CSS pixels there.
  const exact = entry?.devicePixelContentBoxSize?.[0];
  if (exact && Math.abs(exact.inlineSize - width) <= 1 && Math.abs(exact.blockSize - height) <= 1) {
    width = exact.inlineSize;
    height = exact.blockSize;
  }
  if (canvas.width !== width || canvas.height !== height) {
    canvas.width = width;
    canvas.height = height;
  }
  engine.set_size(client.id, width, height, dpr);
  engine.draw(client.id);
}

/**
 * A canvas without a CSS size takes its layout size from its width/height
 * attributes, so sizing the backing store to the layout size would grow it
 * on every resize. Detect that per axis (change the attributes, see whether
 * the layout follows) and pin the size inline: the artboard size, or the
 * artboard's aspect ratio when the other axis has a CSS size. Returns
 * whether anything was pinned.
 */
function pinUnsized(canvas: HTMLCanvasElement, [aw, ah]: readonly [number, number]): boolean {
  const { width, height } = canvas;
  const w0 = canvas.clientWidth;
  const h0 = canvas.clientHeight;
  // Different factors per axis, so the aspect ratio changes a lot too: an
  // axis sized from the other one through the aspect ratio must move
  // visibly.
  canvas.width = width * 2 + 10;
  canvas.height = height * 3 + 10;
  const followsWidth = canvas.clientWidth !== w0;
  const followsHeight = canvas.clientHeight !== h0;
  canvas.width = width;
  canvas.height = height;
  if (followsWidth && followsHeight) {
    canvas.style.width = `${aw}px`;
    canvas.style.height = `${ah}px`;
  } else if (followsWidth && ah > 0) {
    canvas.style.width = `${(h0 * aw) / ah}px`;
  } else if (followsHeight && aw > 0) {
    canvas.style.height = `${(w0 * ah) / aw}px`;
  } else {
    return false;
  }
  return true;
}

/** Subscribes to per-tick timings. Returns an unsubscribe function. */
export function onTick(listener: (stats: TickStats) => void): () => void {
  tickListeners.add(listener);
  return () => tickListeners.delete(listener);
}

function frame(now: number): void {
  raf = 0;
  if (!engine) return;
  const dt = last < 0 ? 0 : Math.min((now - last) / 1000, MAX_DT);
  last = now;

  const t0 = performance.now();
  const playing = engine.tick(dt);
  const ms = performance.now() - t0;

  const events = engine.take_events();
  for (let i = 0; i + 1 < events.length; i += 2) {
    clients.get(events[i]!)?.onEvent(events[i + 1]!);
  }
  if (tickListeners.size > 0) {
    let active = 0;
    for (const c of clients.values()) if (c.visible) active++;
    const stats: TickStats = { ms, instances: clients.size, active, playing };
    for (const listener of tickListeners) listener(stats);
  }
  // An event handler may already have asked for a frame (play, seek).
  if (!raf) {
    if (playing > 0) raf = requestAnimationFrame(frame);
    else last = -1; // idle: the next frame starts from dt = 0
  }
}

function listenToPage(): void {
  if (pageListeners) return;
  pageListeners = true;
  // rAF stops in hidden tabs; don't jump ahead by the hidden time.
  document.addEventListener("visibilitychange", () => {
    if (!document.hidden) last = -1;
  });
  watchPixelRatio();
}

/** Re-measures every canvas when devicePixelRatio changes (zoom, monitor). */
function watchPixelRatio(): void {
  matchMedia(`(resolution: ${window.devicePixelRatio || 1}dppx)`).addEventListener(
    "change",
    () => {
      for (const client of clients.values()) measure(client);
      watchPixelRatio();
    },
    { once: true },
  );
}
