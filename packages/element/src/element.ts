import { AniMate, type Alignment, type Fit, type Renderer } from "@ani-mate/runtime";

/** Attributes that only take effect by loading the instance again. */
const RELOAD = new Set(["src", "artboard", "renderer", "ignore-reduced-motion"]);

// Lets the module be imported where the DOM does not exist (server-side
// rendering); the element is only defined in the browser.
const Base = (typeof HTMLElement === "undefined" ? class {} : HTMLElement) as typeof HTMLElement;

let baseSheet: CSSStyleSheet | undefined;

/** Shared styles: a block by default; the canvas fills the host. */
function styles(): CSSStyleSheet {
  if (!baseSheet) {
    baseSheet = new CSSStyleSheet();
    // The canvas is positioned out of flow so it never sizes the host.
    baseSheet.replaceSync(`
      :host { display: block; position: relative; }
      :host([hidden]) { display: none; }
      canvas { position: absolute; inset: 0; width: 100%; height: 100%; display: block; }
    `);
  }
  return baseSheet;
}

/** Events of `<ani-mate>`, on top of the usual element events. */
export interface AniMateElementEventMap extends Omit<HTMLElementEventMap, "load" | "error"> {
  load: CustomEvent<undefined>;
  /** `detail` is the error (fetch, parse, unknown name...). */
  error: CustomEvent<unknown>;
  complete: CustomEvent<undefined>;
  loop: CustomEvent<undefined>;
}

// Typed listeners for the events above (merged into the class).
export interface AniMateElement {
  addEventListener<K extends keyof AniMateElementEventMap>(
    type: K,
    listener: (this: AniMateElement, event: AniMateElementEventMap[K]) => unknown,
    options?: boolean | AddEventListenerOptions,
  ): void;
  addEventListener(
    type: string,
    listener: EventListenerOrEventListenerObject,
    options?: boolean | AddEventListenerOptions,
  ): void;
  removeEventListener<K extends keyof AniMateElementEventMap>(
    type: K,
    listener: (this: AniMateElement, event: AniMateElementEventMap[K]) => unknown,
    options?: boolean | EventListenerOptions,
  ): void;
  removeEventListener(
    type: string,
    listener: EventListenerOrEventListenerObject,
    options?: boolean | EventListenerOptions,
  ): void;
}

/**
 * `<ani-mate src="/button.anim">`: plays an AniMate file.
 *
 * Attributes (each mirrored as a property): `src`, `artboard`, `animation`,
 * `autoplay` (on unless `"false"`), `renderer`, `fit`, `alignment`,
 * `ignore-reduced-motion` (boolean).
 *
 * Events: `load`, `error` (`detail` is the error), `complete`, `loop`.
 */
export class AniMateElement extends Base {
  static observedAttributes = [
    "src",
    "artboard",
    "animation",
    "autoplay",
    "renderer",
    "fit",
    "alignment",
    "ignore-reduced-motion",
  ];

  readonly #shadow: ShadowRoot;
  /** Holds `:host { aspect-ratio }` from the loaded artboard. Rules on
   * `:host` lose to the page's CSS for the element, so author CSS wins. */
  readonly #aspect = new CSSStyleSheet();
  #instance: AniMate | null = null;
  #canvas: HTMLCanvasElement | null = null;
  /** Incremented by every load and teardown; a load that finishes with an
   * older value is stale and discarded. */
  #generation = 0;
  #loading = false;
  #reloadQueued = false;

  constructor() {
    super();
    this.#shadow = this.attachShadow({ mode: "open" });
    this.#shadow.adoptedStyleSheets = [styles(), this.#aspect];
  }

  /** The runtime instance, or `null` before it has loaded. */
  get instance(): AniMate | null {
    return this.#instance;
  }

  get src(): string | null {
    return this.getAttribute("src");
  }
  set src(value: string | null) {
    this.#reflect("src", value);
  }

  get artboard(): string | null {
    return this.getAttribute("artboard");
  }
  set artboard(value: string | null) {
    this.#reflect("artboard", value);
  }

  get animation(): string | null {
    return this.getAttribute("animation");
  }
  set animation(value: string | null) {
    this.#reflect("animation", value);
  }

  /** True unless the `autoplay` attribute is `"false"`. Read at load. */
  get autoplay(): boolean {
    return this.getAttribute("autoplay") !== "false";
  }
  set autoplay(value: boolean) {
    if (value) this.removeAttribute("autoplay");
    else this.setAttribute("autoplay", "false");
  }

  get renderer(): Renderer | null {
    return this.getAttribute("renderer") as Renderer | null;
  }
  set renderer(value: Renderer | null) {
    this.#reflect("renderer", value);
  }

  get fit(): Fit | null {
    return this.getAttribute("fit") as Fit | null;
  }
  set fit(value: Fit | null) {
    this.#reflect("fit", value);
  }

  get alignment(): Alignment | null {
    return this.getAttribute("alignment") as Alignment | null;
  }
  set alignment(value: Alignment | null) {
    this.#reflect("alignment", value);
  }

  get ignoreReducedMotion(): boolean {
    return this.hasAttribute("ignore-reduced-motion");
  }
  set ignoreReducedMotion(value: boolean) {
    this.toggleAttribute("ignore-reduced-motion", value);
  }

  connectedCallback(): void {
    // Still loaded or loading: the element was moved within one task.
    if (this.#instance || this.#loading) return;
    this.#queueReload();
  }

  disconnectedCallback(): void {
    // Destroy only if it stays disconnected, so moving the element (remove
    // and insert in one task) keeps it playing.
    queueMicrotask(() => {
      if (!this.isConnected) this.#teardown(false);
    });
  }

  attributeChangedCallback(name: string, old: string | null, value: string | null): void {
    if (old === value || !this.isConnected) return;
    const instance = this.#loading ? null : this.#instance;
    if (RELOAD.has(name) || (!instance && name !== "autoplay")) {
      this.#queueReload();
    } else if (name === "animation" && instance && value !== null) {
      this.#attempt(() => instance.play(value));
    } else if ((name === "fit" || name === "alignment") && instance) {
      this.#attempt(() => instance.setLayout(this.fit ?? "contain", this.alignment ?? "center"));
    }
    // `autoplay` only applies to the next load.
  }

  #reflect(name: string, value: string | null): void {
    if (value === null || value === undefined) this.removeAttribute(name);
    else this.setAttribute(name, String(value));
  }

  /** Several attribute changes in one task cause a single load. */
  #queueReload(): void {
    if (this.#reloadQueued) return;
    this.#reloadQueued = true;
    queueMicrotask(() => {
      this.#reloadQueued = false;
      if (this.isConnected) void this.#load();
    });
  }

  async #load(): Promise<void> {
    const generation = ++this.#generation;
    const src = this.src;
    if (!src) {
      this.#teardown(true);
      return;
    }
    // Load into a fresh canvas (a canvas keeps its first context type)
    // stacked above the current one, which stays visible until the new
    // first frame is drawn.
    const canvas = document.createElement("canvas");
    this.#shadow.append(canvas);
    this.#loading = true;
    try {
      const instance = await AniMate.load({
        src,
        canvas,
        artboard: this.artboard ?? undefined,
        animation: this.animation ?? undefined,
        autoplay: this.autoplay,
        renderer: this.renderer ?? undefined,
        fit: this.fit ?? undefined,
        alignment: this.alignment ?? undefined,
        ignoreReducedMotion: this.ignoreReducedMotion,
      });
      if (generation !== this.#generation) {
        instance.destroy();
        canvas.remove();
        return;
      }
      this.#loading = false;
      this.#destroyCurrent();
      this.#instance = instance;
      this.#canvas = canvas;
      const { width, height } = instance.artboardSize;
      this.#aspect.replaceSync(
        width > 0 && height > 0 ? `:host { aspect-ratio: ${width} / ${height}; }` : "",
      );
      // The aspect ratio may have just given the host its height.
      instance.resize();
      instance.on("complete", () => this.dispatchEvent(new CustomEvent("complete")));
      instance.on("loop", () => this.dispatchEvent(new CustomEvent("loop")));
      this.dispatchEvent(new CustomEvent("load"));
    } catch (error) {
      canvas.remove();
      if (generation !== this.#generation) return;
      this.#loading = false;
      this.#destroyCurrent();
      this.dispatchEvent(new CustomEvent("error", { detail: error }));
    }
  }

  /** Runs a call on the loaded instance, reporting failures as `error`. */
  #attempt(call: () => void): void {
    try {
      call();
    } catch (error) {
      this.dispatchEvent(new CustomEvent("error", { detail: error }));
    }
  }

  #destroyCurrent(): void {
    this.#instance?.destroy();
    this.#canvas?.remove();
    this.#instance = null;
    this.#canvas = null;
  }

  /** Destroys the instance and cancels any load in flight. */
  #teardown(clearAspect: boolean): void {
    this.#generation++;
    this.#loading = false;
    this.#destroyCurrent();
    if (clearAspect) this.#aspect.replaceSync("");
  }
}
