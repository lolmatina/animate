import { acquireFile, releaseFile } from "./files";
import { attach, detach, measure, wake, type Client } from "./scheduler";
import { getEngine, type Engine } from "./wasm";

export type Fit = "contain" | "cover" | "fill" | "none";
export type Alignment =
  | "topLeft"
  | "top"
  | "topRight"
  | "left"
  | "center"
  | "right"
  | "bottomLeft"
  | "bottom"
  | "bottomRight";
export type Renderer = "canvas2d" | "webgl2";
export type AniMateEvent = "complete" | "loop";

export interface LoadOptions {
  /** URL of the file. Give either `src` or `data`. */
  src?: string;
  /** The file itself, as JSON text or a parsed object. */
  data?: string | object;
  /** The canvas to draw on. Its backing store is managed by the runtime. */
  canvas: HTMLCanvasElement;
  /** Artboard name. Default: the first artboard. */
  artboard?: string;
  /** Animation name. Default: the first animation. */
  animation?: string;
  /** Default true. Off when the user prefers reduced motion. */
  autoplay?: boolean;
  /** Default "canvas2d". "webgl2" falls back to Canvas2D when unavailable. */
  renderer?: Renderer;
  /** Default "contain". "none" draws one artboard unit per CSS pixel. */
  fit?: Fit;
  /** Default "center". */
  alignment?: Alignment;
  /** Autoplay even when the user prefers reduced motion. Default false. */
  ignoreReducedMotion?: boolean;
}

const EVENT_KINDS: Record<number, AniMateEvent> = { 1: "complete", 2: "loop" };
let warnedFallback = false;

/** One animated artboard on one canvas. Create with `AniMate.load`. */
export class AniMate {
  readonly #engine: Engine;
  readonly #client: Client;
  readonly #fileKey: unknown;
  readonly #listeners: Record<AniMateEvent, Set<() => void>> = {
    complete: new Set(),
    loop: new Set(),
  };
  #destroyed = false;

  /**
   * Loads a file and shows it on `options.canvas`. Resolves once the first
   * frame is drawn; rejects if the file cannot be fetched or parsed, or if
   * the artboard or animation does not exist.
   */
  static async load(options: LoadOptions): Promise<AniMate> {
    const { src, data, canvas } = options;
    if (!(canvas instanceof HTMLCanvasElement)) {
      throw new TypeError("AniMate.load: `canvas` must be an HTMLCanvasElement");
    }
    let key: unknown;
    let read: () => Promise<string>;
    if (src !== undefined && data !== undefined) {
      throw new TypeError("AniMate.load: give either `src` or `data`, not both");
    } else if (src !== undefined) {
      const url = new URL(src, document.baseURI).href;
      key = `src:${url}`;
      read = async () => {
        const response = await fetch(url);
        if (!response.ok) throw new Error(`failed to fetch ${url}: HTTP ${response.status}`);
        return response.text();
      };
    } else if (typeof data === "string") {
      key = `data:${data}`;
      read = async () => data;
    } else if (typeof data === "object" && data !== null) {
      key = data;
      read = async () => JSON.stringify(data);
    } else {
      throw new TypeError("AniMate.load: `src` or `data` is required");
    }

    const engine = await getEngine();
    const file = await acquireFile(engine, key, read);
    let id: number;
    try {
      id = engine.create_instance(file, options.artboard, canvas, options.renderer ?? "canvas2d");
    } catch (err) {
      releaseFile(engine, key);
      throw err;
    }
    try {
      engine.set_layout(id, options.fit ?? "contain", options.alignment ?? "center");
      if (options.animation !== undefined) engine.set_animation(id, options.animation);
    } catch (err) {
      engine.destroy_instance(id);
      releaseFile(engine, key);
      throw err;
    }
    if (options.renderer === "webgl2" && engine.renderer(id) !== "webgl2" && !warnedFallback) {
      warnedFallback = true;
      console.warn("AniMate: WebGL2 is not available; using Canvas2D instead.");
    }

    const anim = new AniMate(engine, id, canvas, key);
    const reduceMotion =
      !options.ignoreReducedMotion && matchMedia("(prefers-reduced-motion: reduce)").matches;
    if ((options.autoplay ?? true) && !reduceMotion) anim.play();
    return anim;
  }

  private constructor(engine: Engine, id: number, canvas: HTMLCanvasElement, fileKey: unknown) {
    this.#engine = engine;
    this.#fileKey = fileKey;
    const size = engine.artboard_size(id);
    this.#client = {
      id,
      canvas,
      artboardSize: [size[0] ?? 0, size[1] ?? 0],
      visible: true,
      layoutChecked: false,
      onEvent: (kind) => {
        const name = EVENT_KINDS[kind];
        if (name) for (const cb of [...this.#listeners[name]]) cb();
      },
    };
    // Sizes the canvas and draws the first frame synchronously.
    attach(engine, this.#client);
  }

  /** The backend in use (after any fallback). */
  get renderer(): Renderer {
    return this.#destroyed ? "canvas2d" : (this.#engine.renderer(this.#client.id) as Renderer);
  }

  /** Animation names of the artboard, in file order. */
  get animations(): string[] {
    return this.#destroyed ? [] : this.#engine.animations(this.#client.id);
  }

  /** The current animation's name. */
  get animation(): string | undefined {
    return this.#destroyed ? undefined : this.#engine.animation(this.#client.id);
  }

  /** The artboard's size in artboard units (CSS px at fit "none"). */
  get artboardSize(): { width: number; height: number } {
    const [width, height] = this.#client.artboardSize;
    return { width, height };
  }

  /**
   * Changes fit and alignment without restarting playback. Throws for
   * unknown names.
   */
  setLayout(fit: Fit, alignment: Alignment): void {
    if (this.#destroyed) return;
    this.#engine.set_layout(this.#client.id, fit, alignment);
    this.#engine.draw(this.#client.id);
  }

  /**
   * Resumes playback. With `name`, switches to that animation first (from
   * time 0) unless it is already the current one. Throws for unknown names.
   */
  play(name?: string): void {
    if (this.#destroyed) return;
    const id = this.#client.id;
    if (name !== undefined && name !== this.#engine.animation(id)) {
      this.#engine.set_animation(id, name);
    }
    this.#engine.play(id);
    wake();
  }

  pause(): void {
    if (this.#destroyed) return;
    this.#engine.pause(this.#client.id);
  }

  /** Pauses and returns to time 0. */
  stop(): void {
    if (this.#destroyed) return;
    this.#engine.stop(this.#client.id);
    wake();
  }

  /** Jumps to `seconds`, clamped to the animation. */
  seek(seconds: number): void {
    if (this.#destroyed) return;
    this.#engine.seek(this.#client.id, seconds);
    wake();
  }

  /** Subscribes to an event. Returns an unsubscribe function. */
  on(event: AniMateEvent, callback: () => void): () => void {
    const set = this.#listeners[event];
    if (!set) throw new TypeError(`AniMate.on: unknown event ${JSON.stringify(event)}`);
    set.add(callback);
    return () => set.delete(callback);
  }

  /** Re-reads the canvas size. Normally automatic. */
  resize(): void {
    if (this.#destroyed) return;
    measure(this.#client);
  }

  /** Stops drawing and frees the instance. Further calls do nothing. */
  destroy(): void {
    if (this.#destroyed) return;
    this.#destroyed = true;
    const { id, canvas } = this.#client;
    const webgl = this.#engine.renderer(id) === "webgl2";
    detach(this.#client);
    this.#engine.destroy_instance(id);
    releaseFile(this.#engine, this.#fileKey);
    this.#listeners.complete.clear();
    this.#listeners.loop.clear();
    // Free the WebGL context slot now (browsers allow only ~16 per page)
    // instead of when the canvas is garbage collected.
    if (webgl) canvas.getContext("webgl2")?.getExtension("WEBGL_lose_context")?.loseContext();
  }
}
