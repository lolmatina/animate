// The 50-instance stress test (design doc section 7): CPU time of the engine
// tick (advance + render of all instances, Canvas2D) over 300 frames.
// Fails if the median or the p95 exceeds 8 ms; the strict 4 ms budget is a
// local warning only.
import { expect, test } from "@playwright/test";

const CI_LIMIT_MS = 8;
const LOCAL_BUDGET_MS = 4;

interface StressResult {
  ticks: number[];
  instances: number;
  active: number;
  playing: number;
}
interface StressWindow {
  run(): Promise<StressResult>;
}

test("50 instances", async ({ page }, testInfo) => {
  test.setTimeout(60_000);
  await page.goto("/stress.html");
  await page.waitForFunction(() => "run" in window);
  const result = await page.evaluate(() => (window as unknown as StressWindow).run());

  const sorted = [...result.ticks].sort((a, b) => a - b);
  const at = (q: number) => sorted[Math.min(sorted.length - 1, Math.floor(q * sorted.length))]!;
  const median = at(0.5);
  const p95 = at(0.95);
  const line =
    `stress: ${result.instances} instances, ${sorted.length} ticks, ` +
    `median ${median.toFixed(3)} ms, p95 ${p95.toFixed(3)} ms, max ${at(1).toFixed(3)} ms`;
  console.log(line);
  testInfo.annotations.push({ type: "stress", description: line });
  if (!process.env.CI && (median > LOCAL_BUDGET_MS || p95 > LOCAL_BUDGET_MS)) {
    console.warn(`stress: above the ${LOCAL_BUDGET_MS} ms local budget`);
  }

  // Every instance must be on screen and playing, or the numbers mean little.
  expect([result.instances, result.active, result.playing]).toEqual([50, 50, 50]);
  expect(median, "median tick (ms)").toBeLessThanOrEqual(CI_LIMIT_MS);
  expect(p95, "p95 tick (ms)").toBeLessThanOrEqual(CI_LIMIT_MS);
});
