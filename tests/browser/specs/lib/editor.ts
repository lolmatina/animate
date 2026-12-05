// Helpers shared by the editor specs (project `editor`, the editor app's
// fixtures build on port 4175): opening a fixture, calls into the engine's
// `EditorApp`, canvas and lane coordinates, pixels and image comparison,
// pointer drags.
import { expect, type Page } from "@playwright/test";
import { PNG } from "pngjs";

export const EDITOR = "http://localhost:4175/";

export type Rgb = [number, number, number];

/** Fill colors of the `shapes` fixture, and the canvas around artboards. */
export const RED: Rgb = [0xef, 0x44, 0x44];
export const GREEN: Rgb = [0x22, 0xc5, 0x5e];
export const GRAY: Rgb = [0xd9, 0xd9, 0xd9];
export const BACKGROUND: Rgb = [0xf5, 0xf5, 0xf4];

export interface View {
  x: number;
  y: number;
  zoom: number;
}

/** The editor canvas (the rulers are canvases too). */
export const canvas = (page: Page) =>
  page.locator("[data-testid=viewport] canvas:not([data-ruler])");

/**
 * How long the first step may take. A fresh browser context compiles the
 * wasm, creates a SwiftShader WebGL2 context, compiles shaders and
 * tessellates before the first frame; with parallel workers on a busy
 * machine that can run past `expect`'s 5 s. Later steps keep 5 s.
 */
const READY_TIMEOUT = 30_000;

/** Collects the page's errors (uncaught and `console.error`) from now on. */
export function collectErrors(page: Page): string[] {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
  return errors;
}

/**
 * Waits for a project's URL, then until the viewport has drawn its first
 * frame at a non-zero size (`data-ready`, set by `mountCanvas`).
 */
export async function waitProject(page: Page) {
  await expect(page).toHaveURL(/\/projects\/[0-9a-f-]{36}$/, { timeout: READY_TIMEOUT });
  await expect(page.locator("[data-testid=viewport][data-ready]")).toBeAttached({
    timeout: READY_TIMEOUT,
  });
}

/**
 * Opens a fixture as a new project and waits until it is ready. Returns the
 * page's errors, collected from before the page loads.
 */
export async function openProject(page: Page, fixture: string): Promise<string[]> {
  const errors = collectErrors(page);
  await page.goto(`${EDITOR}projects/new?fixture=${fixture}`);
  await waitProject(page);
  return errors;
}

/**
 * Removes the File System Access pickers before any page script runs, so
 * the download and `<input type="file">` fallbacks run (native pickers
 * cannot be driven headless). Call it before `goto`.
 */
export async function useFileFallbacks(page: Page) {
  await page.addInitScript(() => {
    const w = window as unknown as Record<string, unknown>;
    delete w.showOpenFilePicker;
    delete w.showSaveFilePicker;
  });
}

/** Calls a method of the engine's `EditorApp`; JSON results are parsed. */
export async function call<T>(page: Page, method: string, ...args: unknown[]): Promise<T> {
  const result = await page.evaluate(
    ([m, a]) => {
      type App = Record<string, (...x: unknown[]) => unknown>;
      const app = (window as unknown as { editor: { app: App } }).editor.app;
      return app[m as string]!(...(a as unknown[]));
    },
    [method, args] as const,
  );
  return (typeof result === "string" ? JSON.parse(result) : result) as T;
}

/** Runs commands as one transaction (the JSON boundary). */
export async function apply(page: Page, commands: unknown[]) {
  await call(page, "apply", JSON.stringify(commands));
}

/** The label of the step Undo would undo. */
export async function undoLabel(page: Page): Promise<string | null> {
  return (await call<{ undoLabel: string | null }>(page, "history")).undoLabel;
}

/**
 * Draws now (direct `EditorApp` calls ask for no frame), then waits two
 * animation frames so the canvas is on screen.
 */
export async function frames(page: Page) {
  await page.evaluate(() => {
    (window as unknown as { editor: { frame(): void } }).editor.frame();
    return new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
  });
}

/** Page coordinates of a canvas point (artboard space, from the view). */
export async function toPage(page: Page, x: number, y: number): Promise<[number, number]> {
  const view = await call<View>(page, "view");
  const box = (await canvas(page).boundingBox())!;
  return [box.x + (x - view.x) * view.zoom, box.y + (y - view.y) * view.zoom];
}

/**
 * Page coordinates on the timeline lanes of time `t` (0–1 of a fitted
 * animation: 12 px from each edge) and row `row` (the time ruler is 24 px,
 * rows 24 px; `-1` is the ruler).
 */
export async function lanePoint(page: Page, t: number, row: number): Promise<[number, number]> {
  const box = (await page.getByTestId("timeline-lanes").boundingBox())!;
  return [box.x + 12 + (box.width - 24) * t, box.y + 24 + 24 * row + 12];
}

/** The screen color at a page point, after 100 ms for the frame to show. */
export async function pixel(page: Page, [x, y]: [number, number]): Promise<Rgb> {
  await page.waitForTimeout(100);
  const png = PNG.sync.read(
    await page.screenshot({ clip: { x: Math.round(x), y: Math.round(y), width: 1, height: 1 } }),
  );
  return [png.data[0]!, png.data[1]!, png.data[2]!];
}

/** Each channel within 4/255. */
export function near(actual: Rgb, expected: Rgb) {
  expect(actual.every((v, i) => Math.abs(v - expected[i]!) <= 4), `${actual} ≈ ${expected}`).toBe(
    true,
  );
}

/** A pointer drag in two legs of four moves each. */
export async function drag(page: Page, from: [number, number], to: [number, number]) {
  await page.mouse.move(...from);
  await page.mouse.down();
  await page.mouse.move((from[0] + to[0]) / 2, (from[1] + to[1]) / 2, { steps: 4 });
  await page.mouse.move(...to, { steps: 4 });
  await page.mouse.up();
}

/** Largest channel difference between pixel `i` of `a` and pixel `j` of `b`. */
function channelDiff(a: PNG, i: number, b: PNG, j: number): number {
  let d = 0;
  for (let c = 0; c < 3; c++) d = Math.max(d, Math.abs(a.data[i * 4 + c]! - b.data[j * 4 + c]!));
  return d;
}

/** True when a neighbor of pixel (x, y) differs from it by more than 24/255. */
function isEdge(img: PNG, x: number, y: number): boolean {
  const i = y * img.width + x;
  for (let dy = -1; dy <= 1; dy++) {
    for (let dx = -1; dx <= 1; dx++) {
      const nx = Math.min(Math.max(x + dx, 0), img.width - 1);
      const ny = Math.min(Math.max(y + dy, 0), img.height - 1);
      if (channelDiff(img, i, img, ny * img.width + nx) > 24) return true;
    }
  }
  return false;
}

/**
 * Pixels whose largest channel difference exceeds 16/255, overall and away
 * from edges, inside an inset (the artboard frame is drawn on its border).
 * `edgeOnly` is the parity rule of design doc §6.3.
 */
export function compare(a: PNG, b: PNG, inset: number) {
  let over = 0;
  let overInside = 0;
  let sum = 0;
  let n = 0;
  const worst: [number, number, number][] = [];
  for (let y = inset; y < a.height - inset; y++) {
    for (let x = inset; x < a.width - inset; x++) {
      const i = y * a.width + x;
      const d = channelDiff(a, i, b, i);
      sum += d;
      n++;
      if (d > 16) {
        over++;
        if (!isEdge(a, x, y) && !isEdge(b, x, y)) {
          overInside++;
          if (worst.length < 8) worst.push([x, y, d]);
        }
      }
    }
  }
  const meanDiff = sum / n;
  return {
    percentOver16: +((100 * over) / n).toFixed(3),
    nonEdgePixelsOver16: overInside,
    meanDiff: +meanDiff.toFixed(3),
    worst,
    edgeOnly: overInside <= 4 && meanDiff <= 1,
  };
}
