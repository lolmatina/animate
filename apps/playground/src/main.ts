import { init, Player } from "@ani-mate/runtime";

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

/** The URL hash is `#fixture` or `#fixture/renderer` (default canvas2d). */
function readHash(): { fixture: string; renderer: string } {
  const [fixture = "", renderer = ""] = decodeURIComponent(location.hash.slice(1)).split("/");
  return {
    fixture: fixture in fixtures ? fixture : "button",
    renderer: renderers.includes(renderer) ? renderer : "canvas2d",
  };
}

async function main() {
  await init();
  let player: Player | undefined;

  // Keep the backing store in device pixels.
  const resize = () => {
    const dpr = window.devicePixelRatio || 1;
    const w = Math.max(1, Math.round(canvas.clientWidth * dpr));
    const h = Math.max(1, Math.round(canvas.clientHeight * dpr));
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
      player?.resize(w, h);
    }
  };
  const observer = new ResizeObserver(resize);

  const load = () => {
    const fixture = fixtureSelect.value;
    const renderer = rendererSelect.value;
    player?.free();
    player = undefined;
    // A canvas keeps the first context type it was given, so every load
    // starts from a fresh canvas.
    const fresh = canvas.cloneNode() as HTMLCanvasElement;
    observer.unobserve(canvas);
    canvas.replaceWith(fresh);
    canvas = fresh;
    observer.observe(canvas);
    resize();
    player = new Player(canvas, fixtures[fixture]!, renderer);
    player.resize(canvas.width, canvas.height);
    animationSelect.replaceChildren(
      ...player.animations().map((n, i) => new Option(n, String(i))),
    );
    history.replaceState(null, "", renderer === "canvas2d" ? `#${fixture}` : `#${fixture}/${renderer}`);
  };

  const { fixture, renderer } = readHash();
  fixtureSelect.replaceChildren(...Object.keys(fixtures).map((n) => new Option(n)));
  fixtureSelect.value = fixture;
  rendererSelect.value = renderer;
  fixtureSelect.onchange = load;
  rendererSelect.onchange = load;
  animationSelect.onchange = () => player?.play(Number(animationSelect.value));
  load();

  // FPS and per-frame cost (time spent in WASM + canvas/GL calls on the main
  // thread).
  let frames = 0;
  let workMs = 0;
  let windowStart = performance.now();
  let last = performance.now();

  const tick = (now: number) => {
    const dt = Math.min((now - last) / 1000, 0.1);
    last = now;
    const t0 = performance.now();
    try {
      player?.frame(dt);
    } catch (err) {
      showError(err);
      return;
    }
    workMs += performance.now() - t0;
    frames++;

    if (now - windowStart >= 500) {
      const fps = (frames * 1000) / (now - windowStart);
      hud.textContent =
        `fps   ${fps.toFixed(1)}\n` +
        `frame ${(workMs / frames).toFixed(3)} ms\n` +
        `size  ${canvas.width}×${canvas.height}\n` +
        `via   ${rendererSelect.value}`;
      frames = 0;
      workMs = 0;
      windowStart = now;
    }
    requestAnimationFrame(tick);
  };
  requestAnimationFrame(tick);
}

function showError(err: unknown) {
  hud.textContent = `error: ${err instanceof Error ? err.message : String(err)}`;
  console.error(err);
}

main().catch(showError);
