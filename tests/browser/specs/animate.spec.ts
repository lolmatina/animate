// Milestone 6 Animate mode in the editor's fixtures build: a keyframe made
// by dragging in Animate mode, scrubbing and playing (pixels at two times),
// a key drag on the timeline with undo, the interpolation menu, and the
// Design-mode-only edits. Checked through the engine's JSON queries and
// pixels.
import { expect, test, type Page } from "@playwright/test";
import { PNG } from "pngjs";

const EDITOR = "http://localhost:4175/";

interface View {
  x: number;
  y: number;
  zoom: number;
}

interface Animate {
  on: boolean;
  animation: string | null;
  time: number;
  playing: boolean;
}

interface Row {
  node: string;
  prop: string | null;
}

const canvas = (page: Page) => page.locator("[data-testid=viewport] canvas:not([data-ruler])");
const lanes = (page: Page) => page.getByTestId("timeline-lanes");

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

/**
 * Page coordinates on the lanes of time `t` (the 1 s animation is fitted
 * between 12 px from each edge) and of row `row` (the time ruler is 24 px,
 * rows 24 px; `-1` is the ruler).
 */
async function lanePoint(page: Page, t: number, row: number): Promise<[number, number]> {
  const box = (await lanes(page).boundingBox())!;
  return [box.x + 12 + (box.width - 24) * t, box.y + 24 + 24 * row + 12];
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

/** The `x` keys of the rect: `[t, v]` pairs from the project file. */
async function rectKeys(page: Page): Promise<[number, number, string?][]> {
  const project = await call<{
    artboards: {
      animations: {
        tracks: { node: string; prop: string; keys: { t: number; v: number; ease?: unknown }[] }[];
      }[];
    }[];
  }>(page, "project");
  const track = project.artboards[0]!.animations[0]?.tracks.find(
    (t) => t.node === "rect" && t.prop === "x",
  );
  return (track?.keys ?? []).map((k) => {
    const out: [number, number, string?] = [k.t, k.v];
    if (k.ease !== undefined) out.push(JSON.stringify(k.ease));
    return out;
  });
}

const RED: [number, number, number] = [0xef, 0x44, 0x44];
const BACKGROUND: [number, number, number] = [0xf5, 0xf5, 0xf4];

/**
 * Opens the `shapes` fixture (rect 80 x 60 at (50, 60), ellipse at
 * (150, 60), path at (250, 60); no animation) and enters Animate mode,
 * which creates "Animation 1" (1 s, 60 fps, loop). Returns the page's
 * errors, collected from now on.
 */
async function openAnimate(page: Page): Promise<string[]> {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
  await page.goto(`${EDITOR}projects/new?fixture=shapes`);
  await expect(canvas(page)).toBeVisible();
  await expect(page.getByRole("treeitem", { name: /Shapes/ }).first()).toBeVisible();
  await page.getByRole("radio", { name: "Animate" }).click();
  await expect(page.getByTestId("timeline")).toBeVisible();
  await expect(page.getByTestId("animation-picker")).toHaveText(/Animation 1/);
  return errors;
}

/** Drags the rect right by 100 units at frame 30: keys x 50 â†’ 150. */
async function keyRect(page: Page) {
  await page.mouse.click(...(await lanePoint(page, 0.5, -1)));
  await expect(page.getByTestId("frame")).toHaveValue("30");
  await drag(page, await toPage(page, 50, 60), await toPage(page, 150, 60));
}

test("keyframe in Animate mode, scrub and play", async ({ page }) => {
  const errors = await openAnimate(page);
  await keyRect(page);
  expect(await rectKeys(page)).toEqual([
    [0, 50],
    [0.5, 150],
  ]);
  expect((await call<{ undoLabel: string }>(page, "history")).undoLabel).toBe("Move");
  // The track list shows the layer and its X track, with a key here.
  await expect(page.getByTestId("timeline-row")).toHaveCount(2);
  const timeline = page.getByTestId("timeline");
  await expect(timeline.getByRole("button", { name: "Remove X key" })).toBeVisible();
  // The inspector's X field shows the key too.
  await expect(
    page.getByTestId("inspector").getByRole("button", { name: "Remove X key" }),
  ).toBeVisible();

  // Frame 30: the rect is at x = 150 (top edge above the ellipse); frame 0:
  // back at x = 50.
  const moved = await toPage(page, 120, 33);
  const start = await toPage(page, 50, 60);
  near(await pixel(page, moved), RED);
  await page.mouse.click(...(await lanePoint(page, 0, -1)));
  await expect(page.getByTestId("frame")).toHaveValue("0");
  near(await pixel(page, moved), BACKGROUND);
  near(await pixel(page, start), RED);

  // Play, then pause: the playhead moved and the frame display followed.
  await page.keyboard.press("Shift+Space");
  await expect.poll(async () => (await call<Animate>(page, "animate_state")).playing).toBe(true);
  await page.waitForTimeout(300);
  await page.keyboard.press("Shift+Space");
  const paused = await call<Animate>(page, "animate_state");
  expect(paused.playing).toBe(false);
  expect(paused.time).toBeGreaterThan(0);
  const frame = Math.round(paused.time * 60);
  expect(Math.abs(paused.time * 60 - frame)).toBeLessThan(1e-3);
  await expect(page.getByTestId("frame")).toHaveValue(String(frame));
  expect(errors).toEqual([]);
});

test("key drag on the timeline, with undo", async ({ page }) => {
  const errors = await openAnimate(page);
  await keyRect(page);
  // Drag the X track's key at frame 30 to frame 15.
  await drag(page, await lanePoint(page, 0.5, 1), await lanePoint(page, 0.25, 1));
  expect(await rectKeys(page)).toEqual([
    [0, 50],
    [0.25, 150],
  ]);
  expect((await call<{ undoLabel: string }>(page, "history")).undoLabel).toBe("Move keys");
  // At frame 15 the rect is at x = 150 now (its right part is at 170);
  // after undo it is halfway, at x = 100 (spanning 60 to 140).
  await page.mouse.click(...(await lanePoint(page, 0.25, -1)));
  near(await pixel(page, await toPage(page, 170, 33)), RED);

  await page.keyboard.press("Control+z");
  expect(await rectKeys(page)).toEqual([
    [0, 50],
    [0.5, 150],
  ]);
  near(await pixel(page, await toPage(page, 170, 33)), BACKGROUND);
  expect(errors).toEqual([]);
});

test("interpolation menu, Design-only edits and leaving Animate mode", async ({ page }) => {
  const errors = await openAnimate(page);
  await keyRect(page);
  const rows = await call<Row[]>(page, "timeline_rows");
  expect(rows.map((r) => r.prop)).toEqual([null, "x"]);

  // Right-click the first key: Hold.
  await page.mouse.click(...(await lanePoint(page, 0, 1)), { button: "right" });
  await page.getByTestId("keys-menu").getByRole("menuitemcheckbox", { name: "Hold" }).click();
  expect(await rectKeys(page)).toEqual([[0, 50, '"hold"'], [0.5, 150]]);

  // Deleting a layer works in Animate mode too; undo brings it back.
  await page.mouse.click(...(await toPage(page, 250, 70)));
  await page.keyboard.press("Delete");
  await expect(page.getByRole("treeitem", { name: /Path path/ })).toHaveCount(0);
  await page.keyboard.press("Control+z");
  await expect(page.getByRole("treeitem", { name: /Path path/ })).toBeVisible();

  // Design mode: no timeline, base values (the rect at 50 at any time).
  await page.getByRole("radio", { name: "Design" }).click();
  await expect(page.getByTestId("timeline")).toHaveCount(0);
  near(await pixel(page, await toPage(page, 50, 60)), RED);
  expect((await call<Animate>(page, "animate_state")).on).toBe(false);
  expect(errors).toEqual([]);
});

test("Ctrl+C and Ctrl+V copy a layer with its track in Animate mode", async ({ page }) => {
  const errors = await openAnimate(page);
  await keyRect(page);
  // keyRect leaves the rect selected.
  await page.keyboard.press("Control+c");
  await expect(page.getByText("Copied 1 layer")).toBeVisible();
  await page.keyboard.press("Control+v");
  expect((await call<{ undoLabel: string }>(page, "history")).undoLabel).toBe("Paste");
  const project = await call<{
    artboards: { animations: { tracks: { node: string; prop: string }[] }[] }[];
  }>(page, "project");
  const xTracks = project.artboards[0]!.animations[0]!.tracks.filter((t) => t.prop === "x");
  expect(xTracks.map((t) => t.node)).toHaveLength(2);
  expect(errors).toEqual([]);
});

test("a clicked key selects its layer, so Ctrl+V pastes it back there", async ({ page }) => {
  const errors = await openAnimate(page);
  await keyRect(page);
  // Select the ellipse, then click the rect's first key.
  await page.mouse.click(...(await toPage(page, 150, 60)));
  await expect(page.getByTestId("inspector").getByRole("textbox", { name: "Layer name" })).toHaveAttribute(
    "placeholder",
    /Ellipse/,
  );
  await page.mouse.click(...(await lanePoint(page, 0, 1)));
  await expect(page.getByTestId("inspector").getByRole("textbox", { name: "Layer name" })).toHaveAttribute(
    "placeholder",
    /Rectangle/,
  );
  await page.keyboard.press("Control+c");
  await expect(page.getByText("Copied 1 key")).toBeVisible();
  await page.mouse.click(...(await lanePoint(page, 0.75, -1)));
  await page.keyboard.press("Control+v");
  expect(await rectKeys(page)).toEqual([
    [0, 50],
    [0.5, 150],
    [0.75, 50],
  ]);
  expect(errors).toEqual([]);
});

test("double-click on a key moves the playhead and shows it in the key panel", async ({ page }) => {
  const errors = await openAnimate(page);
  await keyRect(page);
  // The playhead is at frame 30; double-click the first key (frame 0).
  await page.mouse.dblclick(...(await lanePoint(page, 0, 1)));
  await expect(page.getByTestId("frame")).toHaveValue("0");
  const panel = page.getByTestId("key-panel");
  await expect(panel).toBeVisible();
  await expect(panel.getByText(/X$/)).toBeVisible();
  await expect(panel.getByLabel("Key frame")).toHaveValue("0");
  await expect(panel.getByLabel("Key value")).toHaveValue("50");

  // Edit the value: the rect moves at frame 0; then the frame.
  await panel.getByLabel("Key value").fill("100");
  await panel.getByLabel("Key value").press("Enter");
  expect(await rectKeys(page)).toEqual([
    [0, 100],
    [0.5, 150],
  ]);
  near(await pixel(page, await toPage(page, 100, 60)), RED);
  await panel.getByLabel("Key frame").fill("15");
  await panel.getByLabel("Key frame").press("Enter");
  expect(await rectKeys(page)).toEqual([
    [0.25, 100],
    [0.5, 150],
  ]);
  await page.keyboard.press("Control+z");
  expect(await rectKeys(page)).toEqual([
    [0, 100],
    [0.5, 150],
  ]);
  expect(errors).toEqual([]);
});

test("Canvas2D preview matches the canvas at the playhead", async ({ page }) => {
  const errors = await openAnimate(page);
  await keyRect(page);
  await page.getByRole("button", { name: "View" }).click();
  await page.getByRole("menuitemcheckbox", { name: "Canvas2D preview" }).click();
  const preview = page.getByTestId("preview").locator("canvas");
  await expect(preview).toBeVisible();
  // The 300 x 120 artboard fills the 240 x 96 preview: scale 0.8.
  const box = (await preview.boundingBox())!;
  const at = (x: number, y: number): [number, number] => [box.x + x * 0.8, box.y + y * 0.8];
  near(await pixel(page, at(120, 33)), RED);
  await page.mouse.click(...(await lanePoint(page, 0, -1)));
  near(await pixel(page, at(120, 33)), BACKGROUND);
  near(await pixel(page, at(50, 60)), RED);
  expect(errors).toEqual([]);
});
