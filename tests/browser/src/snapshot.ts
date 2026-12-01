// Renders one fixture frame per call, deterministically: no autoplay, then
// seek to the requested time and wait for the scheduler to draw it.
import { AniMate, type Renderer } from "@ani-mate/runtime";

const fixtures = Object.fromEntries(
  Object.entries(
    import.meta.glob<string>("../../../fixtures/*.json", {
      query: "?raw",
      import: "default",
      eager: true,
    }),
  ).map(([path, json]) => [path.split("/").pop()!.replace(".json", ""), json]),
);

/** Drawing scale: canvas CSS px per artboard unit (at DPR 1). */
const SCALE = 2;
/**
 * Fixtures drawn on a canvas wider than the artboard (extra artboard units on
 * each side), so contain-fit leaves bands where overflowing content would show.
 */
const SIDE_BANDS: Record<string, number> = { "artboard-overflow": 50 };

export interface Case {
  fixture: string;
  animation?: string;
  time: number;
  renderer: Renderer;
}

let current: AniMate | undefined;

const frame = () => new Promise<void>((r) => requestAnimationFrame(() => r()));

async function render(c: Case): Promise<void> {
  current?.destroy();
  document.body.replaceChildren();
  const json = fixtures[c.fixture];
  if (!json) throw new Error(`no fixture ${c.fixture}`);
  const { width, height } = JSON.parse(json).artboards[0];
  const canvas = document.createElement("canvas");
  canvas.style.width = `${(width + 2 * (SIDE_BANDS[c.fixture] ?? 0)) * SCALE}px`;
  canvas.style.height = `${height * SCALE}px`;
  document.body.append(canvas);
  current = await AniMate.load({
    data: json,
    canvas,
    renderer: c.renderer,
    animation: c.animation,
    autoplay: false,
  });
  if (current.renderer !== c.renderer) throw new Error(`got renderer ${current.renderer}`);
  current.seek(c.time);
  // The seek draws on the next frame; one more makes sure it is presented.
  await frame();
  await frame();
}

Object.assign(window, { render, fixtureNames: Object.keys(fixtures) });
