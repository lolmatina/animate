// Milestone 5 drawing tools in the editor's fixtures build: draw a
// rectangle with undo and redo, a pen path with point editing, group / clip
// / release, and a guide from the ruler. Checked through the engine's JSON
// queries and pixels.
import { expect, test, type Page } from "@playwright/test";
import { PNG } from "pngjs";

const EDITOR = "http://localhost:4175/";

interface View {
  x: number;
  y: number;
  zoom: number;
}

const canvas = (page: Page) => page.locator("[data-testid=viewport] canvas:not([data-ruler])");

/** Calls a method of the engine's `EditorApp`; JSON results are parsed. */
async function call<T>(page: Page, method: string, ...args: unknown[]): Promise<T> {
  const text = await page.evaluate(
    ([m, a]) => {
      type App = Record<string, (...x: unknown[]) => string | undefined>;
      const app = (window as unknown as { editor: { app: App } }).editor.app;
      return app[m as string]!(...(a as unknown[]));
    },
    [method, args] as const,
  );
  return (typeof text === "string" ? JSON.parse(text) : undefined) as T;
}

/** Page coordinates of a canvas point (the artboard is at the origin). */
async function toPage(page: Page, x: number, y: number): Promise<[number, number]> {
  const view = await call<View>(page, "view");
  const box = (await canvas(page).boundingBox())!;
  return [box.x + (x - view.x) * view.zoom, box.y + (y - view.y) * view.zoom];
}

async function pixel(page: Page, [x, y]: [number, number]): Promise<[number, number, number]> {
  await page.waitForTimeout(100);
  const png = PNG.sync.read(
    await page.screenshot({ clip: { x: Math.round(x), y: Math.round(y), width: 1, height: 1 } }),
  );
  return [png.data[0]!, png.data[1]!, png.data[2]!];
}

function near(actual: [number, number, number], expected: [number, number, number]) {
  expect(actual.every((v, i) => Math.abs(v - expected[i]!) <= 4), `${actual} ≈ ${expected}`).toBe(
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

const RED: [number, number, number] = [0xef, 0x44, 0x44];
const GREEN: [number, number, number] = [0x22, 0xc5, 0x5e];
const GRAY: [number, number, number] = [0xd9, 0xd9, 0xd9];
const BACKGROUND: [number, number, number] = [0xf5, 0xf5, 0xf4];

async function artboardKey(page: Page): Promise<string> {
  return (await call<{ key: string }[]>(page, "artboards"))[0]!.key;
}

async function undoLabel(page: Page): Promise<string | null> {
  return (await call<{ undoLabel: string | null }>(page, "history")).undoLabel;
}

/**
 * Opens the `shapes` fixture (rect at (50, 60), ellipse at (150, 60), path
 * at (250, 60)) with the artboard made taller, so there is room to draw
 * below the shapes. Returns the page's errors, collected from now on.
 */
async function open(page: Page): Promise<string[]> {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
  await page.goto(`${EDITOR}projects/new?fixture=shapes`);
  await expect(canvas(page)).toBeVisible();
  await expect(page.getByRole("treeitem", { name: /Shapes/ }).first()).toBeVisible();
  const artboard = await artboardKey(page);
  await call(
    page,
    "apply",
    JSON.stringify([{ type: "setArtboard", artboard, patch: { height: 260 } }]),
  );
  await call(page, "zoom_to_fit");
  await page.evaluate(() =>
    (window as unknown as { editor: { invalidate(): void } }).editor.invalidate(),
  );
  return errors;
}

test("draw a rectangle, undo and redo", async ({ page }) => {
  const errors = await open(page);
  await page.getByRole("radio", { name: "Rectangle" }).click();
  await drag(page, await toPage(page, 20, 140), await toPage(page, 100, 200));
  const inspector = page.getByTestId("inspector");
  await expect(inspector.getByLabel("Width", { exact: true })).toHaveValue("80");
  await expect(inspector.getByLabel("Height", { exact: true })).toHaveValue("60");
  await expect(page.getByRole("treeitem", { name: /Rectangle n1/ })).toBeVisible();
  expect(await undoLabel(page)).toBe("Draw rectangle");
  const center = await toPage(page, 60, 170);
  near(await pixel(page, center), GRAY);

  await page.keyboard.press("Control+z");
  await expect(page.getByRole("treeitem", { name: /Rectangle n1/ })).toHaveCount(0);
  near(await pixel(page, center), BACKGROUND);
  await page.keyboard.press("Control+Shift+z");
  await expect(page.getByRole("treeitem", { name: /Rectangle n1/ })).toBeVisible();
  near(await pixel(page, center), GRAY);
  expect(errors).toEqual([]);
});

test("pen path: clicks, a curve, closing, and point editing", async ({ page }) => {
  const errors = await open(page);
  await page.keyboard.press("p");
  await page.mouse.click(...(await toPage(page, 20, 140)));
  await drag(page, await toPage(page, 120, 140), await toPage(page, 140, 160));
  await page.mouse.click(...(await toPage(page, 70, 230)));
  // Close on the first point.
  await page.mouse.click(...(await toPage(page, 20, 140)));
  expect(await undoLabel(page)).toBe("Close path");
  const selection = await call<{ nodes: string[] }>(page, "selection");
  expect(await call(page, "node", selection.nodes[0]!)).toMatchObject({
    type: "path",
    x: 20,
    y: 140,
  });

  // Escape leaves the pen; Enter edits the points; a click selects one.
  await page.keyboard.press("Escape");
  await page.keyboard.press("Enter");
  await page.mouse.click(...(await toPage(page, 120, 140)));
  const inspector = page.getByTestId("inspector");
  await expect(inspector.getByText("Point", { exact: true })).toBeVisible();
  await expect(inspector.getByRole("radio", { name: /Mirrored/ })).toHaveAttribute(
    "data-state",
    "on",
  );
  await expect(inspector.getByLabel(/^Point X/)).toHaveValue("100");
  // Undo goes back point by point.
  await page.keyboard.press("Escape");
  await page.keyboard.press("Control+z");
  expect(await undoLabel(page)).toBe("Add point");
  expect(errors).toEqual([]);
});

test("group, clip and release", async ({ page }) => {
  const errors = await open(page);
  const rect = await toPage(page, 50, 60);
  const ellipse = await toPage(page, 150, 60);
  near(await pixel(page, rect), RED);
  near(await pixel(page, ellipse), GREEN);

  // Select both and group them.
  await page.mouse.click(...rect);
  await page.keyboard.down("Shift");
  await page.mouse.click(...ellipse);
  await page.keyboard.up("Shift");
  await page.keyboard.press("Control+g");
  await expect(page.getByRole("treeitem", { name: /Group/ })).toBeVisible();
  expect(await call(page, "layers", await artboardKey(page))).toMatchObject([
    { type: "group", children: [{ id: "rect" }, { id: "ellipse" }] },
    { id: "path" },
  ]);
  near(await pixel(page, rect), RED);
  await page.keyboard.press("Control+z");
  await expect(page.getByRole("treeitem", { name: /Group/ })).toHaveCount(0);

  // The rect (bottom-most) clips the ellipse, which lies outside it: both
  // disappear (a clip shape is not painted).
  await page.keyboard.press("Control+Alt+KeyM");
  expect(await undoLabel(page)).toBe("Clip");
  near(await pixel(page, rect), BACKGROUND);
  near(await pixel(page, ellipse), BACKGROUND);

  // Release from the Object menu: both come back, the group stays.
  await page.getByRole("button", { name: "Object" }).click();
  await page.getByRole("menuitem", { name: /Release clip/ }).click();
  near(await pixel(page, rect), RED);
  near(await pixel(page, ellipse), GREEN);
  await expect(page.getByRole("treeitem", { name: /Group/ })).toBeVisible();
  expect(errors).toEqual([]);
});

test("right-click on the canvas opens the selection's menu", async ({ page }) => {
  const errors = await open(page);
  const ellipse = await toPage(page, 150, 60);
  await page.mouse.click(...ellipse, { button: "right" });
  expect((await call<{ nodes: string[] }>(page, "selection")).nodes).toHaveLength(1);
  await page.getByRole("menuitem", { name: /^Group/ }).click();
  await expect(page.getByRole("treeitem", { name: /Group/ })).toBeVisible();
  near(await pixel(page, ellipse), GREEN);
  // The pen tool shows no menu.
  await page.keyboard.press("p");
  await page.mouse.click(...ellipse, { button: "right" });
  await expect(page.getByRole("menu")).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("copy, paste and delete from the context menus; Alt-drag duplicates", async ({ page }) => {
  const errors = await open(page);
  const artboard = await artboardKey(page);
  const ids = async () =>
    (await call<{ id: string }[]>(page, "layers", artboard)).map((l) => l.id);
  expect(await ids()).toEqual(["rect", "ellipse", "path"]);

  // Copy the ellipse from the canvas menu, paste it from the layers
  // panel's menu on the path: it lands above the path.
  await page.mouse.click(...(await toPage(page, 150, 60)), { button: "right" });
  await page.getByTestId("selection-menu").getByRole("menuitem", { name: /^Copy/ }).click();
  await page.getByRole("treeitem", { name: /Path path/ }).click({ button: "right" });
  await page.getByTestId("selection-menu").getByRole("menuitem", { name: /^Paste/ }).click();
  expect(await undoLabel(page)).toBe("Paste");
  const pasted = await ids();
  expect(pasted).toHaveLength(4);
  expect(pasted.slice(0, 3)).toEqual(["rect", "ellipse", "path"]);
  const copy = pasted[3]!;

  // Delete the copy from its row's menu.
  await page.getByRole("treeitem", { name: new RegExp(` ${copy}$`) }).click({ button: "right" });
  await page.getByTestId("selection-menu").getByRole("menuitem", { name: /^Delete/ }).click();
  expect(await ids()).toEqual(["rect", "ellipse", "path"]);

  // Alt-drag the ellipse down: a copy moves, the original stays.
  const below = await toPage(page, 150, 180);
  near(await pixel(page, below), BACKGROUND);
  await page.keyboard.down("Alt");
  await drag(page, await toPage(page, 150, 60), below);
  await page.keyboard.up("Alt");
  expect(await undoLabel(page)).toBe("Duplicate");
  expect(await ids()).toHaveLength(4);
  near(await pixel(page, below), GREEN);
  near(await pixel(page, await toPage(page, 150, 60)), GREEN);
  await page.keyboard.press("Control+z");
  expect(await ids()).toEqual(["rect", "ellipse", "path"]);
  near(await pixel(page, below), BACKGROUND);
  expect(errors).toEqual([]);
});

test("a guide from the ruler", async ({ page }) => {
  const errors = await open(page);
  const box = (await canvas(page).boundingBox())!;
  await drag(page, [box.x + 300, box.y + 8], await toPage(page, 100, 120));
  expect(await undoLabel(page)).toBe("Add guide");
  const project = await call<{ artboards: { editor: { guides: unknown } }[] }>(page, "project");
  expect(project.artboards[0]!.editor.guides).toEqual([{ axis: "y", position: 120 }]);
  expect(errors).toEqual([]);
});
