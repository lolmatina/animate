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
        // Anti-aliasing differs at edges only (milestone 3 measured at most
        // 0.37% of pixels above 16/255 at 1x; edges are a smaller share at
        // 2x). A wrong color or shape exceeds these by far.
        expect.soft(diff, `${slug(frame.animation)} at ${frame.time}s`).toEqual({
          ...diff,
          edgeOnly: true,
        });
      }
      expect(problems).toEqual([]);
    });
  });
}

/** Pixels whose largest channel difference exceeds 16/255. */
function compare(a: PNG, b: PNG) {
  if (a.width !== b.width || a.height !== b.height) {
    return { sizes: [a.width, a.height, b.width, b.height], edgeOnly: false };
  }
  let over = 0;
  let sum = 0;
  for (let i = 0; i < a.data.length; i += 4) {
    let d = 0;
    for (let c = 0; c < 3; c++) d = Math.max(d, Math.abs(a.data[i + c]! - b.data[i + c]!));
    sum += d;
    if (d > 16) over++;
  }
  const n = a.data.length / 4;
  const percentOver16 = (100 * over) / n;
  const meanDiff = sum / n;
  return {
    percentOver16: +percentOver16.toFixed(3),
    meanDiff: +meanDiff.toFixed(3),
    edgeOnly: percentOver16 <= 0.5 && meanDiff <= 1,
  };
}
