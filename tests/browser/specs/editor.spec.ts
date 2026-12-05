// Editor smoke test (design doc §8.2, milestone 3): the editor's fixtures
// build (`vite build --mode fixtures`) opens a fixture; clicking selects and
// the inspector shows it, dragging moves it, undo restores it, and an
// inspector edit redraws the canvas.
import { expect, test } from "@playwright/test";

import { BACKGROUND, drag, near, openProject, pixel, RED, toPage } from "./lib/editor";

test("select, move, undo and edit in the inspector", async ({ page }) => {
  const errors = await openProject(page, "shapes");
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
  await drag(page, center, after);
  await expect(inspector.getByLabel("X", { exact: true })).toHaveValue("90");
  // The left part of the old position is background now.
  const vacated = await toPage(page, 20, 60);
  near(await pixel(page, vacated), BACKGROUND);
  near(await pixel(page, after), RED);

  // Undo restores it.
  await page.keyboard.press("Control+z");
  await expect(inspector.getByLabel("X", { exact: true })).toHaveValue("50");
  near(await pixel(page, vacated), RED);

  // An inspector edit redraws: a blue fill.
  const hex = inspector.getByLabel("Hex color").first();
  await hex.fill("#2563EB");
  await hex.press("Enter");
  await expect(hex).toHaveValue("#2563EB");
  near(await pixel(page, center), [0x25, 0x63, 0xeb]);
  await expect(page.getByRole("button", { name: "Undo" })).toBeEnabled();

  expect(errors).toEqual([]);
});
