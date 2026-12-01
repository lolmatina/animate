import { AniMate, type Alignment, type Fit, type Renderer } from "@ani-mate/runtime";
import { onTick } from "@ani-mate/runtime/debug";

// Every fixture, as raw JSON text, keyed by file name.
const fixtures = Object.fromEntries(
  Object.entries(
    import.meta.glob<string>("../../../fixtures/*.json", {
      query: "?raw",
      import: "default",
      eager: true,
    }),
  ).map(([path, json]) => [path.split("/").pop()!.replace(".json", ""), json]),
);

const renderers = ["canvas2d", "webgl2"];

let canvas = document.querySelector<HTMLCanvasElement>("#stage")!;
const hud = document.querySelector<HTMLDivElement>("#hud")!;
const fixtureSelect = document.querySelector<HTMLSelectElement>("#fixture")!;
const animationSelect = document.querySelector<HTMLSelectElement>("#animation")!;
const rendererSelect = document.querySelector<HTMLSelectElement>("#renderer")!;
const fitSelect = document.querySelector<HTMLSelectElement>("#fit")!;
const alignmentSelect = document.querySelector<HTMLSelectElement>("#alignment")!;

/** The URL hash is `#fixture` or `#fixture/renderer` (default canvas2d). */
function readHash(): { fixture: string; renderer: string } {
  const [fixture = "", renderer = ""] = decodeURIComponent(location.hash.slice(1)).split("/");
  return {
    fixture: fixture in fixtures ? fixture : "button",
    renderer: renderers.includes(renderer) ? renderer : "canvas2d",
  };
}

let anim: AniMate | undefined;
let generation = 0;

async function load() {
  const fixture = fixtureSelect.value;
  const renderer = rendererSelect.value as Renderer;
  const current = ++generation;
  anim?.destroy();
  anim = undefined;
  // A canvas keeps the first context type it was given, so every load
  // starts from a fresh canvas.
  const fresh = canvas.cloneNode() as HTMLCanvasElement;
  canvas.replaceWith(fresh);
  canvas = fresh;
  history.replaceState(
    null,
    "",
    renderer === "canvas2d" ? `#${fixture}` : `#${fixture}/${renderer}`,
  );
  try {
    const loaded = await AniMate.load({
      data: fixtures[fixture]!,
      canvas,
      renderer,
      fit: fitSelect.value as Fit,
      alignment: alignmentSelect.value as Alignment,
    });
    // A newer load started while this one was in flight.
    if (current !== generation) return loaded.destroy();
    anim = loaded;
    animationSelect.replaceChildren(...anim.animations.map((n) => new Option(n)));
    animationSelect.value = anim.animation ?? "";
  } catch (err) {
    showError(err);
  }
}

const { fixture, renderer } = readHash();
fixtureSelect.replaceChildren(...Object.keys(fixtures).map((n) => new Option(n)));
fixtureSelect.value = fixture;
rendererSelect.value = renderer;
fixtureSelect.onchange = load;
rendererSelect.onchange = load;
fitSelect.onchange = load;
alignmentSelect.onchange = load;
animationSelect.onchange = () => anim?.play(animationSelect.value);
load();

// FPS and per-tick cost (advance + render of every instance, in wasm plus
// canvas/GL calls), averaged over half a second of ticks.
let ticks = 0;
let tickMs = 0;
let windowStart = performance.now();
onTick(({ ms }) => {
  ticks++;
  tickMs += ms;
  const now = performance.now();
  if (now - windowStart >= 500) {
    const fps = (ticks * 1000) / (now - windowStart);
    hud.textContent =
      `fps   ${fps.toFixed(1)}\n` +
      `tick  ${(tickMs / ticks).toFixed(3)} ms\n` +
      `size  ${canvas.width}×${canvas.height}\n` +
      `via   ${anim?.renderer ?? "-"}`;
    ticks = 0;
    tickMs = 0;
    windowStart = now;
  }
});

function showError(err: unknown) {
  hud.textContent = `error: ${err instanceof Error ? err.message : String(err)}`;
  console.error(err);
}
