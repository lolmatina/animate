# Phase 1 design: Runtime

Status: **implemented** (all milestones done, see section 8; open items in section 9). Goal of Phase 1 (from the README roadmap): play hand-written files in the browser.

This doc records the hard-to-change decisions for Phase 1 and the milestones to implement them. Decisions marked **Agreed** were discussed individually; decisions marked **Proposed** were approved with the doc as a whole. Changes made during implementation (measured sizes, budget, final trait) are recorded in the section they affect.

## Scope

In Phase 1:

- `animate-format`: JSON schema, parsing, validation, version migrations.
- `animate-core`: scene graph, keyframes, easing, loop modes, fit/alignment.
- `animate-geometry`: path building, bounds, tessellation.
- `animate-render`: the redesigned `Renderer` trait and the WebGL2 backend.
- `animate-render-canvas2d`: the Canvas2D backend (new crate).
- `runtime-wasm` + `@ani-mate/runtime`: the JS API and the shared scheduler.
- `@ani-mate/element`: the `<ani-mate>` web component.
- Fixtures, golden tests, pixel snapshots, and the 50-instance stress test.

### Deferred, with owner phase

These are deliberately out of Phase 1. Each has an owner phase so it is not forgotten.

| Item | Owner phase | Notes |
|---|---|---|
| State machines (inputs, transitions, listeners, events) | **Phase 3** | Not in the Phase 1 schema at all, not even as a reserved key. Phase 3 adds `stateMachines` together with a format version bump, which also exercises the migration path for real. |
| Clipping masks (path clip) | **Phase 2** | Moved to the Phase 2 roadmap row. Adding it later is additive (a new optional field), and the `Renderer` trait is internal, so `push_clip` can be added then. |
| React wrapper | Phase 3 | As in the roadmap. |
| 10% benchmark-regression rule (stored baselines) | **Phase 4** | Part of the performance pass. |
| Path morphing, trim path, dashes | v1 | Geometry stays static during playback in Phase 1. |
| Binary format | v1 | Same schema, different encoding. |

## 1. File format

### 1.1 Parsing and layers — Agreed

- `animate-format` holds `serde` types that mirror the JSON, and parses with `serde_json`.
- **Measured size (milestone 1)**, gzipped, on top of the 38 KB Phase 0 baseline. The original estimate of 10–15 KB was wrong:

  | Linked in | Δ gzip |
  |---|---|
  | `serde_json` into an untyped `Value` only | +10 KB |
  | `serde_json` into the derived schema | +41 KB |
  | plus the loader and `Instance` | +55 KB (total ≈ 94 KB) |

  Most of the cost is serde's derived deserializer code, not JSON parsing. Parsing into `Value` with hand-written mapping would have saved about 25 KB. **Decision: keep serde derive** for simpler code and line/column errors. `KeyValue` and `Ease` implement `Deserialize` by hand instead of `#[serde(untagged)]`, which saves about 2 KB. This leaves roughly 55 KB for `lyon`, both backends and the engine bindings, so milestone 2 must measure `lyon` before committing to it (section 4.5).
- Parsed types are never used directly at runtime. A load step in `animate-core` validates them and builds runtime structures (section 2).
- `animate-format` owns migrations. `animate-core` depends on `animate-format`.

### 1.2 IDs — Agreed

- String IDs in the file, unique within an artboard (nodes and animations share one namespace per artboard).
- At load, node IDs become dense `NodeId(u32)` indices. Strings are kept only for names used by the API (artboard and animation names).

### 1.3 Node order — Agreed

Nodes are listed in **strict pre-order (depth-first)**, the way a layers panel lists them: each parent is followed directly by its whole subtree.

- File order is also **paint order**: later nodes draw on top of earlier ones.
- Each subtree is a contiguous index range `[i, i + subtree_len)`. Layers use this now; clipping, hit-testing and culling will later.
- The loader checks, in one pass, that every `parent` is the nearest enclosing open subtree, and rejects the file with an error naming the node otherwise.

### 1.4 Versioning and migration — Agreed

- A top-level integer `version`. Phase 1 ships `version: 1`.
- Each bump adds one migration that rewrites the raw JSON tree (`serde_json::Value`) from N to N+1. Loading runs the chain, then deserializes into the current types.
- Files with a version newer than the runtime are rejected with a clear error (`"file version 3, runtime supports up to 2"`).
- Unknown keys are ignored (forward compatibility within a version); missing required keys are errors.

### 1.5 Units and conventions — Agreed

- Time in seconds (`f32`). `fps` is stored but only used by the editor for snapping.
- Rotation in degrees in the file (radians internally).
- Colors as `"#RRGGBB"` or `"#RRGGBBAA"`, straight (non-premultiplied) sRGB.

### 1.6 Node and paint schema — Proposed

These choices were not discussed yet. They match the README draft where the draft is specific.

**Common node fields**: `id`, `type`, `parent` (ID or `null`), `name` (optional), `opacity` (default 1), and `transform`:

```jsonc
"transform": { "x": 0, "y": 0, "rotation": 0, "scaleX": 1, "scaleY": 1, "originX": 0, "originY": 0 }
```

All fields are optional with the defaults shown. The local matrix is `T(x, y) · R(rotation) · S(scaleX, scaleY) · T(-originX, -originY)`, so rotation and scale happen around the origin point.

**Node types:**

| `type` | Fields | Geometry |
|---|---|---|
| `group` | none | none |
| `rect` | `w`, `h`, `r` (corner radius, default 0) | centered on the local origin, as in the README draft |
| `ellipse` | `w`, `h` | centered on the local origin |
| `path` | `vertices`, `closed`, `fillRule` (`"nonzero"` default, or `"evenodd"`) | as given |

*Changed in Phase 2: `vertices`/`closed` moved into `"contours": [{ "closed", "vertices" }]` (multi-contour paths), and shapes gained `"clip"`; see `phase-2-editor.md` §6.*

Path vertices (the pen-tool model: each vertex has optional handles relative to its position):

```jsonc
"vertices": [
  { "x": 0, "y": 0, "in": [-10, 0], "out": [10, 0] },
  { "x": 50, "y": 50 }
]
```

A segment between two vertices is a cubic Bézier if either side has a handle, otherwise a line. Whether a handle is mirrored or detached is editor-only state and is not needed by the runtime; the editor may store it in an extra optional field.

**Paints**: shapes (`rect`, `ellipse`, `path`) have `fills` and `strokes` arrays, drawn in array order (fills first, then strokes).

```jsonc
{ "type": "solid", "color": "#4F46E5" }
{ "type": "linear", "start": [0, 0], "end": [100, 0],
  "stops": [{ "offset": 0, "color": "#FF0000" }, { "offset": 1, "color": "#0000FF" }] }
{ "type": "radial", "center": [0, 0], "radius": 50, "stops": [ ... ] }
```

Gradient coordinates are in the shape's local space. A stroke is a paint plus `width`, `cap` (`butt`/`round`/`square`), `join` (`miter`/`round`/`bevel`) and `miterLimit` (default 4).

**Artboard**: `id`, `name`, `width`, `height`, `background` (optional color), `nodes`, `animations`.

### 1.7 Animatable properties — Proposed (follows the MVP table)

Track `prop` values in Phase 1:

| Property | Type | Applies to |
|---|---|---|
| `x`, `y`, `rotation`, `scaleX`, `scaleY`, `originX`, `originY` | number | any node |
| `opacity` | number | any node |
| `fills.N.color`, `strokes.N.color` | color | solid paints |
| `fills.N.stops.M.color`, `fills.N.stops.M.offset` (and `strokes.…`) | color / number | gradient paints |
| `strokes.N.width` | number | strokes |

Geometry (`w`, `h`, `r`, vertices) is not animatable in Phase 1. Unknown or mismatched properties are load errors.

## 2. Scene graph storage and dirty flags — Agreed

- **Template** (`Artboard`, immutable, shared via `Rc`): hierarchy, paint order, subtree lengths, geometry, paints, animations, baked easing tables. Fifty instances of one file share one template.
- **Instance** (mutable, struct-of-arrays indexed by `NodeId`): local transform components, opacity, current paint values, world matrices, world opacity, dirty bits, animation playback state (time, direction, per-track cursors).
- **Dirty propagation**: applying an animated value sets the node's `local_dirty` bit and marks the instance as needing a redraw. A single pre-order sweep recomputes a world matrix when the node or any ancestor is dirty (one "parent changed" flag carried down the subtree range). If nothing is dirty after evaluation, the instance does not render that frame.
- **No allocation per frame.** Instance arrays are sized at creation.

### Group opacity — Agreed: layer (isolated) semantics

Group `opacity` means **the group is drawn as one image**: children are drawn at full opacity into an offscreen layer, which is then composited at the group's opacity. This matches Figma, SVG and CSS, so imported and exported SVG keep their look.

Fast path: a layer is used only when it would change the result, which means world opacity < 1 **and** the group has two or more drawable descendants. Otherwise opacity is multiplied into the leaf paint (identical result, no offscreen surface). Shape opacity on a single shape with both a fill and a stroke also needs a layer when the fill and stroke overlap; Phase 1 treats a shape with more than one paint and opacity < 1 as needing a layer.

Layer bounds are the subtree's world-space bounding box (section 4.1), clamped to the canvas, rounded out to whole device pixels.

## 3. Keyframe evaluation — Agreed

### 3.1 Tracks and keys

A track is `{ "node", "prop", "keys" }`. In the template, keys are stored as separate arrays (times, values, interpolations). Value types are `f32` and `Color`.

```jsonc
{ "node": "n2", "prop": "scaleX",
  "keys": [{ "t": 0, "v": 1, "ease": [0.4, 0, 0.2, 1] }, { "t": 0.3, "v": 1.05 }] }
```

- `ease` sits on the key that **starts** a segment and controls the segment to the next key. The last key's `ease` is ignored.
- `"ease": "hold" | "linear" | [x1, y1, x2, y2]`, default `"linear"`.
- Bézier handles are **normalized per segment** (the CSS `cubic-bezier` model): `x1`, `x2` must be in [0, 1] (load error otherwise); `y1`, `y2` are unbounded so overshoot works.
- Before the first key, the first key's value holds. After the last key, the last value holds.
- Colors interpolate per channel in **straight-alpha sRGB**.

### 3.2 Easing solver — hybrid

At load, each unique Bézier curve gets an 11-sample table of `x(s)`. At evaluation, the table gives an initial guess for `s`, then 2–4 Newton-Raphson steps refine it, with bisection as a fallback where the slope is near zero. Exact to about 1e-6, around 15 floats per curve, no allocation. (This replaces the README's "baked lookup tables" wording.)

### 3.3 Cursors

Each instance keeps the current key index per track. Normal forward or backward playback finds the segment in O(1). Seeks and loop wraps fall back to binary search.

### 3.4 Loop modes

| `loop` | Behavior | Event |
|---|---|---|
| `"oneShot"` | Plays to the end, holds the last frame, stops and goes idle | `complete` |
| `"loop"` | Wraps to 0 | `loop` per wrap |
| `"pingPong"` | Reverses direction at each end | `loop` per reversal |

Large `dt` values are handled correctly: time wraps as many times as needed, but at most one `loop` event is emitted per tick to avoid floods.

## 4. Rendering

### 4.1 Geometry — Proposed details

- `animate-geometry` builds a path (from `rect`, `ellipse`, `path`) into a shared `PathData` (move/line/cubic/close commands) once at load. It also computes local bounds (stroke bounds expanded by half the stroke width, times the miter limit for miter joins).
- `lyon` tessellation lives here, behind functions the GL backend calls.
- Geometry is static in Phase 1, so every path is built and tessellated once per template and shared across instances. The exception is a stroke whose width is animated: its mesh is rebuilt only on frames where the width changes.

### 4.2 The `Renderer` trait — Agreed shape

`fill_rect` is removed. The trait becomes retained-mode for resources and immediate-mode for drawing:

As implemented in milestone 2:

```rust
trait Renderer {
    fn create_path(&mut self, path: &PathData) -> PathId;   // backend caches Path2D / meshes
    fn delete_path(&mut self, path: PathId);
    fn begin_frame(&mut self, width: u32, height: u32);     // cleared to transparent
    fn draw_path(&mut self, path: PathId, transform: &Mat2D, paint: &Paint,
                 stops: &[GradientStop], opacity: f32);     // stroke when paint.stroke is set
    fn push_layer(&mut self, bounds: Rect, opacity: f32);   // device pixels, whole numbers
    fn pop_layer(&mut self);
    fn end_frame(&mut self);
}
```

- Paths are handles (`PathId`), not an associated type, so backends own and mutate their caches. The fill rule lives in `PathData`; paints are `animate_core::Paint` with the gradient's stops passed alongside.
- `Scene` (in `animate-render`) owns one artboard's paths for one renderer and walks an instance in paint order, applying the layer rule from section 2. The artboard background is drawn as a rect under the view transform; the rest of the canvas stays transparent.
- Layer bounds are the subtree's paths' control-point bounds, expanded by the current stroke width (half width × miter limit for miter joins, × √2 for square caps) plus 1 px for anti-aliasing, transformed to device space and clamped to the surface.

### 4.3 WebGL2 backend (in `animate-render`) — Agreed

- Fills and strokes are `lyon` meshes in GPU buffers, tessellated on first draw and cached per path. The tolerance is 0.25 device pixels converted to local units with the draw's scale, and a mesh is rebuilt when a path is drawn more than twice as large as it was tessellated for (so fit-to-canvas and scale animations stay smooth). Stroke meshes are cached per stroke style; an animated width reuses one entry's buffers.
- Strokes use the stencil buffer so overlapping stroke triangles blend once, like Canvas2D: each stroke draw gets a fresh reference (1–255) and only touches pixels not yet marked with it. After 255 strokes, all active targets' stencils are cleared.
- Anti-aliasing via `antialias: true` (MSAA) on the default framebuffer; the context is created with `stencil: true`. Layers render into multisampled color + stencil renderbuffers (up to 4 samples), are resolved with `blitFramebuffer`, then composited as textured quads.
- Gradients: a fragment shader samples a 256×1 ramp texture. Ramps are cached by stop contents; a ramp not used in the current frame is recycled for new stops, so animated gradients update one texture in place. Ramp colors interpolate in straight alpha (like keyframes) and are premultiplied per texel.
- Premultiplied alpha blending (`ONE, ONE_MINUS_SRC_ALPHA`), as in Phase 0.
- Offscreen surfaces are frame-sized and pooled per nesting depth; drawing, resolve and compositing are clipped to the layer's bounds with the scissor test.

### 4.4 Canvas2D backend (new crate `animate-render-canvas2d`) — Agreed

- A separate crate that depends on `web-sys`, used by `runtime-wasm` (and later `editor-wasm` if needed). `animate-render` stays free of browser dependencies.
- Paths are cached `Path2D` objects. Each draw is `setTransform` + `fillStyle`/`strokeStyle` + `fill`/`stroke`.
- Color strings and `CanvasGradient` objects are cached per paint and rebuilt only when animated values change, so frames do not format strings.
- Layers: a pooled offscreen canvas, drawn into, then composited with `globalAlpha` + `drawImage`.
- If the stress test shows that per-call boundary crossings dominate, a later option is a command buffer interpreted in JS. That change does not affect the format or the trait.

Settled in milestone 3:

- **Style cache keyed by value** (no trait change), like the GL ramp cache: colors by their RGBA8 value (as `#rrggbbaa` JS strings), gradients by geometry + stops. An entry not used in the current frame is recycled for a new value, so the cache never grows beyond the number of distinct styles used in a single frame. Styles are set through a small custom `fillStyle`/`strokeStyle` binding that takes the cached `JsValue`, so no string is copied into JS per draw.
- **Per-context state cache**: each context remembers its last transform, `globalAlpha`, style and line settings, and skips setters whose value has not changed. The main canvas's state is treated as unknown at the start of every frame, because the host may have resized it (which resets it).
- **Layer surfaces**: detached `<canvas>` elements, frame-sized and pooled per nesting depth (as in GL). Push clears only the layer bounds; pop copies only the bounds' rectangle 1:1 with `drawImage`, which also clips.
- **Opacity** goes into `globalAlpha` for every paint, so changing only opacity never rebuilds a style.
- **Parity with GL**: degenerate gradients (linear with start = end, radial with radius ≤ 0) are painted as the solid color GL produces (t = 0 and t = 1 respectively) instead of Canvas2D's "paint nothing". Gradient offsets are clamped to [0, 1] (`addColorStop` throws outside). Stop interpolation is shared through `animate_render::gradient_color`. Chromium's Canvas2D interpolates stops in straight alpha, like our GL ramp (checked: red → transparent black has a midpoint of `rgba(126, 0, 0, 0.5)`); Firefox and Safari are checked in milestone 6.
- **Native builds**: the crate is `#![cfg(target_arch = "wasm32")]`, like `runtime-wasm`, and is part of the wasm32 clippy step. It has no native unit tests; it is checked in the browser against the GL backend.
- **Measured size:** +6 KB gzipped (runtime total about 144 KB of 200 KB).
- **Browser check** (headless Chromium, both backends at the same fake-clock times, DPR 1 and 2, with a mid-run resize): every fixture matches GL except at anti-aliased edges (at most 0.37% of pixels differ by more than 16/255; mean difference below 0.3/255).

The dependency direction in CLAUDE.md gains one row: `format`, `core` ← `geometry` ← `render`, `render-canvas2d` ← `runtime-wasm`.

### 4.5 Backend choice and size — Agreed

- Canvas2D is the default; WebGL2 is opt-in (`renderer: "webgl2"`). Browsers limit WebGL contexts to about 16 per page; the docs say so.
- Both backends ship in the one runtime wasm file.
- **Measured size (milestone 2):** `lyon` fill + stroke tessellation adds about 42 KB gzipped on its own; together with the JSON loader the total is about 125 KB before any rendering code. The alternative was our own flattening, stroker and stencil-then-cover (estimated +5–10 KB). **Decision: keep `lyon` and raise the runtime budget from 150 KB to 200 KB gzipped.**

## 5. JS runtime API and scheduler — Agreed

### 5.1 API

```ts
import { AniMate } from "@ani-mate/runtime";

const anim = await AniMate.load({
  src: "/button.anim",          // or data: string | object
  canvas,
  artboard: "Button",           // optional, default first artboard
  animation: "idle",            // optional, default first animation
  autoplay: true,
  renderer: "canvas2d",         // or "webgl2"
  fit: "contain",               // "contain" | "cover" | "fill" | "none"
  alignment: "center",          // 9 positions: "topLeft" ... "bottomRight"
  ignoreReducedMotion: false,
});

anim.play(name?);   // switch animation and/or resume
anim.pause();
anim.stop();        // pause and seek to 0
anim.seek(t);       // seconds
anim.on("complete" | "loop", cb);  // returns an unsubscribe function
anim.resize();      // force a size re-read (normally automatic)
anim.destroy();
```

State machine options from the README draft (`stateMachine`, `setInput`, `fire`) are **Phase 3** and are not part of the Phase 1 API.

Settled in milestone 4:

- **Loading is signaled by the promise only.** `AniMate.load` resolves once frame 0 is drawn and rejects on any error (fetch failure or HTTP error, invalid file, unknown artboard, animation, fit or alignment, both or neither of `src`/`data`). `on()` takes only `"complete"` and `"loop"`; the `<ani-mate>` element dispatches its DOM `load`/`error` from the promise.
- **Read-only getters** beyond the draft: `renderer` (the backend in use after any fallback), `animations` (names) and `animation` (current name). The playground needs them. Milestone 5 adds `artboardSize` and `setLayout(fit, alignment)` for the element (section 6).
- `play(name)` switches only when `name` is not the current animation (otherwise it resumes); unknown names throw. Methods after `destroy()` do nothing; `destroy()` is idempotent.
- **`renderer: "webgl2"` falls back to Canvas2D** with one console warning per page when WebGL2 is unavailable. A failed `getContext("webgl2")` leaves the canvas free for `"2d"`. `destroy()` calls `WEBGL_lose_context.loseContext()` so the context slot (about 16 per page) is freed at once.
- **Unsized canvases are pinned.** A canvas whose layout size follows its `width`/`height` attributes would grow on every resize. On its first layout, the runtime changes the attributes by different factors per axis and checks whether the layout follows. If both axes follow, it sets inline `style.width/height` to the artboard size (CSS px); if one axis follows, it pins that axis to the artboard's aspect ratio. CSS-sized canvases are never touched.
- **Canvas sizing:** backing store = CSS content size × `devicePixelRatio`, rounded. `devicePixelContentBoxSize` is used when it agrees with that within 1 px (exact snapping); it is ignored otherwise, because Chromium's DPR emulation reports CSS pixels there. After a resize, the instance is redrawn synchronously in the ResizeObserver callback, so a cleared canvas is never shown.
- **Fit `"none"`** draws one artboard unit per CSS pixel. Fit and alignment are `animate_core::fit_transform` (alignment is a point in [-1, 1]²).
- **Engine boundary:** `create_instance` takes the canvas and renderer name; each instance owns its renderer and `Scene` (sharing paths across instances waits for the stress test). `tick(dt)` returns the number of on-screen instances still playing; at 0 the rAF loop stops and the next frame starts from `dt = 0`. Events come from `take_events()` as `[instance, kind]` pairs. Off-screen instances are skipped entirely and resume where they paused.
- **`prefers-reduced-motion`** is read once at load.
- **Diagnostics:** `@ani-mate/runtime/debug` exports `onTick(cb)` with the tick's CPU time and the instance, active and playing counts. It is not part of the main API, and the playground HUD and the milestone 6 stress test use it.
- **Measured size:** +4.8 KB gzipped (runtime total about 149 KB of 200 KB).
- **Browser check** (headless Chromium): 37 behavior checks pass. They cover frame 0 at resolve, DPR backing size, events and unsubscribe, the idle loop stop and restart, off-screen pause and resume, reduced motion, unsized canvas pinning (bare, width-only, CSS-sized), exact fit/alignment extents, every rejection path, `src` loading, destroy, and the WebGL2 fallback (`--disable-3d-apis`). The Canvas2D vs WebGL2 fixture comparison is unchanged from milestone 3. As a data point only, 50 Canvas2D instances took a median tick of 0.7 ms (p95 2–5 ms) on SwiftShader.

### 5.2 Engine in WASM

- One wasm module and one `Engine` per page, initialized lazily on the first `load`.
- Templates are cached by URL (and by object identity for `data`), so 50 instances of one file parse once. A template is freed when its last instance is destroyed.
- JS holds plain `u32` handles. The wasm boundary is coarse: `load_file`, `create_instance`, `destroy_instance`, setters for play state, and **one `tick(dt)` per frame** that advances and renders every active instance.
- `tick` returns events as a compact array (`[instanceId, kind, ...]`), which JS dispatches.
- Fit and alignment are computed in `animate-core` as a `Mat2D`, so native runtimes can reuse them.

### 5.3 Scheduler

- One `requestAnimationFrame` loop in JS for all instances.
- **Off-screen**: one shared `IntersectionObserver` marks instances inactive; inactive instances neither advance nor render. They resume where they paused.
- **Hidden tab**: rAF stops by itself. On `visibilitychange` back to visible, the next `dt` is reset to 0 so there is no time jump. `dt` is also clamped (100 ms) to absorb long frames.
- **Idle**: when no instance is playing and none needs a redraw (after load, seek, resize), the rAF loop stops completely and restarts on demand.
- **Canvas sizing**: one shared `ResizeObserver`. Backing store = CSS size × `devicePixelRatio`, also re-read when DPR changes (`matchMedia` on resolution).
- **`prefers-reduced-motion`**: autoplay is disabled and frame 0 is rendered. An explicit `play()` still plays. `ignoreReducedMotion: true` opts out.

## 6. `<ani-mate>` element — Agreed

```html
<ani-mate src="/button.anim" animation="hover" fit="contain" renderer="canvas2d"></ani-mate>
```

- Attributes `src`, `artboard`, `animation`, `autoplay` (boolean, default on), `renderer`, `fit`, `alignment`, `ignore-reduced-motion`, each mirrored as a property.
- `.instance` exposes the JS API object (or `null` before load).
- Shadow DOM with one `<canvas>` filling the host. Default `display: block` and an `aspect-ratio` taken from the artboard once loaded; CSS on the host overrides both.
- DOM events: `load`, `error`, `complete`, `loop` (`CustomEvent`s).
- Changing `src` destroys and reloads; changing `animation` calls `play(name)`; disconnecting destroys the instance; reconnecting loads again.
- `import "@ani-mate/element"` registers the element, guarded against double registration.

Settled in milestone 5:

- **`autoplay` is on unless its value is `"false"`** (`<ani-mate autoplay="false">`), matching the JS option. The `.autoplay` property is a boolean: `false` sets `autoplay="false"`, `true` removes the attribute. It is read at load.
- **Live attributes:** `fit` and `alignment` apply without restarting, through the new `AniMate.setLayout(fit, alignment)`. `animation` calls `play(name)`. `src`, `artboard`, `renderer` and `ignore-reduced-motion` reload. A change made while a load is in flight reloads too (the file is cached).
- **Reloads** are batched per task (a microtask), so several attribute changes cause one load. They load into a fresh canvas stacked above the current one, which stays visible until the new frame 0 is drawn, so there is no blank flash. A load superseded by a newer one is destroyed when it finishes. A failed reload removes the old instance too, so the element reflects its current `src`.
- **Disconnect** destroys in a microtask, and only if the element is still disconnected. Moving an element (remove and insert in one task, as list reorders do) keeps it playing.
- **Sizing:** `:host { display: block; position: relative }`, and the canvas is absolutely positioned to fill the host, so it never sizes the host. The default `aspect-ratio` comes from a per-element constructable stylesheet (`:host { aspect-ratio: w / h }`), which page CSS on the element overrides. Before the first load the host has no aspect ratio, so its height is 0 unless CSS gives it one. Removing `src` clears the aspect ratio.
- **Events:** `load`, `error` (`detail` = the error), `complete` and `loop` are non-bubbling `CustomEvent`s, like native `load`/`error`, so `onload`/`onerror` handlers work. Errors from live attribute changes (an unknown `animation`) are reported as `error` events rather than thrown. `AniMateElementEventMap` types the listeners.
- **SSR-safe import:** the module can be imported where `HTMLElement` does not exist; it only defines the element when `customElements` exists.
- **Runtime additions for the element:** `AniMate.artboardSize` (for the aspect ratio) and `AniMate.setLayout`.
- **Browser check** (headless Chromium): 25 element checks pass. They cover the load event and instance, artboard aspect and DPR backing size, author CSS overriding size, `autoplay="false"` and its property, live fit/alignment/animation, an unknown animation reported as `error`, reload batching with the old frame kept during load, a renderer switch, rapid `src` races, error events and cleanup, move vs remove vs reconnect, removing `src`, `complete`/`loop` and `onload`, reduced motion with `ignore-reduced-motion`, and double import. The playground's new `elements.html` (one `<ani-mate>` per fixture, with live renderer and fit pickers) renders every fixture with both backends and logs nothing to the console.

## 7. Testing and budgets — Agreed

- **Fixtures**: hand-written JSON files in `fixtures/` covering each node type, paint type, ease type, loop mode, nested transforms with origins, group opacity (layer and fast path), and invalid files (bad order, unknown property, future version).
- **Golden evaluation tests** (Rust, native, part of `cargo test`): evaluate a fixture at listed times and dump resolved properties plus the draw-command list as text, compared with checked-in `.golden` files. A small test-only recording `Renderer` produces the command list.
- **Unit tests**: easing solver against known values, cursor behavior across seeks and wraps, loop modes, migrations, loader validation errors.
- **Pixel snapshots**: Playwright in headless Chromium renders fixtures at fixed times with both backends and compares PNGs with a tolerance. Firefox and Safari come later.
- **50-instance stress test**: Playwright page with 50 instances (several fixtures, including many simultaneous group fades). It records the CPU time of `tick` with `performance.now()` over a fixed number of frames. **CI logs the median and p95 on every run and fails only above 8 ms.** The strict 4 ms budget is checked locally and by a native benchmark of evaluation. GPU time is not measured.
- **Size budget**: 200 KB gzipped (raised from 150 KB, see section 4.5), enforced by `pnpm size`.
- **Regression rule** (10% vs stored baselines): Phase 4.

Settled in milestone 6:

- **Where:** `tests/browser` (`@ani-mate/browser-tests`), using `@playwright/test` 1.65.1 against a production build (release wasm) of two test pages, served by `vite preview`. `pnpm --filter @ani-mate/browser-tests test` runs everything locally; `test:update` rewrites baselines.
- **Snapshots:** every fixture animation at t = 0, d/2 and d (a file without animations once), with both backends, drawn at 2× artboard size. The page loads with `autoplay: false` and uses `seek(t)`, so no fake clock is needed. That is 58 PNGs, 146 KB per OS.
- **Per-OS baselines** (`<name>-<os>.png`) with a tight tolerance (`threshold: 0.05`, `maxDiffPixels: 0`); repeated local runs match exactly. Only the **Windows set** is committed (see section 9). In CI, an OS without baselines skips the comparison instead of failing; the parity and stress tests still run there. The CI job runs inside `mcr.microsoft.com/playwright:v1.65.1-noble`, so a Linux set made from that image will match CI's renderer.
- **Backend parity** is a test too, independent of baselines: per frame, Canvas2D and WebGL2 may differ only at edges (at most 0.5% of pixels above 16/255, mean difference at most 1/255). Page errors and console warnings fail a test, except Chrome's known WebGL messages (section 9).
- **Stress test:** 50 Canvas2D instances on screen (25 looping group fades with layers on every frame, from `tests/browser/stress/fades.json`; 25 looping fixtures). 60 warm-up ticks, then 300 measured with `onTick`. It logs the median, p95 and max, and **fails if the median or the p95 exceeds 8 ms**. Locally, a median or p95 above 4 ms prints a warning. It runs alone, after the snapshots (a separate Playwright project, a separate CI step).
- **Stress test browser flags:** the stress project uses default headless flags, not SwiftShader. With SwiftShader, Canvas2D is rasterized by a CPU-emulated GPU process competing for the same cores, and ticks wait on it. Measured (3 runs each): SwiftShader median 2.7–4.9 ms, p95 3.6–**21.8** ms; default headless median 2.9–3.0 ms, p95 4.0–5.7 ms, never above 8 ms. The snapshots keep SwiftShader for WebGL2.
- **Measured:** browser stress median 2.6–3.2 ms, p95 3.4–5.4 ms on this machine. **Native evaluation benchmark** (`cargo run --release -p animate-core --example bench`, local only, same 50-instance mix without rendering): median 12.5 µs, p95 15 µs per tick, so the browser tick is almost entirely rendering.
- **CI:** the `web` job uploads the release wasm as an artifact. A new `browser` job (in the Playwright image) downloads it, builds the test pages, and runs the snapshots and the stress test as separate steps. On failure it uploads `test-results` and the HTML report (diff images).

## 8. Milestones

Each milestone ends with all CI checks green.

1. ✅ **Format and evaluation** (commit `0cd5987`). `animate-format` (schema, parse, validation, migration chain with a test-only chain), `animate-core` template + instance + keyframes + easing + loop modes, golden tests, first fixtures. Measured serde size (section 1.1).
2. ✅ **Geometry and WebGL2** (commit `2f829ee`). `animate-geometry` (paths, bounds, lyon), redesigned `Renderer` trait, WebGL2 backend with layers and gradients, draw-command goldens. Measured lyon size and raised the budget (section 4.5). Playground renders fixtures through an interim `Player`.
3. ✅ **Canvas2D.** `animate-render-canvas2d` with layers and gradients (section 4.4). The interim `Player` takes a renderer name; the playground toggles backends (`#fixture/webgl2` in the URL hash, Canvas2D by default).
4. ✅ **Runtime API and scheduler.** Replace the interim `Player` with the `Engine` bindings; `@ani-mate/runtime` with `AniMate.load`, the scheduler, observers, reduced motion, fit/alignment (section 5). The playground uses `AniMate.load` and gains fit and alignment pickers.
5. ✅ **`<ani-mate>` element.** `@ani-mate/element` (section 6). The playground gains `elements.html`, a grid with one element per fixture.
6. ✅ **Pixel snapshots and stress test.** Playwright setup, snapshot fixtures, 50-instance page, CI wiring, native evaluation benchmark (section 7). Updated the README roadmap Status and CLAUDE.md. The Linux baselines are deferred (section 9).

## 9. Open items

- **Intermittent Chrome warning on WebGL2 layers** (found in milestone 2): `GL_INVALID_OPERATION: glBlitFramebuffer: Blit feedback loop: the read and draw framebuffers are the same`, at most once per page load, only on fixtures that use layers (`group-opacity`), and not on every load. Ruled out so far: our own calls (with `getError()` checked after every WebGL call, about 30k calls per run, nothing fails and the warning never appears; every layer blit binds READ = multisampled framebuffer and DRAW = resolve framebuffer, which differ); page teardown (it also fires during steady rendering without reloads); a second browser tab. Rendered frames are correct (exact pixel checks on nested layers pass). Working hypothesis, unproven: a Chrome-internal blit on the canvas (presentation or readback) racing with our layer work. **Milestone 3:** it is specific to the WebGL2 backend. With the same layer fixture and real-time rendering it appeared once in 10 WebGL2 loads and never in 16 Canvas2D loads. Since Canvas2D is the default backend, this no longer blocks anything. **Milestone 4:** it also occurs on a fixture with no layers (`loop-modes`, 1 in 10 runs), where our code never calls `blitFramebuffer` (only `pop_layer` does). It occurs in 5 of 10 runs when the instance is destroyed (`loseContext()`). So it comes from Chrome's own handling of the WebGL canvas, not from our calls. **Milestone 6:** the WebGL2 snapshots show no visible effect (repeated runs match their baselines exactly). The snapshot tests ignore this message; it stays open only in case a future Chrome turns it into a visible bug.
- **Linux snapshot baselines are not committed** (milestone 6, deferred by decision). CI skips the baseline comparison on Linux, while backend parity and the stress test run there. To add them: start Docker, run `mcr.microsoft.com/playwright:v1.65.1-noble` with `npx playwright run-server --port 3000 --host 0.0.0.0`, then from Windows run `test:update` with `PW_WS_ENDPOINT=ws://localhost:3000/` and `SNAPSHOT_PLATFORM=linux`. The alternative is to take the PNGs a CI run writes into its `browser-test-results` artifact after removing the skip.
- **The strict 4 ms budget is met by the median, not always by p95** (milestone 6): locally, median 2.6–3.2 ms and p95 3.4–5.7 ms in the stress test. Evaluation is 15 µs at p95, so rendering (Canvas2D calls) is the cost. This is for the Phase 4 performance pass; the options noted in section 4.4 (sharing `Path2D`s across instances, a JS command buffer) apply.
- **WebGL context loss is not handled** (found in milestone 4): after `webglcontextlost`, a WebGL2 instance stops drawing until it is reloaded. Options for later: restore the context and re-upload cached meshes and ramps on `webglcontextrestored`, or fall back to Canvas2D on a fresh canvas.
