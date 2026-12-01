# AniMate

> Working name. A free, open-source engine and editor for interactive 2D vector animation on the web.

AniMate lets developers **design** vector graphics, **animate** them on a timeline, and make them **interactive** with state machines, and then play them in any web app through a small, fast runtime.

It consists of two products:

1. **Editor**: an online app for drawing, animating, building state machines and exporting files.
2. **Engine / Runtime**: a small library that loads exported files and plays them in the browser.

The project is open source, has no commercial goals, and stays fast: performance is a requirement, not an afterthought.

---

## Goals

- **Free and open**: MIT-licensed runtime, open file format, no paid tiers.
- **Smooth**: 60 fps in the editor and the runtime, and an editor that feels as responsive as Figma.
- **Developer-first**: simple JS/TS API, a web component, framework wrappers, and typed inputs and events.
- **Web first, portable later**: browser only for now, but the core is written so native mobile runtimes can follow without a rewrite.
- **No backend required**: the editor is a static web app; projects are saved locally or as files.

### Non-goals (for now)

- Matching every Rive feature (bones, meshes, layouts, scripting, data binding are out of scope at the start).
- Cloud accounts, real-time collaboration or a marketplace.
- Native mobile runtimes (planned later, see the roadmap).

---

## Features

Legend: **MVP** = first public release · **v1** = first stable release · **Later** = after v1, if there is demand.

### Design (editor)

| Feature | Stage |
|---|---|
| Artboards (size, background, multiple per file) | MVP |
| Shapes: rectangle (with corner radius), ellipse | MVP |
| Pen tool and path editing (corner, mirrored and detached handles) | MVP |
| Groups and hierarchy with transforms (position, rotation, scale, origin) | MVP |
| Fills and strokes: solid, linear gradient, radial gradient | MVP |
| Stroke settings: width, caps, joins | MVP |
| Opacity | MVP |
| Clipping masks | MVP |
| SVG import | MVP |
| Polygon and star shapes | v1 |
| Dashes and trim path | v1 |
| Raster images | v1 |
| Text (basic) | v1 |
| Nested artboards (reuse one artboard inside another) | v1 |
| Boolean path operations | Later |
| Bones, skinning and meshes | Later |
| Constraints (IK, follow path, distance, transform) | Later |
| Responsive layouts | Later |

### Animate (editor)

| Feature | Stage |
|---|---|
| Multiple timelines per artboard | MVP |
| Duration, FPS, loop modes (one-shot, loop, ping-pong) | MVP |
| Keyframes on transform, opacity, colors, gradient stops, stroke width | MVP |
| Interpolation: hold, linear, cubic Bézier | MVP |
| Curve (graph) editor | MVP |
| Scrubbing and playback preview | MVP |
| Path morphing (vertex keyframes) | v1 |
| Onion skinning | v1 |
| Work area / playback range | v1 |
| Animated text properties | Later |

### State machine (interactivity)

| Feature | Stage |
|---|---|
| Inputs: boolean, number, trigger | MVP |
| States: entry, animation state, exit | MVP |
| Transitions with conditions on inputs | MVP |
| Transition mix (crossfade) duration | MVP |
| Listeners: pointer down, up, enter, exit and move on shapes, which set inputs | MVP |
| Events sent to the host app (for example "clicked", "finished") | MVP |
| Visual state machine graph editor and an inputs test panel | MVP |
| Multiple layers | v1 |
| Any-state | v1 |
| Exit time and interruption rules | v1 |
| 1D blend states | v1 |
| Additive blending | Later |
| Data binding (app data to properties) | Later |

### Export

| Feature | Stage |
|---|---|
| Runtime file (JSON during development) | MVP |
| Compact binary runtime file | v1 |
| Static SVG export (one frame) | MVP |
| Animated SVG export (CSS/SMIL, timelines only, no runtime needed) | v1 |
| Lottie import/export | Later |

### Runtime (web)

| Feature | Stage |
|---|---|
| JS/TS API: load, play, pause, set inputs, listen to events | MVP |
| Web component (`<ani-mate src="...">`) | MVP |
| React wrapper | MVP |
| Canvas2D renderer (default, works everywhere) | MVP |
| WebGL2 renderer (heavy scenes) | MVP |
| One shared scheduler and WASM instance for all animations on a page | MVP |
| Auto-pause when off-screen or the tab is hidden | MVP |
| Idle detection (stop rendering when nothing moves) | MVP |
| `prefers-reduced-motion` support | MVP |
| Vue and Svelte wrappers | v1 |
| WebGPU renderer | Later |
| Native runtimes (iOS, Android) | Later |

### Editor platform

| Feature | Stage |
|---|---|
| Undo/redo | MVP |
| Autosave to the browser (IndexedDB/OPFS) | MVP |
| Open/save project files on disk | MVP |
| Keyboard shortcuts, snapping, rulers and guides | MVP |
| Installable PWA with offline support | v1 |
| Share links (project encoded in the URL or saved to GitHub Gist) | Later |
| Real-time collaboration | Later |

---

## Architecture

The engine is written in **Rust** and compiled to **WebAssembly**. The editor UI (panels, menus, inspector) is written in **TypeScript + React**. The editor canvas, timeline and curve editor are drawn by the engine on the GPU, not with DOM elements.

```
┌──────────────── Rust workspace (one source of truth) ────────────────┐
│ format     file schema, binary encode/decode, version migrations     │
│ core       scene graph, transforms, keyframes, easing, state machine │
│ geometry   paths, bounds, hit-testing, tessellation                  │
│ render     Renderer trait + backends: canvas2d, webgl2, (wgpu later) │
│ editor     document model, commands, undo/redo, selection, tools,    │
│            snapping, spatial index (editor only, never shipped)      │
└───────────────┬─────────────────────────────────┬────────────────────┘
                │ wasm-bindgen                    │ uniffi (later)
   ┌────────────▼─────────────┐          ┌────────▼─────────┐
   │ runtime-web (small)      │          │ iOS / Android    │
   │ editor-wasm (larger)     │          │ (wgpu: Metal/Vk) │
   └────────────┬─────────────┘          └──────────────────┘
                │
   ┌────────────▼──────────────────────────────────────────┐
   │ Editor UI: React panels. Canvas, timeline and curve   │
   │ editor are rendered by the engine.                     │
   └────────────────────────────────────────────────────────┘
```

### Key principles

- **One engine everywhere.** The editor preview uses the same runtime that ships to users, so what you see is what you get.
- **The core doesn't depend on the browser.** `core` has no DOM or browser dependency, so it can be compiled for native platforms later.
- **Data stored in arrays, referenced by ID.** Nodes live in arrays (struct-of-arrays) and are referenced by `NodeId`, not by pointers. This is cache-friendly, easy to serialize and undo, and avoids fighting the borrow checker.
- **Few, coarse JS↔WASM calls.** The editor sends commands in batches; the engine returns compact change sets.
- **Render only what changed.** Dirty flags on transforms and geometry, cached tessellation, and nothing drawn when nothing changes.

### Per-frame pipeline

1. Process queued inputs and pointer events, then fire listeners.
2. Advance state machine layers (transitions, mix weights).
3. Evaluate active animations and blend values by weight.
4. Apply values to properties and mark nodes dirty.
5. Recompute world transforms for dirty subtrees only.
6. Render the changes and emit events to the host app.

### Rendering and platforms

- In the browser, the GPU is reached through **WebGL2** (and later **WebGPU**). No drivers are written: the browser translates to Direct3D, Metal, Vulkan or OpenGL.
- Fallback chain: WebGPU → WebGL2 → Canvas2D. Without a usable GPU, browsers render WebGL in software, and Canvas2D always works.
- WASM is CPU-independent (x86 and ARM), so one build runs on Windows, macOS, Linux, ChromeOS, Android and iOS browsers.
- The editor targets desktop browsers (and possibly tablets). The runtime targets all browsers, including mobile.
- Later native runtimes compile the same Rust code per platform, with `wgpu` for graphics and thin Swift and Kotlin wrappers.

### Performance

**Editor**
- A single canvas with a WebGL2 renderer; paths tessellated with `lyon` and cached.
- Pan and zoom draw a cached render target during movement, then re-render at full quality when movement stops.
- An R-tree spatial index for hit-testing, marquee selection, snapping and culling.
- Coalesced pointer events for smooth drawing and dragging.
- React panels subscribe only to the state they display; nothing re-renders every frame.
- Later: rendering in a Worker through `OffscreenCanvas`.

**Runtime (many animations on one page)**
- One shared WASM instance and one `requestAnimationFrame` scheduler for all instances.
- Canvas2D by default, which avoids the browser's limit of about 16 WebGL contexts per page; WebGL2 is opt-in, or one shared canvas.
- IntersectionObserver and `visibilitychange` pause instances that aren't visible.
- No allocation per frame; cached keyframe cursors; cubic Bézier easing solved with a small per-curve sample table plus Newton refinement.

**Budgets (enforced in CI)**
- Core evaluation plus rendering under **4 ms/frame** on a mid-range laptop.
- Editor input-to-pixel latency under **16 ms**.
- Runtime size under **200 KB gzipped**.
- More than a 10% regression in benchmark scenes fails the build.

### Infrastructure

The project is frontend only, with no backend.

| Need | Solution |
|---|---|
| Hosting the editor and docs | Static hosting (Cloudflare Pages: free, and it supports the COOP/COEP headers WASM threads need) |
| Autosave | IndexedDB / OPFS, plus `navigator.storage.persist()` |
| Project files | File System Access API, with download/upload as a fallback |
| Runtime distribution | npm, which also makes it available on jsDelivr/unpkg |
| Future share links | A Cloudflare Worker (free tier) for GitHub Gist sign-in |

Storage sits behind a small `ProjectStore` interface, so a backend can be added later without changing the editor.

---

## Tech stack

| Area | Choice |
|---|---|
| Engine | Rust, `wasm-bindgen`, `wasm-pack` |
| Geometry | `lyon` (tessellation), `kurbo` (curves), `rstar` (spatial index) |
| GPU | WebGL2 (`web-sys`/`glow`), WebGPU via `wgpu` later |
| Text (v1) | `rustybuzz` (shaping), `swash` / `ttf-parser` (outlines) |
| Editor UI | TypeScript, React, Vite |
| State machine graph editor | React Flow (or drawn by the engine) |
| Monorepo | Cargo workspace + pnpm workspace |
| Testing | `cargo test`, frame snapshot tests (render frame *t* → compare PNG), Playwright (Chrome, Firefox, Safari) |
| Hosting | Cloudflare Pages |

---

## Planned repository layout

```
ani_mate/
├── Cargo.toml                 # Rust workspace
├── package.json               # pnpm workspace root
├── pnpm-workspace.yaml
├── crates/
│   ├── format/                # file schema, encode/decode, migrations
│   ├── core/                  # scene graph, animation, state machine
│   ├── geometry/              # paths, bounds, hit-test, tessellation
│   ├── render/                # Renderer trait + canvas2d / webgl2 backends
│   ├── editor/                # editor document, commands, tools, undo
│   ├── runtime-wasm/          # wasm-bindgen bindings for the runtime
│   └── editor-wasm/           # wasm-bindgen bindings for the editor
├── packages/
│   ├── runtime/               # JS/TS API + scheduler (npm package)
│   ├── element/               # <ani-mate> web component
│   └── react/                 # React wrapper
├── apps/
│   ├── editor/                # editor web app (React + Vite)
│   └── docs/                  # docs and examples site
├── spec/                      # file format specification
├── fixtures/                  # test files + expected frame snapshots
└── benches/                   # benchmark scenes
```

---

## File format (draft)

During development the format is JSON; a compact binary encoding with the same schema follows in v1. The file is versioned from day one.

```jsonc
{
  "version": 1,
  "artboards": [{
    "id": "ab1", "name": "Button", "width": 200, "height": 80,
    "nodes": [
      { "id": "n1", "type": "group", "parent": null, "transform": { "x": 100, "y": 40 } },
      { "id": "n2", "type": "rect", "parent": "n1", "w": 180, "h": 60, "r": 12,
        "fills": [{ "type": "solid", "color": "#4F46E5" }] }
    ],
    "animations": [{
      "id": "a0", "name": "idle", "duration": 1, "fps": 60, "loop": "loop", "tracks": []
    }, {
      "id": "a1", "name": "hover", "duration": 0.3, "fps": 60, "loop": "oneShot",
      "tracks": [{ "node": "n2", "prop": "scaleX",
        "keys": [{ "t": 0, "v": 1, "ease": [0.4, 0, 0.2, 1] }, { "t": 0.3, "v": 1.05 }] }]
    }],
    "stateMachines": [{
      "id": "sm1", "name": "main",
      "inputs": [{ "name": "isHover", "type": "bool", "default": false }],
      "layers": [{
        "states": [
          { "id": "idle", "type": "animation", "animation": "a0" },
          { "id": "hover", "type": "animation", "animation": "a1" }
        ],
        "transitions": [{ "from": "idle", "to": "hover", "duration": 0.15,
          "conditions": [{ "input": "isHover", "op": "==", "value": true }] }]
      }],
      "listeners": [{ "target": "n2", "event": "pointerenter",
        "actions": [{ "setInput": "isHover", "value": true }] }]
    }]
  }],
  "assets": []
}
```

---

## Runtime API (draft)

```ts
import { AniMate } from "@ani-mate/runtime";

const anim = await AniMate.load({
  src: "/button.anim",
  canvas: document.querySelector("canvas")!,
  stateMachine: "main",
});

anim.setInput("isHover", true);
anim.fire("click");
anim.on("event", (e) => console.log(e.name));
anim.pause();
anim.destroy();
```

```html
<ani-mate src="/button.anim" state-machine="main"></ani-mate>
```

---

## Roadmap

| Phase | Goal | Deliverables | Status |
|---|---|---|---|
| **0. Foundations** | Toolchain and skeleton | Cargo and pnpm workspaces, WASM + WebGL2 "animated rectangle" prototype, CI, size check | ✅ Done |
| **1. Runtime** | Play hand-written files | `format` and `core` crates, keyframes, easing, loop modes, Canvas2D/WebGL2 renderers, scheduler, `<ani-mate>` element, 50-instance stress test | ✅ Done |
| **2. Minimal editor** | Draw and animate | Shapes, pen tool, clipping masks, inspector, layers panel, timeline, curve editor, undo/redo, SVG import, export | |
| **3. Interactivity** | State machines | Inputs, transitions, mixing, listeners, events, graph editor, React wrapper | |
| **4. Public 0.1** | Launch | Docs site, examples gallery, npm packages, performance pass, static SVG export | |
| **5. v1** | Stable | Binary format, layers and blend states, text, images, nested artboards, animated SVG export, PWA | |
| **6. Beyond** | Expand | WebGPU, worker rendering, conformance suite, native iOS/Android runtimes | |

---

## Development setup

Requirements:

- Rust (stable) with the `wasm32-unknown-unknown` target
- `wasm-pack`
- Node.js 22+ and pnpm
- Windows: Visual Studio Build Tools (MSVC)

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-pack --locked
pnpm install
```

### Common commands

| Command | What it does |
|---|---|
| `pnpm dev` | Debug WASM build, then the playground at http://localhost:5173 (animated rectangle prototype) |
| `pnpm build:wasm` | Release WASM build into `packages/runtime/wasm` |
| `pnpm dev:editor` | Debug editor WASM build, then the editor at http://localhost:5173/projects (`/projects/new?fixture=<name>` opens a file from `fixtures/` as a new project) |
| `pnpm build:editor-wasm` | Release editor WASM build into `apps/editor/wasm` |
| `pnpm size` | Checks the runtime against the 200 KB gzip budget and reports the editor WASM size (run after the WASM builds) |
| `pnpm typecheck` | TypeScript checks for all packages |
| `pnpm build` | Release WASM + build every package and app |
| `cargo test --workspace` | Rust unit tests |
| `cargo clippy --workspace --all-targets` | Rust lints (CI also lints the wasm crates with `--target wasm32-unknown-unknown`) |

Rust crates are named `animate-*` (for example `animate-core`), because a crate named `core` would clash with Rust's built-in `core` library. The playground lives in `apps/playground`, the editor in `apps/editor`.

---

## License

- Runtime, engine crates and file format specification: **MIT**
- Editor: **MIT** (or MPL-2.0, to be decided)
