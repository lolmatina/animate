// Editor smoke test (design doc §8.2, milestone 3): the editor's fixtures
// build (`vite build --mode fixtures`) opens a fixture; clicking selects and
// the inspector shows it, dragging moves it, undo restores it, and an
// inspector edit redraws the canvas.
import { expect, test, type Page } from "@playwright/test";
import { PNG } from "pngjs";

const EDITOR = "http://localhost:4175/";

interface View {
  x: number;
  y: number;
  zoom: number;
}

const canvas = (page: Page) => page.locator("[data-testid=viewport] canvas:not([data-ruler])");

/** Page coordinates of a canvas point (artboard at the origin). */
async function toPage(page: Page, x: number, y: number): Promise<[number, number]> {
  const view = (await page.evaluate(() =>
    JSON.parse((window as unknown as { editor: { app: { view(): string } } }).editor.app.view()),
  )) as View;
  const box = (await canvas(page).boundingBox())!;
  return [box.x + (x - view.x) * view.zoom, box.y + (y - view.y) * view.zoom];
}

/** The screen color at a page point. */
async function pixel(page: Page, [x, y]: [number, number]): Promise<[number, number, number]> {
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

const RED: [number, number, number] = [0xef, 0x44, 0x44];
const BACKGROUND: [number, number, number] = [0xf5, 0xf5, 0xf4];

test("select, move, undo and edit in the inspector", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.on("console", (m) => m.type() === "error" && errors.push(m.text()));

  await page.goto(`${EDITOR}projects/new?fixture=shapes`);
  await expect(canvas(page)).toBeVisible();
  await expect(page.getByRole("treeitem", { name: /Shapes/ }).first()).toBeVisible();

  // The red rect (80 x 60) is centered at (50, 60).
  const center = await toPage(page, 50, 60);
  const after = await toPage(page, 90, 60);
  near(await pixel(page, center), RED);

  // Click selects it; the inspector shows it.
  await page.mouse.click(...center);
  const inspector = page.getByTestId("inspector");
  await expect(inspector.getByLabel("Layer name")).toHaveAttribute("placeholder", "Rectangle rect");
  await expect(inspector.getByLabel("X", { exact: true })).toHaveValue("50");

  // Drag it 40 units right.
  await page.mouse.move(...center);
  await page.mouse.down();
  await page.mouse.move((center[0] + after[0]) / 2, center[1], { steps: 4 });
  await page.mouse.move(...after, { steps: 4 });
  await page.mouse.up();
  await expect(inspector.getByLabel("X", { exact: true })).toHaveValue("90");
  // The left part of the old position is background now.
  const vacated = await toPage(page, 20, 60);
  await page.waitForTimeout(100);
  near(await pixel(page, vacated), BACKGROUND);
  near(await pixel(page, after), RED);

  // Undo restores it.
  await page.keyboard.press("Control+z");
  await expect(inspector.getByLabel("X", { exact: true })).toHaveValue("50");
  await page.waitForTimeout(100);
  near(await pixel(page, vacated), RED);

  // An inspector edit redraws: a blue fill.
  const hex = inspector.getByLabel("Hex color").first();
  await hex.fill("#2563EB");
  await hex.press("Enter");
  await expect(hex).toHaveValue("#2563EB");
  await page.waitForTimeout(100);
  near(await pixel(page, center), [0x25, 0x63, 0xeb]);
  await expect(page.getByRole("button", { name: "Undo" })).toBeEnabled();

  expect(errors).toEqual([]);
});
