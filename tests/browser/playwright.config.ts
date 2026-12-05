import { defineConfig } from "@playwright/test";

// Snapshots are per OS (Skia and SwiftShader anti-aliasing can differ).
// SNAPSHOT_PLATFORM overrides the name, for producing the Linux set from
// Windows with the Linux browser of the CI image running in Docker as a
// remote browser (`playwright run-server`, PW_WS_ENDPOINT); see design doc
// section 9. Only the Windows set exists so far.
const platform = process.env.SNAPSHOT_PLATFORM ?? process.platform;
const wsEndpoint = process.env.PW_WS_ENDPOINT;
const port = 4174;
const editorPort = 4175;

export default defineConfig({
  testDir: "specs",
  snapshotPathTemplate: `{testDir}/__screenshots__/{arg}-${platform}{ext}`,
  fullyParallel: true,
  forbidOnly: !!process.env.CI,
  reporter: process.env.CI ? [["list"], ["html", { open: "never" }]] : "list",
  use: {
    baseURL: `http://localhost:${port}`,
    viewport: { width: 1000, height: 600 },
    deviceScaleFactor: 1,
    launchOptions: {
      // WebGL2 in headless Chromium without a GPU.
      args: ["--use-angle=swiftshader", "--enable-unsafe-swiftshader", "--ignore-gpu-blocklist"],
    },
    ...(wsEndpoint
      ? { connectOptions: { wsEndpoint, exposeNetwork: "<loopback>" } }
      : {}),
  },
  // The stress test runs alone, after the snapshots, so parallel workers
  // cannot skew its timings. CI runs the projects as separate steps
  // (`--project=stress --no-deps`), so a snapshot failure does not skip it;
  // locally, `run.mjs` (the `test` script) does the same. A bare
  // `playwright test` waits only for the snapshots before stress, so it can
  // overlap the editor tests.
  projects: [
    { name: "snapshots", testMatch: /snapshots\.spec\.ts/ },
    // The editor app's fixtures build (smoke test, projects, drawing tools,
    // Animate, curves, SVG import). WebGL2 only. Each test opens the editor
    // in a fresh context; `openProject` (specs/lib/editor.ts) gives that
    // first step 30 s, so the test gets 60 s to leave the rest its time.
    {
      name: "editor",
      testMatch: /(editor|projects|tools|animate|curves|svg)\.spec\.ts/,
      timeout: 60_000,
    },
    {
      name: "stress",
      testMatch: /stress\.spec\.ts/,
      dependencies: ["snapshots"],
      // Canvas2D only, with default headless flags. With SwiftShader, Canvas2D
      // is rasterized by a CPU-emulated GPU process competing for the same
      // cores, and ticks sometimes wait on it: p95 swung from 3.6 to 21.8 ms
      // between runs, versus 4.0 to 5.7 ms with default flags (milestone 6).
      use: { launchOptions: { args: [] } },
    },
    // Milestone 9 step 2 adds `editor-perf` here: `workers: 1`, depending on
    // `stress`, and its own step in CI and in `run.mjs`.
  ],
  expect: {
    // Per-OS baselines: only rounding-level noise is tolerated.
    toHaveScreenshot: { threshold: 0.05, maxDiffPixels: 0, animations: "allow" },
  },
  // CI runs the two projects as separate invocations against the same build.
  // Always reuse a server that is still serving. `--bypass-lock`: Vite 8
  // refuses to start while its lock names a process that looks alive, and a
  // killed server from the previous invocation can linger as a zombie in a
  // container, so the lock goes stale (`--strictPort` still guards the port).
  webServer: [
    {
      command: `vite preview --port ${port} --strictPort --bypass-lock`,
      url: `http://localhost:${port}/snapshot.html`,
      reuseExistingServer: true,
    },
    {
      // apps/editor, built by `build:fixtures` (this package's `build`).
      command: `pnpm exec vite preview --outDir dist-fixtures --port ${editorPort} --strictPort --bypass-lock`,
      cwd: "../../apps/editor",
      url: `http://localhost:${editorPort}/`,
      reuseExistingServer: true,
    },
  ],
});
