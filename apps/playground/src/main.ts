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

const canvas = document.querySelector<HTMLCanvasElement>("#stage")!;
const hud = document.querySelector<HTMLDivElement>("#hud")!;
const fixtureSelect = document.querySelector<HTMLSelectElement>("#fixture")!;
const animationSelect = document.querySelector<HTMLSelectElement>("#animation")!;

async function main() {
  await init();
  let player: Player | undefined;

  const load = (name: string) => {
    player?.free();
    player = undefined;
    player = new Player(canvas, fixtures[name]!);
    player.resize(canvas.width, canvas.height);
    animationSelect.replaceChildren(
      ...player.animations().map((n, i) => new Option(n, String(i))),
    );
    location.hash = name;
  };

  fixtureSelect.replaceChildren(...Object.keys(fixtures).map((n) => new Option(n)));
  fixtureSelect.value = decodeURIComponent(location.hash.slice(1)) || "button";
  fixtureSelect.onchange = () => load(fixtureSelect.value);
  animationSelect.onchange = () => player?.play(Number(animationSelect.value));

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
  new ResizeObserver(resize).observe(canvas);
  resize();
  load(fixtureSelect.value);

  // FPS and per-frame cost (time spent in WASM + GL calls on the main thread).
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
        `size  ${canvas.width}×${canvas.height}`;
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
