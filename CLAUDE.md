# CLAUDE.md

Context for Claude Code sessions. [README.md](README.md) holds the vision, feature stages, architecture, roadmap, and draft format/API; read it first. This file covers the current status, conventions, and how to work on the project.

## Status

- **Phase 0 (Foundations): done.** Workspace scaffold, WASM + WebGL2 prototype, size check, and CI all pass on GitHub.
- **Phase 1 (Runtime): in progress.** Design: [docs/design/phase-1-runtime.md](docs/design/phase-1-runtime.md) (approved). Milestones 1 (format + evaluation) and 2 (geometry, `Renderer` trait, WebGL2) are done; next is milestone 3 (Canvas2D backend).

What exists now:

| Path | State |
|---|---|
| `crates/format` (`animate-format`) | Serde schema for format version 1, `parse_json`, migration chain (empty; `MIGRATIONS.len() + 1 == FORMAT_VERSION` is checked at compile time). |
| `crates/core` (`animate-core`) | `load_json` → `Document` of shared `Rc<Artboard>` templates (validated, nodes in strict pre-order); `Instance` (struct-of-arrays state, playback, loop modes, world transforms); keyframe tracks with cursors; hybrid Bézier easing solver; `Mat2D`, `Color`. Unit tests plus golden tests over `fixtures/` (`UPDATE_GOLDEN=1` to regenerate). |
| `fixtures/` | Hand-written valid files with `.golden` evaluation dumps, and `invalid/` files with expected error messages. |
| `crates/geometry` (`animate-geometry`) | `build_path` (shape → `PathData`), `Rect`, `lyon` tessellation (`fill_mesh`, `stroke_mesh`). Unit tests check mesh areas. |
| `crates/render` (`animate-render`) | `Renderer` trait (`PathId` handles, `draw_path`, `push_layer`/`pop_layer`), `Scene` (paint-order walk with the group-opacity layer rule), `GlRenderer` (cached meshes with scale-based tolerance, stencil strokes, gradient ramps, MSAA layer surfaces). Golden draw-command tests write `fixtures/*.draw.golden`. |
| `crates/runtime-wasm` | `Player`: plays a file's first artboard on a WebGL2 canvas (contain fit). **Temporary scaffolding**, replaced by the `Engine` API in milestone 4. |
| `crates/editor`, `editor-wasm` | Empty stubs. |
| `packages/runtime` (`@ani-mate/runtime`) | Loads the wasm once (`init()`) and re-exports `Player`. `exports` points at `src/index.ts` (no build step yet). |
| `packages/element`, `packages/react`, `apps/editor` | `package.json` stubs only. |
| `apps/playground` | Vite page with fixture and animation pickers (URL hash selects the fixture) that drives `Player` from a `requestAnimationFrame` loop, with an FPS/frame-time HUD. |
| `scripts/check-size.mjs` | Fails if gzipped `runtime_bg.wasm` + `runtime.js` exceed 200 KB (raised from 150 KB in Phase 1 to fit `lyon` and the serde loader). Current total: about 138 KB. |
| `.github/workflows/ci.yml` | `rust` job (fmt, clippy native + wasm32, test) and `web` job (wasm build, size, typecheck, playground build). |

## Workflow rules

- **One phase at a time.** Implement only the phase the user asks for. Do not build features from later phases, even small ones.
- **Design before code for each phase from Phase 1 on.** First write a design doc covering the phase's hard-to-change decisions, with a recommendation for each. Wait for the user's review, then implement in milestones.
- Keep `README.md` user-facing. Update its roadmap Status column when a phase finishes, and update the Status section of this file at the same time.
- Commit to `main` and push to `origin` (`git@github.com:lolmatina/animate.git`) only when the user asks. CI must stay green.
- `gh` is not installed. While the repo is public, check CI via `https://api.github.com/repos/lolmatina/animate/actions/runs`.

## Commands

```sh
pnpm dev                 # debug wasm build + playground at http://localhost:5173
pnpm build:wasm          # release wasm -> packages/runtime/wasm (gitignored)
pnpm size                # size budget check (after build:wasm)
pnpm typecheck           # tsc in every package
pnpm build               # release wasm + all package builds
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy -p animate-runtime-wasm -p animate-editor-wasm --target wasm32-unknown-unknown -- -D warnings
cargo test --workspace
```

Run all of the above checks before saying work is done. CI runs the same ones.

## Conventions and gotchas

- **Crate names are `animate-*`** (folders stay `crates/core` and so on). A crate named `core` clashes with Rust's built-in `core` library.
- **`core`, `geometry`, `render` and `format` must not depend on web-sys/js-sys/wasm-bindgen.** Browser-specific code lives only in `*-wasm` crates. Backends receive an already created context (for example `glow::Context`).
- **Dependency direction:** `format`, `core` ← `geometry` ← `render` ← `runtime-wasm`. `editor` may depend on core/geometry but must never be a dependency of the runtime.
- **`runtime-wasm` is `#![cfg(target_arch = "wasm32")]`** and its dependencies are under `[target.'cfg(target_arch = "wasm32")'.dependencies]`, so `cargo test --workspace` works natively. Keep it that way, and keep the wasm32 clippy step.
- **Cargo warns about unused dependencies** (`cargo::unused_dependencies`). Add a dependency (and its `[workspace.dependencies]` entry) only when code uses it.
- **wasm-opt needs `--enable-*` flags** for features rustc emits by default (bulk-memory, sign-ext and others). They are in `crates/runtime-wasm/Cargo.toml` under `[package.metadata.wasm-pack.profile.release]`. Copy them for any new wasm crate.
- **Do not set `strip = true`** in the release profile. wasm-bindgen needs the `target_features` section, and wasm-opt strips afterwards.
- **Release profile is size-tuned** (`opt-level = "z"`, LTO, `codegen-units = 1`, `panic = "abort"`). Watch `pnpm size` when adding dependencies.
- **JS drives time.** Rust never schedules its own frames; the host calls into WASM from its `requestAnimationFrame` loop. Phase 1's shared scheduler builds on this.
- **Rendering:** premultiplied alpha blending (`ONE, ONE_MINUS_SRC_ALPHA`), y-down pixel coordinates, canvas backing store in device pixels (CSS size × `devicePixelRatio`).
- **Workspace lints:** `clippy::all` warns, CI uses `-D warnings`, and `unsafe_op_in_unsafe_fn` is denied. Every `unsafe` block needs a `// SAFETY:` comment.
- **Toolchain:** `rust-toolchain.toml` pins stable plus the wasm32 target. JS: Node 22+, pnpm 11, TypeScript 7, Vite 8. Shared TS options are in `tsconfig.base.json` (strict, `noUncheckedIndexedAccess`, `verbatimModuleSyntax`).
- **Windows:** if `cargo` or `wasm-pack` is "not recognized" in a VS Code terminal, VS Code was started before Rust was installed. Restart VS Code fully, or prepend `$env:USERPROFILE\.cargo\bin` to `PATH` in that shell.

## Phase 1 starting point

Roadmap deliverables: `format` and `core` crates, keyframes, easing, loop modes, Canvas2D and WebGL2 renderers, the shared scheduler, the `<ani-mate>` element, and a 50-instance stress test. The relevant MVP rows are in the README feature tables (Animate, Runtime). Draft file format and runtime API are in the README.

Decisions the Phase 1 design doc must settle:

1. File format schema (JSON in dev), IDs, versioning and migration strategy.
2. Scene graph storage (struct-of-arrays, `NodeId`) and dirty-flag propagation.
3. Keyframe evaluation: track layout, cached cursors, easing (cubic Bézier baked to lookup tables), loop modes (one-shot, loop, ping-pong).
4. Path rendering: `lyon` tessellation and caching for WebGL2 versus native paths for Canvas2D; fills, strokes and gradients across both backends; the redesigned `Renderer` trait.
5. JS runtime API (`AniMate.load`, play/pause, destroy) and the shared `requestAnimationFrame` scheduler (one WASM instance, off-screen/hidden-tab pause, idle detection, `prefers-reduced-motion`).
6. `<ani-mate>` element API.
7. Fixtures and frame snapshot tests, and what the 50-instance stress test measures and how CI enforces it (4 ms/frame budget, size budget).
