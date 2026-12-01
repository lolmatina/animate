// 50 instances on screen at once, Canvas2D: half are group fades (layers
// on every frame), the rest a mix of looping fixtures. Records the CPU time
// of each engine tick (advance + render of all 50).
import { AniMate } from "@ani-mate/runtime";
import { onTick } from "@ani-mate/runtime/debug";
import fades from "../stress/fades.json?raw";
import button from "../../../fixtures/button.json?raw";
import loopModes from "../../../fixtures/loop-modes.json?raw";
import paints from "../../../fixtures/paints.json?raw";
import transforms from "../../../fixtures/transforms.json?raw";

const INSTANCES = 50;
const WARMUP_TICKS = 60;
const MEASURED_TICKS = 300;

/** Looping content; every animation keeps playing for the whole run. */
const others = [
  { data: button, animation: "idle" },
  { data: transforms, animation: "spin" },
  { data: paints, animation: "colors" },
  { data: loopModes, animation: "bounce" },
];

export interface StressResult {
  ticks: number[];
  instances: number;
  active: number;
  playing: number;
}

async function run(): Promise<StressResult> {
  const grid = document.querySelector("#grid")!;
  for (let i = 0; i < INSTANCES; i++) {
    const canvas = document.createElement("canvas");
    grid.append(canvas);
    const source = i % 2 === 0 ? { data: fades, animation: "fade" } : others[(i >> 1) % others.length]!;
    await AniMate.load({ ...source, canvas, ignoreReducedMotion: true });
  }
  return new Promise((resolve) => {
    const ticks: number[] = [];
    let seen = 0;
    const off = onTick((stats) => {
      if (++seen <= WARMUP_TICKS) return;
      ticks.push(stats.ms);
      if (ticks.length === MEASURED_TICKS) {
        off();
        resolve({ ticks, instances: stats.instances, active: stats.active, playing: stats.playing });
      }
    });
  });
}

Object.assign(window, { run });
