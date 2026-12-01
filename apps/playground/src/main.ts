import { init, Prototype } from "@ani-mate/runtime";

const canvas = document.querySelector<HTMLCanvasElement>("#stage")!;
const hud = document.querySelector<HTMLDivElement>("#hud")!;

async function main() {
  await init();
  const proto = new Prototype(canvas);

  // Keep the backing store in device pixels.
  const resize = () => {
    const dpr = window.devicePixelRatio || 1;
    const w = Math.max(1, Math.round(canvas.clientWidth * dpr));
    const h = Math.max(1, Math.round(canvas.clientHeight * dpr));
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
      proto.resize(w, h);
    }
  };
  new ResizeObserver(resize).observe(canvas);
  resize();

  // FPS and per-frame cost (time spent in WASM + GL calls on the main thread).
  let frames = 0;
  let workMs = 0;
  let windowStart = performance.now();

  const tick = (now: number) => {
    const t0 = performance.now();
    proto.frame(now);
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

main().catch((err: unknown) => {
  hud.textContent = `error: ${err instanceof Error ? err.message : String(err)}`;
  console.error(err);
});
