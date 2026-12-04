// Milestone 8, SVG import in the editor's fixtures build: fixtures imported
// through Import SVG… compared per pixel with Chrome's own rendering of the
// same files (edge-tolerant, the parity rule of design doc §6.3); the
// dialog and the report; paste of SVG text versus the editor's own copy;
// drops on an artboard and on empty canvas; undo.
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { expect, test, type Page } from "@playwright/test";
import { PNG } from "pngjs";

const EDITOR = "http://localhost:4175/";
const SVG_DIR = join(import.meta.dirname, "../../../fixtures/svg");

interface View {
  x: number;
  y: number;
  zoom: number;
}

interface Artboard {
  key: string;
  name: string;
  width: number;
  height: number;
  x: number;
  y: number;
  active: boolean;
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

async function apply(page: Page, commands: unknown[]) {
  await call(page, "apply", JSON.stringify(commands));
}

async function undoLabel(page: Page): Promise<string | null> {
  return (await call<{ undoLabel: string | null }>(page, "history")).undoLabel;
}

async function artboards(page: Page): Promise<Artboard[]> {
  return call<Artboard[]>(page, "artboards");
}

/** Opens the `shapes` fixture. Returns the page's errors, collected from now on. */
async function open(page: Page): Promise<string[]> {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
  await page.goto(`${EDITOR}projects/new?fixture=shapes`);
  await expect(canvas(page)).toBeVisible();
  await expect(page.getByRole("treeitem", { name: /Shapes/ }).first()).toBeVisible();
  return errors;
}

/** Import SVG… from the menu (the file input fallback), into a target. */
async function importFile(page: Page, file: string, target: "artboard" | "new") {
  const chooser = page.waitForEvent("filechooser");
  await page.getByRole("button", { name: "AniMate" }).click();
  await page.getByRole("menuitem", { name: "Import SVG…" }).click();
  await (await chooser).setFiles(join(SVG_DIR, file));
  const dialog = page.getByRole("dialog");
  await expect(dialog).toBeVisible();
  await dialog
    .getByRole("radio", { name: target === "new" ? /As a new artboard/ : /^Into / })
    .check();
  await dialog.getByRole("button", { name: "Import" }).click();
  await expect(dialog).toBeHidden();
  await expect(page.locator("[data-slot=dialog-overlay]")).toHaveCount(0);
}

/**
 * Draws now (direct `EditorApp` calls ask for no frame), then waits two
 * animation frames so the canvas is on screen.
 */
async function frames(page: Page) {
  await page.evaluate(() => {
    (window as unknown as { editor: { frame(): void } }).editor.frame();
    return new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
  });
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
 */
function compare(a: PNG, b: PNG, inset: number) {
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

test.beforeEach(async ({ page }) => {
  // The file input fallback runs; native pickers cannot be driven headless.
  await page.addInitScript(() => {
    const w = window as unknown as Record<string, unknown>;
    delete w.showOpenFilePicker;
    delete w.showSaveFilePicker;
  });
});

// The fixtures that import exactly (no report items).
for (const name of ["shapes", "transforms", "paints-exact", "clips"]) {
  test(`${name}.svg matches Chrome's rendering`, async ({ page }, info) => {
    const errors = await open(page);
    await importFile(page, `${name}.svg`, "new");
    const board = (await artboards(page)).find((a) => a.active)!;
    expect(board.name).toBe(name);
    // White behind both renderings; no selection, hover, rulers; zoom 1
    // with the artboard on whole pixels.
    await apply(page, [
      { type: "setArtboard", artboard: board.key, patch: { background: "#FFFFFF" } },
      { type: "select", nodes: [] },
    ]);
    await page.evaluate(() =>
      (window as unknown as { editor: { setRulers(s: boolean): void } }).editor.setRulers(false),
    );
    await call(page, "set_zoom", 1);
    let view = await call<View>(page, "view");
    const sx = board.x - view.x;
    const sy = board.y - view.y;
    await call(page, "wheel", sx - Math.round(sx), sy - Math.round(sy), false, 0, 0);
    view = await call<View>(page, "view");
    await page.mouse.move(0, 0);
    await frames(page);
    const box = (await canvas(page).boundingBox())!;
    const clip = {
      x: Math.round(box.x + board.x - view.x),
      y: Math.round(box.y + board.y - view.y),
      width: board.width,
      height: board.height,
    };
    const editorPng = PNG.sync.read(await page.screenshot({ clip }));

    const svg = readFileSync(join(SVG_DIR, `${name}.svg`));
    const chrome = await page.context().newPage();
    await chrome.setViewportSize({ width: 600, height: 600 });
    await chrome.setContent(
      `<body style="margin:0;background:#fff"><img src="data:image/svg+xml;base64,${svg.toString("base64")}"></body>`,
    );
    await chrome.waitForFunction(() => document.images[0]?.complete);
    const chromePng = PNG.sync.read(
      await chrome.screenshot({ clip: { x: 0, y: 0, width: board.width, height: board.height } }),
    );
    await info.attach(`${name}-editor.png`, { body: PNG.sync.write(editorPng), contentType: "image/png" });
    await info.attach(`${name}-chrome.png`, { body: PNG.sync.write(chromePng), contentType: "image/png" });
    // Local debugging: SVG_DEBUG_DIR=<folder> writes both images there.
    const debugDir = process.env.SVG_DEBUG_DIR;
    if (debugDir) {
      writeFileSync(join(debugDir, `${name}-editor.png`), PNG.sync.write(editorPng));
      writeFileSync(join(debugDir, `${name}-chrome.png`), PNG.sync.write(chromePng));
    }

    const result = compare(editorPng, chromePng, 2);
    console.log(name, JSON.stringify(result));
    expect(result.edgeOnly, JSON.stringify(result)).toBe(true);
    expect(errors).toEqual([]);
  });
}

test("the dialog shows the report; Details shows it again; undo removes the import", async ({
  page,
}) => {
  const errors = await open(page);
  const before = await call<{ artboards: unknown }>(page, "project");
  const chooser = page.waitForEvent("filechooser");
  await page.keyboard.press("Control+Shift+K");
  await (await chooser).setFiles(join(SVG_DIR, "unsupported.svg"));
  const dialog = page.getByRole("dialog");
  await expect(dialog.getByRole("heading", { name: "Import unsupported.svg" })).toBeVisible();
  await expect(dialog).toContainText("200 × 120 px · 5 layers");
  await expect(dialog.locator("[data-kind=text]")).toContainText(
    "2 text elements left out: text isn't supported yet.",
  );
  await expect(dialog.locator("[data-kind=text]")).toContainText("#title, #caption");
  await expect(dialog.locator("[data-kind=filter]")).toBeVisible();
  await expect(dialog.locator("[data-kind=pattern]")).toBeVisible();
  await dialog.getByRole("radio", { name: /^Into / }).check();
  await dialog.getByRole("button", { name: "Import" }).click();
  await expect(dialog).toBeHidden();

  await expect(page.getByRole("status")).toHaveText(
    "Imported unsupported.svg; some of it was left out or approximated",
  );
  expect(await undoLabel(page)).toBe("Import SVG");
  const layers = page.getByRole("treeitem", { name: /unsupported/ });
  await expect(layers).toBeVisible();
  await page.getByRole("button", { name: "Details" }).click();
  const report = page.getByRole("dialog");
  await expect(report.getByRole("heading", { name: "Imported unsupported.svg" })).toBeVisible();
  await expect(report.locator("[data-kind=image]")).toContainText("1 image left out");
  await report.getByRole("button", { name: "Close" }).first().click();

  await page.mouse.click(5, 300); // focus the page, not a field
  await page.keyboard.press("Control+z");
  await expect(layers).toHaveCount(0);
  // The drawing is back as it was (the active artboard, saved editor state,
  // is not undoable).
  expect((await call<{ artboards: unknown }>(page, "project")).artboards).toEqual(before.artboards);
  expect(errors).toEqual([]);
});

const PASTED = `<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"><rect id="pill" width="40" height="20" rx="10" fill="#22c55e"/></svg>`;

/** Dispatches a clipboard event carrying `data`; returns what a copy wrote. */
async function clipboard(page: Page, type: "copy" | "paste", data: Record<string, string>) {
  return page.evaluate(
    ([type, data]) => {
      const dt = new DataTransfer();
      for (const [k, v] of Object.entries(data)) dt.setData(k, v);
      document.body.dispatchEvent(new ClipboardEvent(type, { clipboardData: dt, bubbles: true }));
      return Object.fromEntries(dt.types.map((t) => [t, dt.getData(t)]));
    },
    [type, data] as const,
  );
}

test("paste imports SVG text, unless the editor's own copy is newer", async ({ page }) => {
  const errors = await open(page);
  // SVG text copied elsewhere: Paste SVG into the active artboard.
  await clipboard(page, "paste", { "text/plain": PASTED });
  expect(await undoLabel(page)).toBe("Paste SVG");
  await expect(page.getByRole("status")).toHaveText("Pasted SVG");
  const selected = (await call<{ nodes: string[] }>(page, "selection")).nodes;
  expect(selected).toHaveLength(1);
  expect((await call<{ name: string }>(page, "node", selected[0])).name).toBe("Pasted SVG");

  // Copying layers here marks the clipboard; pasting that marker pastes the
  // layers, even with SVG text next to it.
  const written = await clipboard(page, "copy", {});
  expect(Object.keys(written)).toEqual(["application/x-animate"]);
  await clipboard(page, "paste", { ...written, "text/plain": PASTED });
  expect(await undoLabel(page)).toBe("Paste");

  // A marker from an older copy loses to the SVG text.
  await clipboard(page, "copy", {});
  await clipboard(page, "paste", { "application/x-animate": "older", "text/plain": PASTED });
  expect(await undoLabel(page)).toBe("Paste SVG");
  expect(errors).toEqual([]);
});

test("dropping SVG files imports into the artboard under the pointer, or a new one", async ({
  page,
}) => {
  const errors = await open(page);
  const [board] = await artboards(page);
  const view = await call<View>(page, "view");
  const container = page.locator("[data-testid=viewport]");
  const box = (await container.boundingBox())!;
  const drop = async (x: number, y: number, name: string, text: string) => {
    const dt = await page.evaluateHandle(
      ([name, text]) => {
        const dt = new DataTransfer();
        dt.items.add(new File([text], name, { type: name.endsWith(".svg") ? "image/svg+xml" : "text/plain" }));
        return dt;
      },
      [name, text] as const,
    );
    await container.dispatchEvent("dragover", { dataTransfer: dt, clientX: x, clientY: y });
    await container.dispatchEvent("drop", { dataTransfer: dt, clientX: x, clientY: y });
  };
  // Onto the artboard: centered on the drop point (artboard space).
  const at = [board!.x + 100, board!.y + 50];
  await drop(box.x + (at[0]! - view.x) * view.zoom, box.y + (at[1]! - view.y) * view.zoom, "pill.svg", PASTED);
  await expect.poll(() => undoLabel(page)).toBe("Import SVG");
  const node = (await call<{ nodes: string[] }>(page, "selection")).nodes[0]!;
  const info = await call<{ name: string; x: number; y: number }>(page, "node", node);
  expect(info.name).toBe("pill");
  // Event coordinates are whole pixels: within one screen pixel.
  expect(Math.abs(info.x - 80)).toBeLessThanOrEqual(1 / view.zoom + 1e-3);
  expect(Math.abs(info.y - 40)).toBeLessThanOrEqual(1 / view.zoom + 1e-3);
  expect(await artboards(page)).toHaveLength(1);

  // Onto empty canvas: a new artboard with its corner at the point.
  const empty = [board!.x + board!.width + 200, board!.y];
  await drop(box.x + (empty[0]! - view.x) * view.zoom, box.y + (empty[1]! - view.y) * view.zoom, "pill.svg", PASTED);
  await expect.poll(async () => (await artboards(page)).length).toBe(2);
  const added = (await artboards(page))[1]!;
  expect([added.name, added.width, added.height]).toEqual(["pill", 40, 20]);
  expect(Math.abs(added.x - empty[0]!)).toBeLessThanOrEqual(1 / view.zoom + 1e-3);

  // Other files are refused with a message.
  await drop(box.x + 10, box.y + 10, "notes.txt", "hello");
  await expect(page.getByRole("status")).toHaveText("Only SVG files can be dropped here");
  expect(errors).toEqual([]);
});
