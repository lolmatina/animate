# CLAUDE.md

Context for Claude Code sessions. [README.md](README.md) holds the vision, feature stages, architecture, roadmap, and draft format/API; read it first. This file covers the current status, conventions, and how to work on the project.

## Status

- **Phase 0 (Foundations): done.** Workspace scaffold, WASM + WebGL2 prototype, size check, and CI all pass on GitHub.
- **Phase 1 (Runtime): done.** Design: [docs/design/phase-1-runtime.md](docs/design/phase-1-runtime.md). All six milestones are done: format + evaluation, geometry + `Renderer` + WebGL2, Canvas2D, runtime API + scheduler, `<ani-mate>`, and pixel snapshots + stress test. Open items, including the deferred Linux snapshot baselines and the p95 above the strict 4 ms budget, are in the design doc's section 9.
- **Phase 2 (Minimal editor): in progress.** Design: [docs/design/phase-2-editor.md](docs/design/phase-2-editor.md) (approved). Milestones 1 (clips and contours in the format, `Renderer::push_clip`, artboard clipping, the format's `editor` feature), 2 (the native editor core) and 3 (app shell and viewport: `Workspace`, the JSON boundary, `editor-wasm`, the React app, CI and a smoke test) are done; settled details are in the design doc's "Milestone 3 — settled details" (end of section 8). **Next: milestone 4 (persistence and export)**, section 10.

What exists now:

| Path | State |
|---|---|
| `crates/format` (`animate-format`) | Serde schema for format version 1 (multi-contour paths, `clip` shapes), `parse_json`, migration chain (empty; `MIGRATIONS.len() + 1 == FORMAT_VERSION` is checked at compile time). Feature `editor` (never enabled by the runtime): `Serialize`, `to_json`, and the `"editor"` extension objects (`animate_format::editor`); its tests enable it through a self dev-dependency. |
| `crates/core` (`animate-core`) | `load_json` → `Document` of shared `Rc<Artboard>` templates (validated, nodes in strict pre-order, clip nesting up to `MAX_CLIP_DEPTH`); `Instance` (struct-of-arrays state, playback, loop modes, world transforms); keyframe tracks with cursors; hybrid Bézier easing solver; `Mat2D`, `Color`; `fit_transform` (`Fit`, `Alignment`). Unit tests plus golden tests over `fixtures/` (`UPDATE_GOLDEN=1` to regenerate). |
| `fixtures/` | Hand-written valid files with `.golden` evaluation dumps, and `invalid/` files with expected error messages. |
| `crates/geometry` (`animate-geometry`) | `build_path` (shape → `PathData`), `Rect`, `lyon` tessellation (`fill_mesh`, `stroke_mesh`). Unit tests check mesh areas. |
| `crates/render` (`animate-render`) | `Renderer` trait (`PathId` handles, `draw_path`, `push_layer`/`pop_layer`, `push_clip`/`pop_clip`), `Scene` (paint-order walk with the group-opacity layer rule, clip nodes, every frame clipped to the artboard; reads the template from the instance, no `Rc` of its own; `draw_into` for several artboards per frame, `replace_path` after geometry patches), `GlRenderer` (cached meshes with scale-based tolerance, stencil with clip depth in bits 0–6 and a stroke mark in bit 7, two-pass strokes, gradient ramps, MSAA layer surfaces). Golden draw-command tests write `fixtures/*.draw.golden`. |
| `crates/render-canvas2d` (`animate-render-canvas2d`) | `CanvasRenderer` (wasm32 only): cached `Path2D`s, value-keyed style cache (color strings, `CanvasGradient`s), per-context state cache to skip unchanged setters (saved and restored with clips), clips via `save`/`clip`/`restore`, frame-sized `<canvas>` layer surfaces pooled per depth. Checked in the browser against GL; no native tests. |
| `crates/runtime-wasm` | `Engine` (one per page): files and instances by `u32` handle, one renderer + `Scene` per instance (WebGL2 falls back to Canvas2D), fit/layout, `tick(dt)` (advance + render of on-screen instances; returns the number still playing), `take_events()`. |
| `crates/editor` (`animate-editor`) | Native editor core: `Document` (slot maps with stable keys; delete = detach), `ops` (each returns its inverse), `Editor` (transactions via `apply`, gestures via `begin`/`update`/`commit`/`cancel`, undo/redo, selection, dirty state, `take_changes`), `commands` (checked edits on `Tx`), `Projection` (an `animate_core` template + instance per artboard, rebuilt through the export path or patched in place), `io` (open, save with editor data, export), `geom` (flattening, hit tests, bounds), `workspace` (`Workspace`: camera, hit testing and selection rules, select tool move/resize/rotate/marquee, hand/pan/zoom, keyboard commands, panel gestures, overlay display list in screen space), `json` (the host boundary: command arrays as one transaction, queries, change sets; keys as `KeyData::as_ffi` strings). Tests: fixtures (export/projection equivalence, save stability), edits, workspace (pointer-driven tools), json, and a randomized proptest that checks projections against fresh builds after every step. |
| `crates/editor-wasm` (`animate-editor-wasm`) | `EditorApp` (wasm32 only): a `Workspace` plus one `GlRenderer` on the editor canvas (WebGL2 required), a `Scene` per artboard synced by projection revision and geometry changes, `frame()` drawing every artboard with `draw_into` and the overlay as transient paths; pointer/wheel/key entry points, JSON commands, gestures and queries. Built by `pnpm build:editor-wasm` into `apps/editor/wasm` (gitignored); about 228 KB gzipped. |
| `packages/runtime` (`@ani-mate/runtime`) | `AniMate.load` and the instance API (`animate.ts`), the file cache with reference counts (`files.ts`), the shared scheduler (`scheduler.ts`: one rAF loop that stops when idle, Resize/IntersectionObservers, DPR watch, unsized-canvas pinning), and lazy wasm init (`wasm.ts`). `@ani-mate/runtime/debug` exports `onTick`. `exports` points at `src/*.ts` (no build step yet). |
| `packages/element` (`@ani-mate/element`) | `<ani-mate>` (`AniMateElement`): attributes mirrored as properties, `autoplay` on unless `"false"`, live `fit`/`alignment`/`animation`, batched reloads into a fresh canvas swapped in when ready, deferred destroy on disconnect (moves keep playing), `:host` aspect ratio from the artboard, `load`/`error`/`complete`/`loop` events. Importing registers it (guarded, SSR-safe). |
| `apps/editor` (`@ani-mate/editor`) | The editor app: Vite, React 19, Tailwind 4, shadcn/ui (generated into `src/shared/ui`), Feature-Sliced Design checked by Steiger (`steiger.config.ts`; only `fsd/insignificant-slice` is off). `shared/engine` (wasm `Engine`, on-demand frame loop, change-set store with topics, `useQuery`, canvas mounting and input), `entities/` (node, artboard, selection, project queries and edit helpers), `features/` (undo-redo, shortcuts, edit-transform, edit-paint, edit-artboard, reorder-layers), `widgets/` (toolbar, viewport, layers-panel, inspector, status-bar), `pages/editor`, `app/`. Opens a starter document, or `?fixture=<name>` in dev and in the `--mode fixtures` build (`dist-fixtures`). Vitest for the store and drop logic. `window.editor` exposes the engine for tests. |
| `packages/react` | `package.json` stub only. |
| `apps/playground` | Two Vite pages (`vite.config.ts` lists both for the build). `index.html` uses `AniMate.load`, with fixture, animation, renderer, fit and alignment pickers (URL hash `#fixture` or `#fixture/webgl2`; Canvas2D by default; each load uses a fresh canvas) and an FPS/tick-time HUD fed by `onTick`. `elements.html` shows one `<ani-mate>` per fixture, with live renderer and fit pickers. |
| `tests/browser` (`@ani-mate/browser-tests`) | Playwright against a production build of two test pages (`vite preview`). Project `snapshots`: every fixture animation at start/middle/end with both backends against per-OS baselines in `specs/__screenshots__` (only `-win32` committed; CI skips the comparison for an OS without baselines), plus a Canvas2D-vs-WebGL2 parity test (differences allowed only at edges). Project `stress`: 50 Canvas2D instances (`stress/fades.json` + looping fixtures), fails if the median or p95 tick exceeds 8 ms, warns locally above 4 ms; default headless flags (not SwiftShader). Project `editor`: smoke test against the editor's fixtures build on port 4175 (a second `webServer`; this package's `build` also runs `build:fixtures`). |
| `crates/core/examples/bench.rs` | Native evaluation benchmark of the stress mix (local only): `cargo run --release -p animate-core --example bench`. |
| `crates/editor/examples/bench.rs` | Native editor-core timings on a generated 1,000-node document (local only): `cargo run --release -p animate-editor --example bench`. |
| `scripts/check-size.mjs` | Fails if gzipped `runtime_bg.wasm` + `runtime.js` exceed 200 KB (raised from 150 KB in Phase 1 to fit `lyon` and the serde loader). Current total: about 153 KB. Also reports the editor wasm (soft budget 2 MB gzipped, warning only). |
| `.github/workflows/ci.yml` | `rust` job (fmt, clippy native + wasm32, test), `web` job (runtime and editor wasm builds, size, typecheck, Steiger, Vitest, playground and editor builds; uploads both wasm builds), and `browser` job (in `mcr.microsoft.com/playwright:v1.65.1-noble`: snapshots, then the stress test and the editor smoke test as their own steps; uploads results on failure). |

## Workflow rules

- **One phase at a time.** Implement only the phase the user asks for. Do not build features from later phases, even small ones.
- **Design before code for each phase from Phase 1 on.** First write a design doc covering the phase's hard-to-change decisions, with a recommendation for each. Wait for the user's review, then implement in milestones.
- Keep `README.md` user-facing. Update its roadmap Status column when a phase finishes, and update the Status section of this file at the same time.
- Commit to `main` and push to `origin` (`git@github.com:lolmatina/animate.git`) only when the user asks. CI must stay green.
- `gh` is not installed. While the repo is public, check CI via `https://api.github.com/repos/lolmatina/animate/actions/runs`.

## Commands

```sh
pnpm dev                 # debug wasm build + playground at http://localhost:5173
pnpm dev:editor          # debug editor wasm + editor app (http://localhost:5173, ?fixture=<name>)
pnpm build:wasm          # release wasm -> packages/runtime/wasm (gitignored)
pnpm build:editor-wasm   # release editor wasm -> apps/editor/wasm (gitignored)
pnpm size                # runtime size budget check + editor wasm report (after the wasm builds)
pnpm typecheck           # tsc in every package
pnpm --filter @ani-mate/editor lint:fsd   # Steiger (FSD rules)
pnpm --filter @ani-mate/editor test       # Vitest
pnpm build               # release wasm (both) + all package builds
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy -p animate-runtime-wasm -p animate-render-canvas2d -p animate-editor-wasm --target wasm32-unknown-unknown -- -D warnings
cargo test --workspace
pnpm --filter @ani-mate/browser-tests test         # snapshots + stress + editor smoke (after both wasm builds)
pnpm --filter @ani-mate/browser-tests test:update  # rewrite this OS's snapshot baselines
```

Run all of the above checks before saying work is done. CI runs the same ones.

## Conventions and gotchas

- **Crate names are `animate-*`** (folders stay `crates/core` and so on). A crate named `core` clashes with Rust's built-in `core` library.
- **`core`, `geometry`, `render` and `format` must not depend on web-sys/js-sys/wasm-bindgen.** Browser-specific code lives only in `render-canvas2d` and the `*-wasm` crates. Backends receive an already created context (for example `glow::Context`, `CanvasRenderingContext2d`).
- **Dependency direction:** `format`, `core` ← `geometry` ← `render` ← `render-canvas2d`; `render`, `render-canvas2d` ← `runtime-wasm`. `editor` depends on `format` (with its `editor` feature), `core` and `geometry`, and must never be a dependency of the runtime; `editor`, `render` ← `editor-wasm` (also `#![cfg(target_arch = "wasm32")]` with target-only dependencies). Never enable `animate-format/editor` from a runtime crate.
- **`runtime-wasm` and `render-canvas2d` are `#![cfg(target_arch = "wasm32")]`** and their dependencies are under `[target.'cfg(target_arch = "wasm32")'.dependencies]`, so `cargo test --workspace` works natively. Keep it that way, and keep both in the wasm32 clippy step.
- **Backend parity:** both renderers must produce the same pixels up to anti-aliasing. Shared color rules live in `animate-render` (`gradient_color`; straight-alpha interpolation). When a Canvas2D rule differs from GL (degenerate gradients, out-of-range offsets), the Canvas2D backend adapts to GL.
- **Cargo warns about unused dependencies** (`cargo::unused_dependencies`). Add a dependency (and its `[workspace.dependencies]` entry) only when code uses it.
- **wasm-opt needs `--enable-*` flags** for features rustc emits by default (bulk-memory, sign-ext and others). They are in `crates/runtime-wasm/Cargo.toml` under `[package.metadata.wasm-pack.profile.release]`. Copy them for any new wasm crate.
- **Do not set `strip = true`** in the release profile. wasm-bindgen needs the `target_features` section, and wasm-opt strips afterwards.
- **Release profile is size-tuned** (`opt-level = "z"`, LTO, `codegen-units = 1`, `panic = "abort"`). Watch `pnpm size` when adding dependencies.
- **JS drives time.** Rust never schedules its own frames; the host calls into WASM from its `requestAnimationFrame` loop. Phase 1's shared scheduler builds on this.
- **Rendering:** premultiplied alpha blending (`ONE, ONE_MINUS_SRC_ALPHA`), y-down pixel coordinates, canvas backing store in device pixels (CSS size × `devicePixelRatio`).
- **Workspace lints:** `clippy::all` warns, CI uses `-D warnings`, and `unsafe_op_in_unsafe_fn` is denied. Every `unsafe` block needs a `// SAFETY:` comment.
- **Toolchain:** `rust-toolchain.toml` pins stable plus the wasm32 target. JS: Node 22+, pnpm 11, TypeScript 7, Vite 8. Shared TS options are in `tsconfig.base.json` (strict, `noUncheckedIndexedAccess`, `verbatimModuleSyntax`).
- **Windows:** if `cargo` or `wasm-pack` is "not recognized" in a VS Code terminal, VS Code was started before Rust was installed. Restart VS Code fully, or prepend `$env:USERPROFILE\.cargo\bin` to `PATH` in that shell.

## Phase 1 working notes

- **The design doc is the source of truth** for Phase 1: decisions (section per topic), milestones (section 8) and open items (section 9). Read the sections for the milestone you work on before starting. When implementation changes a decision, record it in the doc's section (as done for the serde and lyon sizes and the 200 KB budget).
- **Decisions are the user's.** When a measurement contradicts the doc (sizes, performance), stop and present options with numbers; don't switch approach silently.
- **Snapshot baselines:** after an intended rendering change, run `test:update` and look at the changed PNGs before committing (`git diff --stat` lists them; open a few). The Linux set does not exist yet; see design doc §9 for how to make it with Docker.
- **Golden files:** `cargo test` compares against `fixtures/*.golden` (evaluation) and `fixtures/*.draw.golden` (draw commands). After an intended change, regenerate with `UPDATE_GOLDEN=1` (PowerShell: `$env:UPDATE_GOLDEN=1; cargo test -p animate-core -p animate-render; Remove-Item Env:UPDATE_GOLDEN`) and check the diff by hand.
- **Measuring the size of a dependency** before adopting it: add a temporary `size_probe.rs` export to `runtime-wasm` that exercises it, `pnpm build:wasm`, `node scripts/check-size.mjs`, then revert (including `Cargo.lock`).
- **Visual checks in a browser** (rendering changes are not done until seen): start `pnpm dev`, wait for `http://[::1]:5173/` (Vite listens on IPv6 localhost), then drive headless Chromium with Playwright from a scratch folder (`npm i playwright pngjs`; the Chromium build is already installed). Launch with `--use-angle=swiftshader --enable-unsafe-swiftshader --ignore-gpu-blocklist`. The playground selects a fixture and backend with the URL hash (`/#group-opacity`, `/#group-opacity/webgl2`); change the hash and `reload()`. To compare backends at the same animation time, use `page.clock.install()` then `pauseAt()` **before** `goto` (an installed clock keeps running otherwise, so load time leaks into the animation), wait in real time (poll from Node; in-page polling is frozen with the clock) until `#animation` has options, then `clock.runFor(ms)`; compare canvas2d against webgl2 per pixel (only edge pixels should differ). Screenshot each fixture and look at it; for exact checks, decode the PNG and compare pixels with hand-computed colors (artboard-to-canvas mapping is contain-fit and centered). Collect `console` warnings. Stop the dev server afterwards by killing the process listening on port 5173.
- **Visual checks of the editor:** run `pnpm --filter @ani-mate/editor dev --port <port> --strictPort` (after `build:editor-wasm` or `:dev`) and drive it with the same Playwright/SwiftShader setup (`tests/browser/node_modules/@playwright/test` can be imported by absolute path from a scratch script). Map canvas coordinates to page coordinates with `window.editor.app.view()` (`x`, `y`, `zoom`) and the canvas's bounding box. The ReadPixels "GPU stall" console warnings come from Playwright's screenshots.
- **Testing runtime behavior in a browser:** put a temporary HTML page in `apps/playground/` that imports `@ani-mate/runtime` (and `/debug`, or `@ani-mate/element`), exposes it on `window`, and loads fixtures with `import.meta.glob` (`?raw` for `data`, `?url` for `src`); drive it with `page.evaluate`, then delete the page. Known traps: Vite answers unknown paths with `index.html` and status 200 (use `page.route` to fake a 404); Playwright's `deviceScaleFactor` emulation reports CSS pixels in `devicePixelContentBoxSize`; `--disable-3d-apis` makes WebGL2 unavailable; `reducedMotion: "reduce"` on the context emulates the media query; the intermittent WebGL "Blit feedback loop" warning (design doc §9) is Chrome's, not ours.
