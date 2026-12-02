// Milestone 7 curve editor in the editor's fixtures build: the Curves
// panel above the timeline, an ease handle drag changing the artwork at a
// mid time (with undo), a key value drag in the graph, and the
// interpolation panel's presets and numbers. Checked through the engine's
// JSON queries and pixels.
import { expect, test, type Page } from "@playwright/test";
import { PNG } from "pngjs";

const EDITOR = "http://localhost:4175/";

// Room for the canvas above the Curves panel and the timeline.
test.use({ viewport: { width: 1200, height: 900 } });

interface View {
  x: number;
  y: number;
  zoom: number;
}

const canvas = (page: Page) => page.locator("[data-testid=viewport] canvas:not([data-ruler])");
const lanes = (page: Page) => page.getByTestId("timeline-lanes");
const curves = (page: Page) => page.getByTestId("curves-canvas");

/** Calls a method of the engine's `EditorApp`; JSON results are parsed. */
async function call<T>(page: Page, method: string, ...args: unknown[]): Promise<T> {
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

/** Page coordinates of a canvas point (the artboard is at the origin). */
async function toPage(page: Page, x: number, y: number): Promise<[number, number]> {
  const view = await call<View>(page, "view");
  const box = (await canvas(page).boundingBox())!;
  return [box.x + (x - view.x) * view.zoom, box.y + (y - view.y) * view.zoom];
}

/** Lanes point of time `t` on row `row` (`-1`: the time ruler). */
async function lanePoint(page: Page, t: number, row: number): Promise<[number, number]> {
  const box = (await lanes(page).boundingBox())!;
  return [box.x + 12 + (box.width - 24) * t, box.y + 24 + 24 * row + 12];
}

/**
 * Curves point of time `t` and value `v` for the rect's X track keyed 50 →
 * 150: fitted with 16 px above 150 and below 50, under the 24 px ruler.
 */
async function curvePoint(page: Page, t: number, v: number): Promise<[number, number]> {
  const box = (await curves(page).boundingBox())!;
  const ppv = (box.height - 24 - 32) / 100;
  return [box.x + 12 + (box.width - 24) * t, box.y + 40 + (150 - v) * ppv];
}

async function pixel(page: Page, [x, y]: [number, number]): Promise<[number, number, number]> {
  await page.waitForTimeout(100);
  const png = PNG.sync.read(
    await page.screenshot({ clip: { x: Math.round(x), y: Math.round(y), width: 1, height: 1 } }),
  );
  return [png.data[0]!, png.data[1]!, png.data[2]!];
}

function near(actual: [number, number, number], expected: [number, number, number]) {
  expect(actual.every((v, i) => Math.abs(v - expected[i]!) <= 4), `${actual} ~ ${expected}`).toBe(
    true,
  );
}

async function drag(page: Page, from: [number, number], to: [number, number]) {
  await page.mouse.move(...from);
  await page.mouse.down();
  await page.mouse.move((from[0] + to[0]) / 2, (from[1] + to[1]) / 2, { steps: 4 });
  await page.mouse.move(...to, { steps: 4 });
  await page.mouse.up();
}

type Ease = "hold" | "linear" | [number, number, number, number];

/** The rect's `x` keys: `[t, v, ease?]` from the project file. */
async function rectKeys(page: Page): Promise<[number, number, Ease?][]> {
  const project = await call<{
    artboards: {
      animations: {
        tracks: { node: string; prop: string; keys: { t: number; v: number; ease?: Ease }[] }[];
      }[];
    }[];
  }>(page, "project");
  const track = project.artboards[0]!.animations[0]?.tracks.find(
    (t) => t.node === "rect" && t.prop === "x",
  );
  return (track?.keys ?? []).map((k) => {
    const out: [number, number, Ease?] = [k.t, k.v];
    if (k.ease !== undefined) out.push(k.ease);
    return out;
  });
}

function closeEase(actual: Ease | undefined, expected: [number, number, number, number]) {
  expect(Array.isArray(actual), `${JSON.stringify(actual)} is cubic`).toBe(true);
  const a = actual as number[];
  expect(a.every((v, i) => Math.abs(v - expected[i]!) < 0.02), `${a} ~ ${expected}`).toBe(true);
}

const RED: [number, number, number] = [0xef, 0x44, 0x44];
const BACKGROUND: [number, number, number] = [0xf5, 0xf5, 0xf4];

/**
 * Opens the `shapes` fixture in Animate mode, keys the rect's x from 50 (at
 * 0 s) to 150 (at 0.5 s, linear), shows the Curves panel and moves the
 * playhead to frame 15 (0.25 s), where the linear rect spans x 60–140.
 */
async function openCurves(page: Page): Promise<string[]> {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
  await page.goto(`${EDITOR}projects/new?fixture=shapes`);
  await expect(canvas(page)).toBeVisible();
  await page.getByRole("radio", { name: "Animate" }).click();
  await expect(page.getByTestId("timeline")).toBeVisible();
  await page.mouse.click(...(await lanePoint(page, 0.5, -1)));
  await drag(page, await toPage(page, 50, 60), await toPage(page, 150, 60));
  expect(await rectKeys(page)).toEqual([
    [0, 50],
    [0.5, 150],
  ]);
  await page.getByRole("button", { name: "Curves panel" }).click();
  await expect(curves(page)).toBeVisible();
  // The canvas got shorter: frame the artboard in what is left.
  await page.evaluate(() =>
    (window as unknown as { editor: { run: (f: (a: { zoom_to_fit(): void }) => void) => void } })
      .editor.run((a) => a.zoom_to_fit()),
  );
  await page.mouse.click(...(await lanePoint(page, 0.25, -1)));
  await expect(page.getByTestId("frame")).toHaveValue("15");
  return errors;
}

test("the Curves panel sits above the timeline with aligned time", async ({ page }) => {
  const errors = await openCurves(page);
  const c = (await curves(page).boundingBox())!;
  const l = (await lanes(page).boundingBox())!;
  expect(c.y + c.height).toBeLessThanOrEqual(l.y);
  expect(Math.abs(c.x - l.x)).toBeLessThan(1);
  expect(Math.abs(c.width - l.width)).toBeLessThan(1);
  // The legend lists the shown curve; picking the X row in the track list
  // marks it.
  await expect(page.getByTestId("curve-legend")).toHaveText(/X/);
  await page.getByTestId("timeline-row").filter({ hasText: "X" }).click();
  await expect(page.locator("[data-track-selected]")).toHaveCount(1);
  expect(errors).toEqual([]);
});

test("curve handle drag changes the animation at a mid time, with undo", async ({ page }) => {
  const errors = await openCurves(page);
  const probe = await toPage(page, 155, 33);
  near(await pixel(page, probe), BACKGROUND);

  // Select the first key, then drag its handle (on the line at a third,
  // as the segment is linear) up to the end value early in the segment.
  await page.mouse.click(...(await curvePoint(page, 0, 50)));
  expect(await call<string[]>(page, "selected_keys")).toHaveLength(1);
  await drag(page, await curvePoint(page, 0.5 / 3, 50 + 100 / 3), await curvePoint(page, 0.05, 150));
  const keys = await rectKeys(page);
  closeEase(keys[0]![2], [0.1, 1, 2 / 3, 2 / 3]);
  expect((await call<{ undoLabel: string }>(page, "history")).undoLabel).toBe("Edit curve");
  // At frame 15 the eased rect is at x ≈ 128 (spanning 88–168); the probe is\n  // on its top edge, above the ellipse.
  near(await pixel(page, probe), RED);

  await page.keyboard.press("Control+z");
  expect(await rectKeys(page)).toEqual([
    [0, 50],
    [0.5, 150],
  ]);
  near(await pixel(page, probe), BACKGROUND);
  expect(errors).toEqual([]);
});

test("key value drag in the graph", async ({ page }) => {
  const errors = await openCurves(page);
  // The key at 0.5 s from 150 down to 100 (Shift keeps the value axis).
  await page.keyboard.down("Shift");
  await drag(page, await curvePoint(page, 0.5, 150), await curvePoint(page, 0.49, 100));
  await page.keyboard.up("Shift");
  const keys = await rectKeys(page);
  expect(keys.map((k) => k[0])).toEqual([0, 0.5]);
  expect(Math.abs(keys[1]![1] - 100)).toBeLessThan(1.5);
  expect((await call<{ undoLabel: string }>(page, "history")).undoLabel).toBe("Move keys");
  expect(errors).toEqual([]);
});

test("interpolation panel: presets and numbers", async ({ page }) => {
  const errors = await openCurves(page);
  // Select the first key on the lanes (row 1 is the X track).
  await page.mouse.click(...(await lanePoint(page, 0, 1)));
  const panel = page.getByTestId("interpolation");
  await expect(panel).toBeVisible();
  await expect(page.getByTestId("ease-preset")).toHaveText(/Linear/);

  // Back out overshoots: at frame 15 the rect is right of 150.
  await page.getByTestId("ease-preset").click();
  await page.getByRole("menuitemcheckbox", { name: "Back out" }).click();
  closeEase((await rectKeys(page))[0]![2], [0.34, 1.56, 0.64, 1]);
  expect((await call<{ undoLabel: string }>(page, "history")).undoLabel).toBe(
    "Change interpolation",
  );
  await expect(page.getByTestId("ease-preset")).toHaveText(/Back out/);
  near(await pixel(page, await toPage(page, 190, 33)), RED);

  // A family from "More".
  await page.getByTestId("ease-preset").click();
  await page.getByRole("menuitem", { name: "Sine" }).hover();
  await page.getByRole("menuitemcheckbox", { name: "Sine in-out" }).click();
  closeEase((await rectKeys(page))[0]![2], [0.37, 0, 0.63, 1]);

  // A typed number: X1 = 0.8.
  const x1 = panel.getByRole("textbox", { name: "Handle 1 time" });
  await x1.fill("0.8");
  await x1.press("Enter");
  closeEase((await rectKeys(page))[0]![2], [0.8, 0, 0.63, 1]);
  await expect(page.getByTestId("ease-preset")).toHaveText(/Custom/);

  // The preview's handle drags as one step.
  const handle = (await page.getByTestId("curve-handle-2").boundingBox())!;
  await drag(page, [handle.x + 4, handle.y + 4], [handle.x - 20, handle.y + 30]);
  const ease = (await rectKeys(page))[0]![2] as number[];
  expect(ease[2]).toBeLessThan(0.6);
  expect(ease[3]).toBeLessThan(1);
  expect((await call<{ undoLabel: string }>(page, "history")).undoLabel).toBe("Edit curve");
  expect(errors).toEqual([]);
});
