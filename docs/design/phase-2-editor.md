# Phase 2 design: Minimal editor

Status: **approved; milestones 1–2 done** (section 10). Goal of Phase 2 (from the README roadmap): draw and animate in a browser editor, and export files the Phase 1 runtime plays.

This doc records the hard-to-change decisions for Phase 2 and the milestones to implement them. Decisions marked **Agreed** were discussed one by one before the doc was written. Decisions marked **Proposed** are details that follow from them and are approved with the doc as a whole. As in Phase 1, when implementation changes a decision (sizes, timings), the change is recorded in the section it affects.

## Scope — Agreed

In Phase 2:

| Area | Items |
|---|---|
| Roadmap row | Shapes (rectangle with corner radius, ellipse), pen tool and path editing, clipping masks, inspector, layers panel, timeline, curve editor, undo/redo, SVG import, export (runtime JSON) |
| Design table | Multiple artboards per file (on one infinite canvas, section 5.1), groups and hierarchy, fills and strokes (solid, linear, radial), stroke settings, opacity |
| Animate table | Multiple timelines per artboard; duration, fps, loop modes; keyframes on every Phase 1 animatable property; hold, linear and cubic Bézier interpolation; curve editor; scrubbing and playback preview |
| Editor platform | Undo/redo, autosave to the browser, open/save project files, keyboard shortcuts (core set), snapping (basic set plus guides), rulers and guides |
| Format | Clipping masks and multi-contour paths (section 6) |

### Deferred, with owner phase

| Item | Owner phase | Notes |
|---|---|---|
| Static SVG export | Phase 4 | As in the roadmap. |
| State machine editor, React wrapper | Phase 3 | As in the roadmap. |
| WebGL context loss (runtime and editor) | Later (Phase 4 performance pass at the latest) | Phase 1 open item, deliberately left. Until then the editor shows a "graphics context lost, reload" message; autosave means no work is lost (section 9). |
| Linux snapshot baselines | Later | Phase 1 open item. Clipping snapshots get Windows baselines only, like the rest. |
| Stress-test p95 above 4 ms | Phase 4 | Phase 1 open item. `push_clip` must not make it worse (section 6.3). |
| Pan/zoom cached render target, Worker/OffscreenCanvas rendering | Phase 4 / Phase 6 | Only if the section 8 budgets are missed without them. |
| Shortcut editor, onion skinning, work area, path morphing | v1 | |
| wgpu / WebGPU renderer | Later | Section 5.1. |

## 1. Editor document model — Agreed: own model, projected

`animate-editor` owns a mutable document. It does not edit `animate-format` types directly, and it does not make `animate-core` mutable.

### 1.1 Document

- **Tree with stable keys.** Artboards, nodes, animations, tracks and keys live in generational slot maps and are referenced by stable keys (`NodeKey`, `KeyId`, ...) that survive reorders, deletes and undo. Each node stores its `children: Vec<NodeKey>` in paint order; there is no pre-order array in the document (inserts and reorders would shift indices).
- **String IDs** from the file are kept as each node's `id` and written back unchanged. New nodes get a short ID unique within their artboard (`n` + base-36 counter). IDs are never shown as names; `name` is separate and editable.
- **Base values** (the setup pose) are stored on the node: transform, opacity, geometry, paints. **Tracks** reference nodes by `NodeKey` and properties by a typed `PropPath` (the Phase 1 property paths, section 1.7 of the Phase 1 doc). Key times are seconds, as in the file.
- **Editor-only data** lives next to the runtime data: per node `hidden`, `locked`, `expanded`; per vertex the handle mode (`corner`, `mirrored`, `asymmetric`, `detached`); per artboard its position on the infinite canvas and its guides; per file the view (camera) and the active artboard and animation. Section 7.3 says how it is saved.

### 1.2 Projection into `animate-core`

The preview uses the runtime's own evaluation and rendering ("one engine everywhere"). For every artboard, a **projection** holds an `animate_core::Artboard` (built directly from the document, not through JSON), an `Instance`, a `NodeKey → NodeId` map, and (in `editor-wasm`) a `Scene`.

| Edit | Projection update |
|---|---|
| Base value (transform, opacity, paint color, gradient stop, stroke width) | Patched in place in the template and the instance. Small editor-facing setters are added to `animate-core` (Proposed: `Instance::set_base_prop` / `set_base_paint`). LTO removes them from the runtime build; `pnpm size` checks. |
| Geometry (`w`, `h`, `r`, contours) | That node's `PathData` is rebuilt and replaced in the `Scene` (new `Scene::replace_path`); nothing else is rebuilt. |
| Structure (insert, delete, reorder, reparent, clip on/off) | Template, instance and `Scene` are rebuilt for that artboard. Paths are reused from a cache keyed by `NodeKey` and a geometry revision, so nothing is re-tessellated. |
| Keys and tracks | The template's `animations` are rebuilt and the instance is recreated at the playhead time. |

Hidden nodes are left out of the projection and out of export (section 7.2), so what you see is what you export.

### 1.3 Settled in milestone 2

- **Never removed.** Slot maps (`slotmap` crate) hold artboards, nodes and animations; deleting only **detaches** an item (`attached = false`, out of its parent's list) and undo attaches it again. So keys held by tracks, selection and history stay valid without a remove/re-insert op. A node's subtree stays intact while it is detached. Detached items are never saved, exported or projected; nothing frees them yet (they cost memory only for what was deleted in a session).
- **Colors are `Rgba8`** (8 bits per channel), the file's precision, so colors round-trip exactly and compare exactly. Keyframe IDs are `KeyId(u64)` from a document counter.
- **Projection rebuilds go through the export path:** document → `animate_format` types (hidden nodes left out) → `animate_core::load`. The loader is the only validator of structure, and export and projection cannot disagree. Value and geometry edits patch the template through two small `animate-core` additions, `Instance::artboard_mut` (`Rc::make_mut`) and `Instance::refresh` (re-read base values, re-apply the animation at the current time); `Instance` derives nothing new and the runtime's size is unchanged (LTO drops them). Commands check values with the loader's rules, because patches skip the loader.
- **How `SetNode` is classified:** a change of ID, `hidden`, `clip`, geometry kind, or paint layout (count, kind or stop count of fills and strokes) is structural (rebuild); a change of geometry values patches that node's shape and reports it in `Projection::take_geometry_changes` (the renderer rebuilds that path in milestone 3); transform, opacity and paint values patch in place; name, `locked` and `expanded` touch nothing.
- **Every edit is checked by loading.** If an edit's result fails to load (for example, removing a fill that a track animates), the transaction is rolled back and the error returned (`EditError::Load`, with the runtime's message); a failed gesture update keeps the previous update.
- **Change sets** are computed per step and used twice: to sync the projections (so pending changes are never re-applied) and merged into what the host takes with `take_changes`. They use document keys; the wasm boundary maps them to the string IDs of section 3 in milestone 3.
- **Dirty state** compares the newest undoable transaction's serial with the one at the last save; dropping the saved state off the 500-step history makes the document dirty for good.
- **Measured** (native, release, `cargo run --release -p animate-editor --example bench`, 1,000 nodes and 300 tracks): open 5.6 ms, value or geometry edit 0.03 ms, gesture update 0.03 ms, structural edit (rebuild) 1.5 ms, undo + redo 0.06 ms, save 3.3 ms, export with load check 4.7 ms (medians). Wasm will be slower; milestone 9 measures in the browser.

### 1.4 Design and Animate modes — Agreed

- **Design mode** edits base values.
- **Animate mode** is entered by selecting a timeline. Every change to an animatable property creates or updates the key at the playhead (and creates the track if needed). The canvas shows the animation evaluated at the playhead.
- In Animate mode, changes to non-animatable properties (`w`, `h`, `r`, contours, structure) are blocked with a hint in the status bar to switch to Design mode. (Proposed: structure edits such as delete, group and reorder are blocked too, so a timeline can't silently lose tracks while you animate.)
- Mode, current animation and playhead time are editor state, not document state, and are not undoable.

## 2. Commands, undo/redo and selection — Agreed: ops with inverses

### 2.1 Ops and transactions

- Every edit is a **transaction** of primitive **ops**: set field, insert node subtree, remove node subtree, move node, set contour, insert/remove/set paint or stop, insert/remove/set key, insert/remove track, insert/remove/set animation, artboard and guide ops.
- Applying an op returns its **inverse** (removing a subtree stores the subtree). A transaction keeps its ops and their inverses, plus the selection before and after.
- **Commands** are the high-level edits (group, align, make clip, paste, import SVG...). A command is a function that emits ops into a transaction. Only ops touch the document, so undo, change sets (section 3) and autosave all see one stream.
- **Gestures** (drag, rotate, number scrubbing, playhead-relative key drags) are one live transaction: `begin(label)`, then `update(...)` replaces its ops (inverses are applied first, then the new ops), then `commit` or `cancel` (Esc). One drag is one undo step.
- **History**: an undo stack and a redo stack; a new commit clears redo. Proposed limit: 500 transactions.
- Deleting a node also removes its tracks in the same transaction.

### 2.2 Selection

- Selection is editor state: selected nodes (ordered), and in path-edit mode selected vertices and handles, and in the timeline selected keys (by `KeyId`, so it survives time drags that reorder keys).
- A selection change alone is not an undo step. Undo and redo restore the selection stored with the transaction, and switch the active artboard if the edit was in another one.

### 2.3 Tests

- Unit tests per op: apply then inverse gives back an equal document.
- A randomized test (seeded, dev-only `proptest`) runs long random op and command sequences, undoes all of them, checks the document is equal to the start, redoes all, and checks it is equal to the end.

As implemented in milestone 2 (`crates/editor/tests`): "equal" compares saved project files. The randomized test mixes commands, gestures (committed and cancelled), undo, redo and animation switches, and after every step checks that each incrementally patched projection equals one built from scratch, and that a refused edit left the project file unchanged; a deterministic run checks that every kind of step mostly succeeds, so the test is not mostly exercising rollbacks. Gestures take `begin`/`update`/`commit`/`cancel`; an update re-runs its edit from the state before the gesture.

## 3. Editor ↔ wasm boundary — Agreed: tools in Rust, JSON in, change sets out

- **Tools live in Rust** (`animate-editor`): select/move/resize/rotate, marquee, rectangle, ellipse, pen, path edit, hand/zoom, guide drag, and the timeline and curve-editor interactions. The canvas element's pointer events (with `getCoalescedEvents()`), wheel events and modifier keys go straight to Rust. Input-to-pixel never waits on React.
- **Panels send commands as JSON** in batches: `editor.apply(commands)` runs them as one transaction. JSON is serialized with `serde_json` on the Rust side and `JSON.parse` on the JS side, one string per call. The editor wasm has no hard size budget (section 8).
- **Every call returns a change set**, also delivered for tool and playback changes:

  ```ts
  type ChangeSet = {
    structure: string[];   // artboard IDs whose node tree changed
    nodes: string[];       // "artboardId/nodeId" whose values changed
    animations: string[];  // animations whose tracks or keys changed
    selection: boolean; time: boolean; mode: boolean;
    history: boolean;      // undo/redo availability
    view: boolean;         // camera, guides
    dirty: boolean;        // document changed since last save
  };
  ```

- **Panels query only what they show** (`editor.node(id)`, `editor.selectionSummary()`, `editor.tracks(animationId)`...) and subscribe by topic through a small store with `useSyncExternalStore`. Nothing in React re-renders every frame; the playhead time display is updated through a ref, not React state.
- **Time is driven by JS**, as in the runtime: the editor app owns one `requestAnimationFrame` loop that calls `editor.frame(dt)`. It advances playback, renders the canvas, timeline and curve editor if they are dirty, and stops when idle.
- **Keyboard shortcuts** are handled in TS (a registry in `features/`) and turn into commands; tools read modifiers from pointer events.

## 4. Crates and dependencies — Proposed

- `animate-editor` (native, testable): document, ops, history, selection, tools, snapping (`rstar` R-tree), projection, open/save/export serialization, SVG import (`usvg`), and **display lists** for the overlay, rulers, timeline and curve editor (section 5). Depends on `animate-format` (with feature `editor`), `animate-core`, `animate-geometry`.
- `animate-editor-wasm` (`#![cfg(target_arch = "wasm32")]` like `runtime-wasm`): bindings, the WebGL2 canvas through `animate-render` (`Scene`, `GlRenderer`), the Canvas2D parity preview through `animate-render-canvas2d`, and replaying the display lists on Canvas2D. Its `wasm-opt` flags are copied from `runtime-wasm`.
- The dependency direction in CLAUDE.md gains: `format`, `core`, `geometry` ← `editor` ← `editor-wasm`; `render`, `render-canvas2d` ← `editor-wasm`. The runtime still never depends on the editor.
- `animate-format` gets a feature `editor`. It adds `Serialize` derives and the editor extension fields (section 7.3). `runtime-wasm` never enables it; `wasm-pack` builds the runtime crate alone, so the feature does not unify into it, and `pnpm size` confirms.

## 5. Rendering

### 5.1 Editor canvas — Agreed: Phase 1 GL plus overlay, infinite canvas

- **One `<canvas>`, WebGL2 required.** Without WebGL2 the editor shows a clear message. No wgpu in Phase 2: it would add a third renderer to keep at parity and a much larger wasm, and the editor preview would no longer run the runtime's renderer. WebGPU stays "Later".
- **Artwork** is drawn by the Phase 1 `Scene` + `GlRenderer`, the exact code the runtime uses.
- **All artboards on one infinite canvas** (Agreed). Each artboard has a position (editor data) and its own projection (template, instance, `Scene`). The camera is pan + zoom. Artboards outside the viewport are culled. The view transform of each artboard is `camera · T(artboard position)`.
- **The active artboard** is the one that holds the selection, or the one last clicked. The timeline, the animation list and Animate mode follow it. Other artboards show their base pose.
- **Artboard bounds clip** their content, in the editor and in the runtime alike (section 6.4). Neighboring artboards on the infinite canvas never overlap visually.
- **Overlay** (selection boxes, transform handles, path outlines, vertices and handles, snap lines, guides, hover outlines, marquee) is drawn after the artwork in the same GL context through the `Renderer` trait, in device space so hairlines are exactly 1 device pixel. `animate-editor` builds it as a display list of `PathData` + paint; overlay paths are transient per frame. (If creating and deleting overlay paths every frame shows up in profiles, `GlRenderer` gets a transient-path method; the trait stays the same for the runtime.)
- **Rulers** are two thin Canvas2D strips along the canvas edges, drawn from a display list like the timeline (they need text). Guides are dragged out of the rulers.
- **Render only what changed**: the canvas redraws only when the change set or the camera is dirty.
- **Parity preview** (Proposed): a toolbar toggle draws the active artboard with `animate-render-canvas2d` in a small preview canvas, so authors can check the default runtime backend.

### 5.2 Timeline and curve editor — Agreed: Rust display lists on Canvas2D

- **React DOM** draws the track list: layer and property names, key toggles, and the animation header (name, duration, fps, loop mode).
- **One `<canvas>` each** for the key lanes (with time ruler and playhead) and the curve editor. They are drawn by `editor-wasm` with Canvas2D, replaying a display list (rects, lines, cubic paths, text with `fillText`) built by `animate-editor`. The display lists are native-testable as text goldens.
- **Interaction** (scrub, key select and box select, key drag with frame snapping, copy/paste, interpolation changes, curve handle drags) is in `animate-editor` and edits through ops.
- **Colors** come from the app's theme tokens (CSS custom properties), read by TS at startup and on theme change and passed to Rust, so the canvases match the Tailwind theme.
- **Time units**: the file stores seconds; the timeline shows frames at the animation's `fps` (default 60). With snapping on, keys land on frames, stored as `frame / fps`.

### 5.3 Curve editor semantics — Proposed

- It shows a **value graph** of the selected number tracks (colors have key lanes but no curve). Each segment's cubic-Bézier ease (normalized per segment, Phase 1 doc §3.1) maps directly to handle positions in value space: handle `(x, y)` is drawn at `(t0 + x·Δt, v0 + y·Δv)`.
- Dragging a handle writes the ease back. `x` is clamped to [0, 1] (a format rule); `y` is free, so overshoot works.
- A flat segment (`Δv = 0`) can't show its ease in value space, so it is shown and edited in a normalized 0–1 box instead.
- Hold and linear segments are drawn straight; dragging a handle out of a linear segment turns it into a cubic.
- Presets (ease-in, ease-out, ease-in-out, CSS standard curves) are in a menu in both the timeline and the curve editor.

## 6. Format and renderer changes

Format version stays **1** (Agreed: no bump before the first public release, Phase 4). Changes are made in place, and fixtures and goldens are rewritten once. **Rule recorded for after 0.1:** any change that an older runtime would silently draw differently bumps the version and adds a migration.

### 6.1 Clipping masks — Agreed: mask-first-child

```jsonc
{ "id": "g", "type": "group" },
{ "id": "m", "type": "ellipse", "parent": "g", "clip": true, "w": 100, "h": 100 },
{ "id": "a", "type": "rect", "parent": "g", "w": 80, "h": 80 },   // clipped by m
{ "id": "b", "type": "path", "parent": "g", "contours": [ ... ] } // clipped by m
```

- A shape (`rect`, `ellipse`, `path`) with `"clip": true` is **not painted**. Its fill geometry (with its fill rule) clips its later siblings and their subtrees, up to the end of its parent's subtree. In pre-order that is one contiguous range: from the clip node's subtree end to the parent's subtree end.
- Several clip siblings **intersect**: a later clip applies inside the earlier one (the Figma behavior).
- The clip shape's transform is animatable like any node, so moving or scaling masks (reveals) work. Its paints are kept in the file (so turning clip off restores its look) but ignored while `clip` is set; its `opacity` is ignored.
- Load errors: `clip` on a `group`; clips nested more than 64 deep (`animate_core::MAX_CLIP_DEPTH`; the renderers add one level for the artboard, and the GL backend supports 127, section 6.3).
- SVG `clipPath` imports as a group whose first child is the clip shape (section 7.1).

### 6.2 Multi-contour paths — Agreed: `contours` replaces `vertices`/`closed`

```jsonc
{ "id": "o", "type": "path", "fillRule": "evenodd",
  "contours": [
    { "closed": true, "vertices": [ { "x": 0, "y": 0, "in": [-10, 0], "out": [10, 0] }, ... ] },
    { "closed": true, "vertices": [ ... ] }
  ] }
```

- One canonical form; `vertices` and `closed` on the node are removed (the loader rejects them with a message pointing to `contours`). `fillRule` stays on the node and applies across contours, so holes work with `evenodd` or with opposite winding under `nonzero`.
- `animate-geometry::build_path` emits one `Move … [Close]` run per contour. Vertex animation (path morphing) stays v1.
- The pen tool edits one contour at a time and can start a new contour in the same path.

### 6.3 `Renderer::push_clip` — Proposed implementation

```rust
/// Intersects the clip with `path`'s fill area (after `transform`) until the
/// matching `pop_clip`. Clips and layers nest in any order, properly bracketed.
fn push_clip(&mut self, path: PathId, transform: &Mat2D);
fn pop_clip(&mut self);
```

- **`Scene`**: when it reaches a clip node it calls `push_clip` and records the clip's end (the parent's subtree end) on its stack; it pops clips and layers in reverse order as ranges close. A layer pushed inside a clip has its bounds intersected with the clip's device bounds. A clip that fills nothing (or whose bounds miss the current clip) skips the whole range it applies to. Draw-command goldens gain `push_clip`/`pop_clip`.
- **WebGL2 — changed in milestone 1.** The proposed split (clip depth in 3 bits, per-stroke references in 5) cannot work: a stroke draw needs "clip depth equals d" **and** "not yet drawn by this stroke" in one stencil test, which one comparison cannot express with a reference that also has to be written. As implemented:
  - Bits 0–6 hold the clip depth (up to 127 per target), bit 7 marks samples the current stroke has drawn.
  - Fills and layer composites test `depth == d` and write nothing.
  - `push_clip` draws the clip's fill mesh with color writes off, testing `depth == d` and incrementing (`INCR`, write mask 0x7F). `pop_clip` draws one quad over the clip's device bounding box, testing `d < depth` and writing `d` (`REPLACE`), so it never depends on re-tessellating the path.
  - Strokes take two passes over the same mesh: the color pass tests `depth == d` with the mark clear and sets the mark (`INVERT` on bit 7), so overlapping triangles blend once; a color-less pass clears the marks again. This replaces Phase 1's per-stroke references and the stencil clear every 255 strokes.
  - Layer surfaces have their own stencil, starting at depth 0.
- **Canvas2D**: `save()`, `setTransform`, `clip(path2d, fillRule)`, and `restore()` on pop. The per-context state cache is saved and restored with them (style IDs are never reused for another value, so a restored ID is still valid). Layer composites drawn inside a clip are clipped by the parent context, which is the right result. A missing path clips with an empty `Path2D` (hides everything), like GL.
- **Measured (milestone 1):**
  - Size: runtime total 149.3 → 152.5 KB gzipped (+3.2 KB, above the "under 2 KB" estimate; it covers the loader's contour and clip validation, `Scene`, both backends and the bindings). The `editor` feature does not reach the runtime build (`cargo tree -e features`).
  - Stress test, same machine and session, old and new wasm back to back (3 runs each): before median 2.9–3.0 ms, p95 3.9–4.0 ms; after median 2.9–3.0 ms, p95 4.0–4.1 ms. The artboard clip costs nothing measurable.
  - Parity: every clip fixture differs between backends only at edges. Edge-dense fixtures exceed Phase 1's "≤ 0.5% of pixels above 16/255" rule (compound-path 0.75%), so the parity test now requires at most 4 pixels above 16/255 **away from edges** (an edge pixel has a neighbor more than 24/255 different in either image) and a mean difference of at most 1/255; it still reports the overall share.

### 6.4 Artboards clip their content — Agreed

- In Phase 1 the runtime does not clip to the artboard: with `fit: "contain"` (canvas aspect different from the artboard) or `fit: "none"` (canvas larger than the artboard), content outside the artboard is drawn into the canvas's spare space. Phase 1 had no clip primitive; this was a gap, not a decision.
- From Phase 2, **`Scene::draw` clips every frame to the artboard rectangle** (one `push_clip` with the artboard's background path, under the view transform, around all nodes). The editor and the runtime share this code, so they always agree.
- This is a rendering change for files with content outside their artboard. Nothing is published, so no version bump (section 6). Snapshot baselines and draw goldens are updated once; a new fixture `artboard-overflow` (a shape sliding in from outside, drawn with `contain` on a canvas of a different aspect ratio) covers it.
- Cost: one clip per frame, so one stencil fill in GL and one `clip()` in Canvas2D. Checked against the stress test in milestone 1.

### 6.5 Editor extension keys — Agreed (superset JSON, section 7.3)

The format reserves the key `"editor"` at file, artboard, node and vertex level. The runtime ignores it (unknown keys are already ignored). With the `editor` feature, `animate-format` models it as typed optional structs (`animate_format::editor`), adds `Serialize` to every schema type, and adds `to_json(file, pretty)`, which leaves out every field at its default value.

As implemented in milestone 1 (milestone 2 may add fields; unknown fields inside `"editor"` are ignored, so that needs no version bump):

| Level | Fields |
|---|---|
| File | `view` (`x`, `y`, `zoom`), `activeArtboard`, `activeAnimation` |
| Artboard | `x`, `y` (position on the canvas), `guides` (`axis`: `"x"` or `"y"`, `position`) |
| Node | `hidden`, `locked`, `expanded` |
| Vertex | `mode`: `"corner"`, `"mirrored"`, `"asymmetric"` or `"detached"` |

The format crate's tests enable the feature through a dev-dependency on itself; a round-trip test writes and re-reads every fixture.

## 7. SVG import, export and persistence

### 7.1 SVG import — Agreed: `usvg`

- Parsing and normalization by `usvg` (resvg), with its `text` feature off. It handles CSS `<style>` classes, `<use>`, nested transforms, units and `viewBox`. Runs in `animate-editor` (native-testable). Its wasm size is measured when it is added; the editor wasm has only a soft budget.
- **Mapping:** the SVG becomes a group in the active artboard (or a new artboard sized to the `viewBox`; the choice is offered on import). `usvg` groups become groups (with opacity), and paths become `path` nodes with contours (every shape arrives as a path). Solid, linear and radial paints map directly. `clip-path` becomes a mask-first-child group; a multi-shape `clipPath` is merged into one multi-contour clip path.
- **Gradient transforms:** an affine transform of a linear gradient is converted exactly (new start and end). A radial gradient under a non-uniform or skewed transform can't be represented (no elliptical radials) and is approximated with a uniform radius.
- **Import report** (shown after import, and in the tests): what was dropped or approximated: text, images, filters, masks (alpha), patterns, markers, dash arrays, approximated radial gradients.
- **Paste:** pasting SVG text from the clipboard runs the same import.

### 7.2 Export — Proposed

- **Export runtime file (`.anim`)**: the runtime JSON for the whole file. Editor keys are stripped, hidden nodes and their tracks are left out, output is minified, and numbers use the shortest `f32` form. Before the download, the result is loaded with `animate_core::load_json`; a failure is a bug and is shown as an error, never written.
- Static SVG export stays in Phase 4.

### 7.3 Project files and persistence — Agreed

- **Project file (`.animate`) = runtime format v1 + `"editor"` keys** (section 6.5). One schema, one migration chain. Because the runtime ignores the extra keys, a project file also plays in the runtime as-is. Opening a plain `.anim` file works too (editor data then gets defaults).
- **Autosave** to IndexedDB behind the `ProjectStore` interface from the README: the whole project JSON, 1 s after the last committed transaction and on `visibilitychange`/`pagehide`. Calls `navigator.storage.persist()` once. The home page lists the saved projects (open, duplicate, delete).
- **Open/save files**: the File System Access API (`showOpenFilePicker`/`showSaveFilePicker`, keeping the handle so Ctrl+S saves in place). Firefox and Safari fall back to `<input type="file">` and a download.
- A file whose version is newer than the editor is rejected with the runtime's error message; older files go through the migration chain.

## 8. React app, tests and budgets

### 8.1 App structure — Agreed: Feature-Sliced Design, Tailwind + shadcn/ui

`apps/editor`: Vite, React, TypeScript (shared `tsconfig.base.json`), Tailwind CSS, and shadcn/ui components. Layers, top to bottom; a slice imports only from layers below it and only through the slice's public `index.ts`:

| Layer | Slices (initial) |
|---|---|
| `app/` | entry, providers (engine), global styles and theme tokens, router, the rAF loop |
| `pages/` | `home` (project list), `editor` (workspace) |
| `widgets/` | `toolbar`, `viewport` (canvas + rulers), `layers-panel`, `inspector`, `timeline`, `curve-editor`, `artboard-list`, `animation-list`, `menu-bar`, `status-bar` |
| `features/` | `undo-redo`, `shortcuts`, `open-save-project`, `autosave`, `export-runtime`, `import-svg`, `playback`, `keyframe-toggle`, `edit-paint`, `edit-transform`, `reorder-layers`, `make-clip`, `switch-mode` |
| `entities/` | `node`, `artboard`, `animation`, `track`, `selection`, `project`: typed queries and subscriptions over the engine store, plus small display components (node icon, color swatch) |
| `shared/` | `engine` (wasm init, `apply`, change-set store, pointer forwarding), `ui` (shadcn components, number scrub field, color picker), `lib` (file system access, IndexedDB, hotkeys), `config` |

- The Rust editor is the model for `entities/`: slices hold no copies of document state, only queries and subscriptions.
- shadcn components are generated into `shared/ui` (its `components.json` aliases point there).
- **FSD rules are checked** with Steiger (the FSD linter) in the `web` CI job, next to `typecheck`.

### 8.2 Tests — Proposed

- **Rust, native** (`cargo test`): op inverses and the randomized undo/redo test (section 2.3); tools driven by scripted pointer sequences (draw a rect, pen clicks and drags, vertex and handle drags with each handle mode, marquee, snapping) checked against the document and undo; projection equivalence: for every fixture, open → export → `load_json` gives the same evaluation and draw-command goldens as the original file; text goldens for the timeline, curve-editor and ruler display lists; SVG import goldens (`fixtures/svg/*.svg` → document dump + import report).
- **Format and runtime**: new fixtures (`clip-basic`, `clip-nested`, `clip-animated`, `clip-with-layers` (layers inside and around clips), `compound-path` with `evenodd` and `nonzero` holes, `artboard-overflow`) with evaluation and draw goldens, Windows pixel snapshots for both backends, and the backend-parity test. Invalid fixtures for `clip` on a group, too-deep clips, and the removed `vertices` key.
- **TS**: Vitest for `shared/` (change-set store, ProjectStore with `fake-indexeddb`, file fallbacks).
- **Browser** (Playwright, production build, new project `editor` in `tests/browser`): draw a rectangle, undo/redo; pen path; group, clip and release; keyframe in Animate mode, scrub and play; curve handle drag; SVG import of a fixture compared per pixel (edge-tolerant) with Chrome's own rendering of the same SVG; autosave survives a reload; **WYSIWYG check**: the exported file in the runtime page matches the editor canvas per pixel (overlay off).

### 8.3 Budgets — Proposed

| Budget | Value | Enforced |
|---|---|---|
| Runtime size | 200 KB gzipped (unchanged) | CI (`pnpm size`) |
| Runtime stress test | unchanged (8 ms CI, 4 ms local warning) | CI |
| Editor input-to-pixel, dragging a selection in a benchmark document (1,000 nodes, 10 artboards, 5,000 keys) | per-frame CPU (event handling + render) median < 8 ms, p95 < 16 ms | CI fails above 16 ms p95; warning above 8 ms locally |
| Inspector edit (command + change set + React commit) | < 16 ms | CI, same benchmark |
| Scrubbing the benchmark document | p95 < 16 ms per frame | CI |
| Opening the benchmark project | < 500 ms | local warning |
| Editor wasm size | soft: reported in CI, warning above 2 MB gzipped | report only |

The benchmark document is generated by a script (checked in), not hand-written.

## 9. Open items

- **WebGL context loss** stays unhandled (Phase 1 §9, left for later by decision). The editor keeps one context open for hours, so this is a real risk there; it shows a reload message, and autosave limits the damage.
- **`usvg` size** in the editor wasm is unknown until milestone 8.
- **GL strokes draw their mesh twice** (section 6.3, milestone 1). The stress test uses Canvas2D, so this is not measured yet; the milestone 9 editor benchmarks run on WebGL2 and will show it.
- The Phase 1 open items (Chrome's intermittent blit warning, Linux baselines, stress p95) are unchanged.

## 10. Milestones

Each milestone ends with all CI checks green and a visual check in the browser (CLAUDE.md working notes).

1. ✅ **Format: clips and contours.** `contours` and `clip` in `animate-format` and the `animate-core` loader; multi-contour `build_path`; `Renderer::push_clip`/`pop_clip` in `Scene`, GL and Canvas2D; artboard clipping in `Scene` (section 6.4); fixtures, goldens, Windows snapshots, parity; `editor` feature with `Serialize` and extension keys. Measured runtime size and stress test (section 6.3).
2. ✅ **Editor core (native).** `animate-editor` document, ops, transactions, history, selection, projection, open/save/export serialization; randomized undo test; projection-equivalence tests over all fixtures. No UI. Settled details and timings in section 1.3. Commands so far: artboards, nodes (add, set, delete, move), animations, keys and tracks; the rest (group, align, clip, paste...) come with the tools that use them.
3. **App shell and viewport.** `apps/editor` scaffold (Vite, React, Tailwind, shadcn, FSD + Steiger), `editor-wasm` bindings and change-set store, WebGL2 infinite canvas with all artboards, pan/zoom, overlay, select/move/resize/rotate and marquee, layers panel, inspector (transform, opacity, fills, strokes, gradients), artboard list, undo/redo, core shortcuts.
4. **Persistence and export.** ProjectStore with IndexedDB autosave, home page, open/save with File System Access and fallbacks, `.anim` export with load check.
5. **Drawing tools.** Rectangle and ellipse tools, pen tool and path editing (handle modes, contours), group/ungroup, make clip/release, snapping with the R-tree (pixels, objects, artboards), rulers and guides with guide snapping.
6. **Animate.** Design/Animate modes, animation list, timeline (track list, key lanes, ruler, playhead, scrubbing, playback, key select/drag/copy, interpolation, frame snapping), Canvas2D parity preview.
7. **Curve editor.** Value graph, handle editing, flat-segment box, presets.
8. **SVG import.** `usvg` mapping, gradient transforms, clip paths, import report, paste; size measured; browser comparison against Chrome's SVG rendering.
9. **Hardening.** Benchmark document and editor performance tests in CI, the remaining Playwright flows (WYSIWYG check), README roadmap Status and CLAUDE.md updates.
