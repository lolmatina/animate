// Projects and persistence (design doc milestone 4): routes, autosave to
// IndexedDB across reloads, the projects list, saving and exporting files,
// and opening files. The File System Access API is removed so the download
// and <input type="file"> fallbacks run (pickers cannot be driven headless).
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, test, type Page } from "@playwright/test";

const EDITOR = "http://localhost:4175/";
const fixtures = join(import.meta.dirname, "../../../fixtures");

test.beforeEach(async ({ page }) => {
  await page.addInitScript(() => {
    const w = window as unknown as Record<string, unknown>;
    delete w.showOpenFilePicker;
    delete w.showSaveFilePicker;
  });
});

async function newProject(page: Page, fixture: string) {
  await page.goto(`${EDITOR}projects/new?fixture=${fixture}`);
  await expect(page).toHaveURL(/\/projects\/[0-9a-f-]{36}$/);
  await expect(page.locator("[data-testid=viewport] canvas:not([data-ruler])")).toBeVisible();
}

const inspectorX = (page: Page) => page.getByTestId("inspector").getByLabel("X", { exact: true });

test("/ goes to the projects; unknown routes go to /", async ({ page }) => {
  await page.goto(EDITOR);
  await expect(page).toHaveURL(`${EDITOR}projects`);
  await expect(page.getByRole("heading", { name: "Projects" })).toBeVisible();
  await expect(page.getByText("No projects yet")).toBeVisible();
  await page.goto(`${EDITOR}nowhere`);
  await expect(page).toHaveURL(`${EDITOR}projects`);
  await page.goto(`${EDITOR}projects/not-a-project`);
  await expect(page.getByRole("heading", { name: "Project not found" })).toBeVisible();
});

test("edits are autosaved and survive a reload", async ({ page }) => {
  await newProject(page, "shapes");
  const url = page.url();
  await page.getByRole("treeitem", { name: /Rectangle rect/ }).click();
  await inspectorX(page).fill("77");
  await inspectorX(page).press("Enter");
  // Saved 1 s after the last change.
  await expect(page.getByTestId("autosave")).toHaveAttribute("data-state", "pending");
  await expect(page.getByTestId("autosave")).toHaveAttribute("data-state", "saved");

  await page.reload();
  await expect(page).toHaveURL(url);
  await page.getByRole("treeitem", { name: /Rectangle rect/ }).click();
  await expect(inspectorX(page)).toHaveValue("77");
  // A fresh document: nothing to undo.
  await expect(page.getByRole("button", { name: "Undo" })).toBeDisabled();
});

test("leaving the editor saves at once; the list renames and deletes", async ({ page }) => {
  await newProject(page, "shapes");
  await page.getByRole("treeitem", { name: /Ellipse ellipse/ }).click();
  await inspectorX(page).fill("12");
  await inspectorX(page).press("Enter");
  // Rename from the toolbar.
  const name = page.getByLabel("Project name");
  await name.fill("My shapes");
  await name.press("Enter");
  await expect(page).toHaveTitle("My shapes · AniMate");

  // Straight to the list, before the 1 s autosave delay.
  await page.getByRole("button", { name: "AniMate" }).click();
  await page.getByRole("menuitem", { name: "All projects" }).click();
  const row = page.getByRole("link", { name: /My shapes/ });
  await expect(row).toBeVisible();
  await row.click();
  await page.getByRole("treeitem", { name: /Ellipse ellipse/ }).click();
  await expect(inspectorX(page)).toHaveValue("12");

  await page.goBack();
  await page.getByRole("button", { name: "Actions for My shapes" }).click();
  await page.getByRole("menuitem", { name: "Duplicate" }).click();
  await expect(page.getByRole("link", { name: /My shapes copy/ })).toBeVisible();
  await page.getByRole("button", { name: "Actions for My shapes copy" }).click();
  await page.getByRole("menuitem", { name: "Rename…" }).click();
  await page.getByRole("dialog").getByLabel("Project name").fill("Second");
  await page.getByRole("button", { name: "Rename" }).click();
  await page.getByRole("button", { name: "Actions for Second" }).click();
  await page.getByRole("menuitem", { name: "Delete…" }).click();
  await page.getByRole("button", { name: "Delete" }).click();
  await expect(page.getByRole("link")).toHaveCount(1);
  await expect(page.getByRole("link", { name: /My shapes/ })).toBeVisible();
});

test("export and save download files", async ({ page }) => {
  await newProject(page, "clip-basic");
  // Hide a layer: export leaves it out, the project file keeps it.
  const first = page.getByRole("treeitem").nth(1);
  await first.hover();
  await first.getByRole("button", { name: "Hide" }).click();

  const exported = page.waitForEvent("download");
  await page.keyboard.press("Control+e");
  const anim = await exported;
  expect(anim.suggestedFilename()).toBe("clip-basic.anim");
  const runtime = JSON.parse(readFileSync((await anim.path())!, "utf8"));
  expect(JSON.stringify(runtime)).not.toContain('"editor"');

  const saved = page.waitForEvent("download");
  await page.keyboard.press("Control+s");
  const project = await saved;
  expect(project.suggestedFilename()).toBe("clip-basic.animate");
  const text = readFileSync((await project.path())!, "utf8");
  expect(JSON.parse(text).artboards[0].nodes.length).toBeGreaterThan(
    runtime.artboards[0].nodes.length,
  );
  expect(text).toContain('"hidden": true');
  await expect(page.getByRole("status")).toHaveText("Project file downloaded");
});

test("opening files adds projects; newer versions are refused", async ({ page }) => {
  await page.goto(`${EDITOR}projects`);
  const open = async (name: string, contents: string) => {
    const chooser = page.waitForEvent("filechooser");
    await page.getByRole("button", { name: "Open file…" }).click();
    await (await chooser).setFiles({
      name,
      mimeType: "application/json",
      buffer: Buffer.from(contents),
    });
  };

  await open("future.animate", JSON.stringify({ version: 99, artboards: [] }));
  await expect(page.getByRole("alert")).toContainText("future.animate could not be opened");
  await expect(page.getByText("No projects yet")).toBeVisible();

  await open("paints.anim", readFileSync(join(fixtures, "paints.json"), "utf8"));
  await expect(page).toHaveURL(/\/projects\/[0-9a-f-]{36}$/);
  await expect(page.getByLabel("Project name")).toHaveValue("paints");
});
