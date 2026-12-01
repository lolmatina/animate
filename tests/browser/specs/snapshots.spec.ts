// Pixel snapshots: every fixture animation at its start, middle and end,
// with both backends, against per-OS baselines. Plus a parity check: the
// two backends may differ only at anti-aliased edges.
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, test, type Page } from "@playwright/test";
import { PNG } from "pngjs";

interface Case {
  fixture: string;
  animation?: string;
  time: number;
  renderer: "canvas2d" | "webgl2";
}
interface SnapshotWindow {
  render(c: Case): Promise<void>;
}

const fixturesDir = join(import.meta.dirname, "../../../fixtures");
const fixtures = readdirSync(fixturesDir)
  .filter((f) => f.endsWith(".json"))
  .map((file) => {
    const doc = JSON.parse(readFileSync(join(fixturesDir, file), "utf8"));
    const animations: { name: string; duration: number }[] = doc.artboards[0].animations ?? [];
    // Start, middle and end of every animation; a file without
    // animations is shown as is.
    const frames = animations.length
      ? animations.flatMap((a) =>
          (a.duration > 0 ? [0, a.duration / 2, a.duration] : [0]).map((time) => ({
            animation: a.name,
            time,
          })),
        )
      : [{ animation: undefined, time: 0 }];
    return { name: file.slice(0, -".json".length), frames };
  });

// Baselines exist per OS (see playwright.config.ts). Only the Windows set is
// committed so far (design doc section 9); in CI, an OS without baselines
// skips the comparison instead of failing. Parity and stress still run.
const platform = process.env.SNAPSHOT_PLATFORM ?? process.platform;
const screenshotsDir = join(import.meta.dirname, "__screenshots__");
const hasBaselines =
  existsSync(screenshotsDir) &&
  readdirSync(screenshotsDir).some((f) => f.endsWith(`-${platform}.png`));

/** Chrome's own WebGL warnings (design doc section 9), not ours. */
const KNOWN_NOISE = [/GPU stall due to ReadPixels/, /Blit feedback loop/];

async function open(page: Page): Promise<string[]> {
  const problems: string[] = [];
  page.on("pageerror", (e) => problems.push(`pageerror: ${e.message}`));
  page.on("console", (m) => {
    if ((m.type() === "error" || m.type() === "warning") && !KNOWN_NOISE.some((r) => r.test(m.text()))) {
      problems.push(`${m.type()}: ${m.text()}`);
    }
  });
  await page.goto("/snapshot.html");
  await page.waitForFunction(() => "render" in window);
  return problems;
}

async function render(page: Page, c: Case): Promise<Buffer> {
  await page.evaluate((c) => (window as unknown as SnapshotWindow).render(c), c);
  return page.locator("canvas").screenshot();
}

const slug = (s: string | undefined) => (s ?? "static").replace(/[^a-z0-9]+/gi, "-");

for (const fixture of fixtures) {
  test.describe(fixture.name, () => {
    for (const renderer of ["canvas2d", "webgl2"] as const) {
      test(renderer, async ({ page }) => {
        test.skip(
          !hasBaselines && !!process.env.CI,
          `no ${platform} baselines committed (design doc section 9)`,
        );
        const problems = await open(page);
        for (const frame of fixture.frames) {
          await render(page, { fixture: fixture.name, renderer, ...frame });
          const name = `${fixture.name}-${slug(frame.animation)}-${frame.time}s-${renderer}.png`;
          await expect.soft(page.locator("canvas"), name).toHaveScreenshot(name);
        }
        expect(problems).toEqual([]);
      });
    }

    test("backends match", async ({ page }) => {
      const problems = await open(page);
      for (const frame of fixture.frames) {
        const c2d = PNG.sync.read(await render(page, { fixture: fixture.name, renderer: "canvas2d", ...frame }));
        const gl = PNG.sync.read(await render(page, { fixture: fixture.name, renderer: "webgl2", ...frame }));
        const diff = compare(c2d, gl);
        // Anti-aliasing differs at edges only. How many pixels differ
        // depends on how much edge a fixture has (up to 0.75% above 16/255
        // in the compound-path fixture), so the rule counts differences away
        // from edges, where a wrong color or shape shows.
        expect.soft(diff, `${slug(frame.animation)} at ${frame.time}s`).toEqual({
          ...diff,
          edgeOnly: true,
        });
      }
      expect(problems).toEqual([]);
    });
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
 * from edges (an edge pixel has a neighbor more than 24/255 different, in
 * either image).
 */
function compare(a: PNG, b: PNG) {
  if (a.width !== b.width || a.height !== b.height) {
    return { sizes: [a.width, a.height, b.width, b.height], edgeOnly: false };
  }
  let over = 0;
  let overInside = 0;
  let sum = 0;
  for (let y = 0; y < a.height; y++) {
    for (let x = 0; x < a.width; x++) {
      const i = y * a.width + x;
      const d = channelDiff(a, i, b, i);
      sum += d;
      if (d > 16) {
        over++;
        if (!isEdge(a, x, y) && !isEdge(b, x, y)) overInside++;
      }
    }
  }
  const n = a.width * a.height;
  const meanDiff = sum / n;
  return {
    percentOver16: +((100 * over) / n).toFixed(3),
    nonEdgePixelsOver16: overInside,
    meanDiff: +meanDiff.toFixed(3),
    edgeOnly: overInside <= 4 && meanDiff <= 1,
  };
}
