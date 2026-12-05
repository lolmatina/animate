# Phase 2 design: Minimal editor

Status: **approved; milestones 1–8 done** (section 10). Goal of Phase 2 (from the README roadmap): draw and animate in a browser editor, and export files the Phase 1 runtime plays.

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
| Keys and tracks | The template's `animations` are rebuilt and the instance is recreated at the playhead time. **Changed in milestone 6:** keys, eases and animation data are patched in place while every animation keeps its tracks; only adding or removing a track (or an animation) rebuilds ("Milestone 6 — settled details"). |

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
- In Animate mode, changes to non-animatable properties (`w`, `h`, `r`, contours, structure) are blocked with a hint in the status bar to switch to Design mode. (Proposed: structure edits such as delete, group and reorder are blocked too, so a timeline can't silently lose tracks while you animate. Adopted in milestone 6.) **Changed after milestone 7 (user request):** copy, paste, delete and Alt-drag duplicate work in both modes; group, ungroup, clips, convert, reorder and drawing stay Design-only ("Copy, paste, delete and duplicate — settled details").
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

  As implemented in milestone 3 (with keys instead of IDs; see "Milestone 3 — settled details"): `{ artboardList: boolean; artboards, structure, nodes, animations: Key[]; selection, history, document, view: boolean; status: string | null }`. `history` also covers the dirty state; `time`, `mode` and `timeline` came with milestone 6.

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

### 5.3 Curve editor semantics — Agreed (milestone 7; details in "Milestone 7 plan" and "Milestone 7 — settled details")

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
- **Autosave** to IndexedDB behind the `ProjectStore` interface from the README: the whole project JSON, 1 s after the last committed transaction and on `visibilitychange`/`pagehide`. Calls `navigator.storage.persist()` once. The home page lists the saved projects (open, duplicate, delete). **Changed in milestone 4:** the projects list is at `/projects`; `/` is kept for a landing page ("Milestone 4 — settled details").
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

### Milestone 3 — settled details

**Native (`animate-editor`, tested):**

- **`animate-render`:** `Scene` no longer keeps an `Rc` of the template; drawing reads it from the instance, which must have the layout the scene was built for. So the editor's in-place patches never clone the template (`Rc::make_mut` finds one owner). `Scene::new` takes `&Artboard`. New: `Scene::draw_into` (draw inside a frame the caller began, for several artboards plus overlay on one surface), `Scene::replace_path` (rebuild one node's path after a geometry patch), `Scene::path_bounds`. Draw goldens unchanged. **`animate-core`:** `Mat2D::invert`. **`animate-geometry`:** `Rect::contains`.
- **`geom`:** path flattening, fill hit tests (nonzero/even-odd), outline distance, shape bounds without building paths, mapped corners and bounds.
- **`Workspace`** (wraps `Editor`): everything about the canvas that is not rendering.
  - **Coordinates:** screen = CSS px from the canvas's top-left; `Camera { x, y, zoom }` maps canvas → screen as `(p - [x, y]) · zoom` (zoom 0.02–256). Each artboard sits at its position on the canvas; node matrices on the canvas are `T(artboard position) · instance world`. The camera is written to `doc.meta.view` (saved with the project). Without a saved view, the first `set_viewport` zooms to fit (≤ 4×).
  - **Opening runtime files:** artboards without editor data are laid out in a row with an 80-unit gap (`io::ARTBOARD_GAP`).
  - **Hit testing:** topmost unlocked shape under the point, inside its artboard; fills by fill rule, outlines within 4 CSS px (plus half the stroke width); clip shapes and groups are never hit directly; parts hidden by clips are not hit; hidden nodes are not projected so not hit.
  - **What a click selects:** the top-level ancestor; or, when the leaf is inside the first selected node's parent, the ancestor at that level (so clicking around inside a group stays inside it); Ctrl/Cmd selects the leaf. Shift on an unselected node adds it (and can drag); Shift on a selected node removes it if the press ends without a drag. Empty space clears the selection and starts a marquee.
  - **Select tool:** drag moves the selection (Shift locks to an axis; nodes inside another moved node are skipped; locked nodes stay); 8 handles on a **single** selected node resize it with the opposite handle fixed (Shift keeps the aspect ratio): rects and ellipses change `w`/`h` and move to stay anchored, paths scale their vertices and handles, groups change `scaleX`/`scaleY`; dragging just outside a corner (up to 20 px) rotates around the box center (Shift snaps to 15°). **Resizing and rotating several nodes at once is deferred to milestone 5.** Marquee selects top-level nodes whose bounds touch it, live (Shift adds). Each drag is one gesture (one undo step); Escape cancels a drag, or selects the parent. Resize cursors follow the node's rotation (`resize:<angle>`, counterclockwise from horizontal).
  - **Hand tool / Space / middle button** pan. Wheel pans; Ctrl/Cmd+wheel (and pinch) zooms around the pointer. `zoom_to_fit` fits the selection or all artboards; `zoom_by`, `set_zoom`.
  - **Keyboard commands:** `nudge`, `delete_selection` (nodes, or the selected artboard), `select_all` (siblings of the selection, or every top-level node), `undo`/`redo` (cancel a drag first), `escape`.
  - **Overlay** (`overlay()`, screen space): artboard frames (accent when the artboard itself is selected), hover outline, selected nodes' outlines, the single selection's box and 8 handles (hidden while dragging), the multi-selection box, the marquee. `cursor(pos)` says which cursor to show.
  - **Panel gestures** (`begin_gesture`, `update_gesture`, `commit_gesture`, `cancel_gesture`): scrubbing a number or dragging in a color picker is one undo step. Any other edit, a pointer press or a nudge first commits a gesture in progress; undo, redo and Delete cancel it. So `Editor`'s "a gesture is in progress" assertion cannot fire from the UI.
  - `Selection` gained `artboard` (an artboard selected as a whole). The active artboard (`doc.meta.active_artboard`) follows the selection when changes are collected; JSON edits collect at once, so queries see it. Refused edits leave a message in the status.
- **JSON boundary (`animate_editor::json`):**
  - **Keys** cross as opaque decimal strings of `slotmap::KeyData::as_ffi()`. They replace §3's "artboardId/nodeId" strings because they survive ID edits, undo and deletes. A malformed key is an error; an unknown one is "no such node".
  - **Commands:** one array per `apply` is one transaction (a later failure undoes the earlier commands of the batch).
    - `setNode { node, patch }`: optional `name` (`null` or `""` clears), `x, y, rotation, scaleX, scaleY, originX, originY, opacity`, `w, h` (rects and ellipses), `r` (rects), `fills`, `strokes` (the file's paint JSON; colors checked), `hidden, locked, expanded`. Unknown fields are errors.
    - `deleteNodes { nodes }` (also drops them from the selection), `moveNode { node, parent, index }`.
    - `setArtboard { artboard, patch }`: `name, width, height, background` (`null`: transparent), `x, y`. `addArtboard { patch? }` (defaults: "Artboard N", 400 × 300, white, right of the others with the gap; selects it). `deleteArtboard`.
    - `select { nodes?, artboard? }`: alone, not an undo step.
    - The undo label is the first command's ("Edit", "Delete", ...) unless the host passes one ("Change X").
  - **Queries:** `artboards`, `layers(artboard)` (tree, paint order), `node(key)` (the inspector's view, same field names as the patch; strokes with every setting written out), `selection`, `history` (`canUndo, canRedo, undoLabel, redoLabel, dirty`), `view` (`x, y, zoom, tool`), `artboardLabels` (screen rectangles). Numbers are serialized as `f32` in shortest form (`0.1`, not `0.10000000149`).
  - **Change set** as in §3 ("as implemented"), with `status`: a refused edit's message, once.
  - Tests: `crates/editor/tests/json.rs` (patches and paints, refused edits change nothing and set the status, batches are one step, layers and artboards, change sets, panel gestures and how they yield to other edits, labels).

**`animate-editor-wasm`** (`EditorApp`):

- WebGL2 only, with the runtime's context attributes. The constructor fails with "WebGL2 is not available", and the app shows a message. One `GlRenderer`; per artboard a `Scene`, rebuilt when `Projection::revision` changes, with `replace_path` for `take_geometry_changes`.
- `frame()` draws only when `Workspace::needs_render`: `begin_frame`, every artboard with `draw_into` and view `scale(dpr) · camera · T(position)` (off-screen artboards return early on their empty clip), then the overlay as transient paths (create, draw under `scale(dpr)`, delete; stroke widths in CSS px), `end_frame`. Transient overlay paths have not shown up as a cost, so `GlRenderer` got no transient-path method.
- `set_size(width, height, ratio)` takes the backing-store size the host set (device px), so JS and Rust never round differently. Pointer calls take CSS px and a modifier bitmask (1 Shift, 2 Alt, 4 Ctrl/Cmd, 8 middle button). `cursor(x, y)` returns `default | move | grab | grabbing | rotate | resize:<angle>`; the app maps angles to the four CSS resize cursors and draws its own rotate cursor.
- Artboards without a background are drawn transparent over the canvas color (no white underlay), so the editor shows what the runtime draws.
- **Size** (release, wasm-opt `-Oz`): 543.6 KB raw, **227.8 KB gzipped** (soft budget 2 MB); `pnpm size` reports it. The runtime is unchanged at 152.5 KB.

**`apps/editor`** (Vite 8, React 19, Tailwind 4 via `@tailwindcss/vite`, shadcn/ui (new-york, neutral, dark) generated into `src/shared/ui`, `@/` alias, Vitest, Steiger):

- **Slices:**
  - `app`: entry, providers, theme tokens (`styles/index.css`).
  - `pages/editor`.
  - `widgets/`: `toolbar`, `viewport`, `layers-panel`, `inspector`, `status-bar`.
  - `features/`: `undo-redo`, `shortcuts`, `edit-transform`, `edit-paint`, `edit-artboard` (added: the inspector's artboard form), `reorder-layers`.
  - `entities/`: `node` (queries, edit helpers, icon, label), `artboard`, `selection`, `project` (history, view).
  - `shared/`: `engine`, `ui` (shadcn plus `NumberField`, `ColorField`, `PanelSection`), `lib`, `config` (starter document, fixtures).
  - The router, `pages/home` and the other §8.1 slices come with the milestones that need them.
- **Steiger** runs the recommended FSD rules except `fsd/insignificant-slice`, which is off: with one page, every widget and feature has one user, so the rule would merge the §8.1 slices back into the page. Every other rule passes.
- **`shared/engine`:**
  - `Engine` owns the `EditorApp`, its canvas (created by the engine, mounted by the viewport) and the change-set store.
  - The frame loop is on demand: every input or edit asks for a frame (`invalidate`), and the frame draws if needed and publishes the change set. Nothing runs while idle.
  - The store maps change sets to topics (`artboards`, `layers:<artboard>`, `node:<key>`, `selection`, `history`, `view`, `labels`, `document`, `status`). `useQuery(topic, key, read)` re-runs a JSON query only when its topic changes (`useSyncExternalStore` on a per-topic version). Layer rows each subscribe to their node, so renaming or hiding does not re-query the tree.
  - Canvas input goes straight to wasm: coalesced pointer events while dragging, pointer capture, non-passive wheel with line and page units, no context menu or middle-button autoscroll.
  - Sizing uses `devicePixelContentBoxSize` only when it agrees with CSS size × DPR within 1 px (the runtime's rule; Playwright's DPR emulation reports CSS pixels there).
- **Inspector:** name; X, Y, W, H, rotation, corner radius, scale X/Y (%), opacity (%); fills and strokes (add, remove, solid/linear/radial, colors with alpha kept, gradient points, stops with each offset kept between its neighbors, stroke width, cap, join). Every number field scrubs from its label as a gesture (Shift ×10, Esc cancels) and commits typed values as one step; a native color-picker session is one gesture. Changing the paint type keeps the colors and puts gradients across the shape. Artboards: name, position, size, background or transparent.
- **Layers panel:** artboards as roots (add, delete, select), layers top-most first with eye and lock, click/Shift/Ctrl selection, and drag to reorder (above, below, or into a group; only within the same artboard; indices computed in `features/reorder-layers`, unit-tested). **Expansion is local view state** in milestone 3: toggling `expanded` through `setNode` would make every expand an undo step, so saving it waits for a non-undoable path in milestone 4 (done there: saved, not undoable).
- **Layout:** the page puts the layers panel and the inspector in `SidePanel`s (`shared/ui`), resized by dragging their inner edge (layers 180–480 px, default 240; inspector 220–480 px, default 256; double-click resets; the handle is a keyboard-operable separator). Widths are remembered per browser in `localStorage`, a per-viewer convenience, not project data. Panels scroll with shadcn's `ScrollArea` (Radix) with a thin thumb in the theme's colors; any other native scroller gets a thin themed bar from the base styles.
- **Shortcuts** (`features/shortcuts`, ignored while typing in a field): Ctrl/Cmd+Z, Ctrl+Shift+Z and Ctrl+Y, Delete/Backspace, Ctrl+A, Esc, arrows ±1 (Shift ±10), Space to pan (released on window blur), Ctrl+0 fit, Ctrl+1 100 %, + (or =) and −, V and H.
- **Opening:** the starter document (`shared/config/starter.json`), or a repository fixture with `?fixture=<name>` in dev and in the test build (`vite build --mode fixtures`, output in `dist-fixtures`). The production build contains no fixtures.

**Checks:**

- CI's `web` job builds the editor wasm, reports its size, runs Steiger and Vitest, builds the app, and uploads the editor wasm. The `browser` job builds the fixtures build and runs the Playwright project `editor` (served on port 4175): open `shapes`, a click selects and the inspector shows it, a drag moves it (field and pixels), undo restores it, a typed fill color redraws, and there are no console errors.
- Visual check in Chromium with SwiftShader at DPR 1 and 2: starter document, `clip-with-layers`, selection, drag, opacity edit, marquee, a second artboard, and the missing-fixture message.
- **Stress test during this milestone:** p95 first measured 9.1 ms locally (limit 8). Alternating the committed runtime (HEAD) and the working tree in one session gave HEAD 9.5–9.8 ms, then 4.8–5.4 ms, and the working tree 3.8–9.0 ms; later runs of the working tree passed (median 2.9–3.1 ms, p95 4.6–5.1 ms). The swings are machine load, not the milestone's `Scene` changes.

### Milestone 4 — settled details

- **Routes (changed from §7.3, by decision: the home page is kept for a landing page).** React Router 8 (data router); each page loads lazily, so the editor's code and wasm load only on the editor route.
  - `/`: reserved for the landing page (not built yet); redirects to `/projects` for now.
  - `/projects`: the projects saved in this browser (`pages/projects`).
  - `/projects/new`: creates a project from the starter document, or from `?fixture=<name>` in dev and test builds, and replaces itself with the project's URL.
  - `/projects/:id`: the editor (`pages/editor`). An unknown ID shows "Project not found"; unknown paths go to `/`.
  - A root route renders nothing while the first page's code loads (`HydrateFallback`). Hosting must serve `index.html` for these paths (Vite dev and preview do; Cloudflare Pages does for single-page apps).
- **`ProjectStore`** (`shared/lib/project-store.ts`): `list` (newest first), `get`, `create`, `save`, `rename`, `duplicate`, `delete`, `subscribe`. The IndexedDB implementation uses database `animate` (version 1) with two object stores: `projects` (metadata: ID, name, created, modified, size) and `files` (the project JSON by ID), so listing never reads files. Writes use one transaction over both, and the first write asks once for `navigator.storage.persist()`. The project's name lives in the metadata, not in the file. Tested with Vitest and `fake-indexeddb`.
- **Autosave** (`features/autosave`): the change-set store has a `project` topic for anything saved in the project file (document, camera, selection and active artboard, artboards, layer tree and expansion). Autosave writes 1 s after the last such change, at once when the page is hidden (`visibilitychange`, `pagehide`), and when the editor closes. The editor's workspace is keyed by project ID, so moving to another project unmounts and saves the old one before the new one opens. Writes run in order, each with the document as it was when it started. The status bar shows "Saved in this browser", "Saving…" or "Not saved: <reason>".
- **Saved state:** autosave writes `Editor::project_json`, which does not mark the document saved; `dirty` keeps meaning "changed since the last save to a file".
- **One engine per session** (`loadEngine`): later projects open in the same `EditorApp` (`open`), reusing the canvas and its WebGL context, so moving between projects never creates contexts.
- **Layer expansion** is saved, and is not an undo step. It moved from `NodeData` to `FileMeta.expanded` (a set of node keys, written as node-level `editor.expanded`). `Editor::set_expanded` reports `ChangeSet::expanded`, which reaches the host as `structure`. This replaces milestone 3's local state. The format's default is collapsed, so groups open collapsed unless saved expanded.
- **Opening files** (projects page button, File menu, Ctrl/Cmd+O): the File System Access picker, or `<input type="file">`. The text is checked with `check_file` (wasm: the loader, with its message, for example for a newer format version) before anything is stored; a file that does not load is never added. A valid file becomes a new project named after the file.
- **Saving files:** Save (Ctrl/Cmd+S) writes in place to the `.animate` file the project was opened from or last saved to, and otherwise asks where; Save as (Ctrl/Cmd+Shift+S) always asks. Without the API, both download. A save marks the document saved if it did not change meanwhile. File handles are kept for the session only: keeping them across reloads needs a permission prompt, which comes later.
- **Export** (Ctrl/Cmd+E, File menu): `EditorApp::export` (load-checked) to `<name>.anim`, through the picker or a download. A failure is reported as a bug.
- **UI:** the projects page lists projects newest first (name, relative time, size) with Open file…, New project, and a menu per project (Rename…, Duplicate, Delete… with confirmation). The editor toolbar's "AniMate" menu has All projects, New project, Open file…, Save to file, Save as…, Export runtime file; the project name in the toolbar renames in place, and the page title follows it. Status messages are now either information or errors.
- **Slices added:** `pages/projects`, `features/` `autosave`, `open-save-project`, `export-runtime`, `manage-projects`; `entities/project` gained the projects queries; `shared/lib` gained the store, file helpers and key helpers. `pages/home` waits for the landing page.
- **Tests:** Vitest for the store. Playwright `projects.spec.ts` (project `editor`): routes; autosave surviving a reload; leaving the editor saving at once, with rename, duplicate and delete in the list; export and save downloads (a hidden layer is left out of the export and kept in the project file); opening files (a newer version is refused, a runtime file is accepted). The tests remove the File System Access API so the fallbacks run; native pickers cannot be driven headless.
- **Size:** editor wasm 230.1 KB gzipped (+2.3 KB); runtime unchanged at 152.5 KB.
- **Deferred:** project thumbnails; edits to the same project in two tabs (the last write wins); file handles kept across reloads; the landing page.

### Milestone 5 — settled details

Implemented as planned in "Milestone 5 plan" (section 10), with Convert to path added. What the plan left open or the implementation settled:

**Native (`animate-editor`):**

- **Modules:** `path` (pure contour edits: conversion from `PathData` with inferred modes, segment split by de Casteljau, nearest segment, vertex removal, reversal, `set_handle` and `set_mode`), `snap` (`Snapper`, `SnapSettings`), `structure` (group, ungroup, make/release/toggle clip, convert to path, vertex edits, on `Tx`), and `workspace/` submodules `draw` (rectangle, ellipse), `pen` (pen and path edit mode), `guides`, `rulers`. `Document::world_matrix` and `parent_matrix` give base-value matrices (Design mode) for structure commands; `geom` gained `geometry_bounds`, `is_translation` and `decompose`.
- **Vertex selection is part of `Selection`** (`vertices`, as `VertexRef { contour, index }`), as §2.2 says, so undo and redo restore it. It is kept only while exactly one path is selected and every reference is in range. Path edit mode itself is workspace state; it ends when the selection stops being that one path.
- **The pen resumes after undo and redo:** when the restored selection is one vertex that ends an open contour, the pen continues from it. Closing a contour, Enter or Escape end it; a second Escape returns to Select.
- **Inferred handle modes:** converted shapes and split segments get the mode their handles describe (both opposite and equal: mirrored; opposite: asymmetric; otherwise detached; none: corner). An ellipse converts to four mirrored vertices; a rounded rect's arc ends are detached (one handle each).
- **`decompose`** keeps the node's origin and yields rotation in (−180°, 180°] and a positive `scaleX` (a mirror becomes a 180° rotation with negative `scaleY`). Refusal messages: "the result would be skewed", "an animated layer can't change space", "an animated group can't be ungrouped", "release the clip first", "the bottom layer must be a shape to clip", "the layers are in different artboards".
- **Group** gets no name (the layers panel shows "Group n3", like other unnamed nodes). New shapes and pen paths are unnamed too.
- **Snapping:** a `Snapper` is built when a drag really starts (past the 3 px threshold), so clicks cost nothing. The whole-unit grid's origin is the moving node's artboard, or the artboard under the press for drawing and the pen (the active one for guides). Holding Ctrl/Cmd during a drag turns snapping off; a drag that starts with a Ctrl press (deep select) therefore does not snap. A moved guide is removed from its own targets. Snap points include path vertices of every visible path, and in path editing the edited path's other vertices. Shift constraints (axis lock, 45°) take precedence over snapping on the constrained axis.
- **Multi-selection frame:** the canvas box of the unlocked selected nodes; locked ones are left out of resize and rotate, as of moves.
- **Canvas context menu** (added after the plan, at review): a right-click with the Select tool selects the node under the pointer unless it is already selected (so a multi-selection stays), clears the selection on empty space, keeps the path in path editing, cancels a drag in progress, and opens the same menu as the layers panel. Other tools and Space show no menu (and no browser menu).
- **Rulers:** dragging the corner square pans. A guide dropped outside every artboard and outside the active one's span is discarded.

**Boundary (`json`, `EditorApp`):**

- Commands: `group`, `ungroup`, `makeClip`, `releaseClip`, `toggleClip`, `convertToPath` (each `{ nodes }`), `setVertexMode { node, vertices: [contour, index][], mode }`, `setVertex { node, contour, index, x, y }`; `setNode` takes `fillRule`, `setArtboard` takes `guides`. Undo labels: "Group", "Ungroup", "Clip" (toggle), "Make clip", "Release clip", "Convert to path", "Change point", "Move point"; tools: "Draw rectangle", "Draw ellipse", "Add point", "Close path", "Continue path", "Remove point", "Move points", "Edit handle", "Delete points", "Nudge points", "Add guide", "Move guide", "Remove guide".
- Queries: `node` gains `fillRule` (paths) and `clipGroup` (a group whose first child is a clip, for the menus); `view` gains `editing` and the new tool names; `pathSelection` (`{ node, editing, vertices: [{ contour, index, x, y, mode }] }` or `null`).
- `EditorApp`: `set_tool` (`select`, `hand`, `rect`, `ellipse`, `pen`), `double_click`, `context_menu` (selects, and says whether the menu opens), `enter`, `set_snapping`, `set_rulers`, `set_ruler_canvases`, `set_ruler_theme` (colors and font as CSS strings, from the theme tokens), `path_selection`. Cursors gain `crosshair`, `pen`, `pen-close`, `pen-add`, `pen-remove`; the app draws the pen cursors as SVG. Rulers are replayed on their two canvases in `frame()` with the device pixel ratio.

**`apps/editor`:**

- **Rulers** are two canvases over the viewport's top and left edges (`data-ruler`, `pointer-events: none`), so presses on them reach the engine, which turns them into guides. They are created once with the engine, like the main canvas.
- **Slices added:** `features/view-options` (View menu: snap to pixels, snap to objects, rulers; kept per browser in `localStorage` under `animate.viewOptions`, all on by default; Shift+R), `features/edit-structure` (Object menu, `SelectionContextMenu` on layer rows and the canvas, Ctrl/Cmd+G, Ctrl/Cmd+Shift+G, Ctrl/Cmd+Alt+M matched by key code), `features/edit-path` (inspector: fill rule; in path editing the Point section with the mode toggle and X/Y of a single point). `entities/selection` gained `usePathSelection`. `shared/ui` gained shadcn's `context-menu`. Toolbar: Rectangle (R), Ellipse (O), Pen (P); Enter edits paths. Right-clicking an unselected layer selects it first.

**Measured:**

- **Editor wasm:** 230.1 → 288.6 KB gzipped (+58.5 KB; 549.1 → 700.7 KB raw). Of this, `rstar` is about **9.7 KB gzipped** (23.9 KB raw), measured by building once with a linear-scan `Snapper` (278.5 KB). Soft budget 2 MB. Runtime unchanged at 152.5 KB.
- Stress test (local, this machine): median 3.1 ms, p95 5.0 ms; above the 4 ms local warning as before (Phase 1 open item), under the 8 ms limit. The runtime is untouched by this milestone.

**Tests:** `crates/editor/tests/tools.rs` (20 scripted-pointer tests: shape tools, snapping, the right-click selection, multi-selection resize and rotate, group/ungroup with keys, clips, convert, pen, path editing and handle modes, guides, the ruler display list against `tests/rulers.golden`, `UPDATE_GOLDEN=1` rewrites it); the randomized test gained a structure step (group, ungroup, clips, convert, vertex modes), about half of which are refused by design; unit tests in `path` and `snap`. Playwright `tools.spec.ts` (project `editor`): draw a rectangle with undo and redo (pixels), a pen path closed and edited in the inspector, group / clip / release (pixels), the canvas context menu (Group; none with the pen), a guide from the ruler. The older editor specs locate the main canvas with `canvas:not([data-ruler])`.

### Milestone 6 — settled details

Implemented as planned in "Milestone 6 plan" (section 10), with key edits patched in place (decided at review). What the plan left open or the implementation settled:

**Native (`animate-editor`):**

- **Modules:** `keying` (`EditMode`, the shown data at the playhead, keyed `set_node`, `key_at`, `toggle_key`, `set_ease`, `move_keys`, property values and labels), `workspace/animate` (mode, chosen animation, playhead, playback), `workspace/timeline` (rows, view, display list, lanes interactions, copy and paste).
- **The mode lives in two places:** the `Workspace` owns Animate mode, the chosen animation, the playhead and playback; it hands the `Editor` an `EditMode` (`Design`, or `Animate { animation, time }`) that every `Tx` carries, so commands, gestures and JSON edits all key the same way, and `Editor::update` re-runs keyed edits from the state before the gesture. `Tx::set_node` dispatches on the mode; `set_node_base` is the old behavior.
- **Shown values** are computed from the document (`Document::shown_data`), sampling each track with `animate_core::Track::sample` on a `Track` built from the editor's keys, not read from the projection's instance: inside a gesture update the instance still shows the previous update. Colors are quantized to `Rgba8`.
- **Keyed `set_node`:** everything but the animatable properties (and name, hidden, locked) must equal the shown data, otherwise the edit is refused with a message naming what is not animatable ("Size and shape aren't animatable. Switch to Design mode to change them."). Changed properties become keys; a new track at a time after 0 also gets a key at 0 with the value shown before. With no animation the edit is refused ("Create an animation first."). Structure commands call `Tx::design_only` ("Switch to Design mode to delete layers." and so on); artboard size and background are Design-only, artboard name, position and guides are not.
- **Tools in Animate mode:** grabs take the shown data; resize scales every node kind (`Grab::scale_only`); drawing tools are refused at `set_tool`, path editing at Enter, and a double-click only selects one level deeper. Delete deletes selected keys before nodes.
- **Projection patching** (`Projection::patch_animations`): when every animation of the artboard still has the same tracks in order (targets resolved like the loader, `target_of`), the template's animation data and each track's `times`, `values` and `eases` are rewritten and the curve table is rebuilt in key order, deduplicated as the loader does, so a patched template equals a fresh build (the randomized test checks it after every step). Otherwise, or when a track would not load, the artboard is rebuilt as before.
- **Choosing an animation:** the session's last-used one per artboard, else the saved `activeAnimation` if it belongs to the active artboard, else the first. `Workspace::animation` returns only a live animation, so an undo that removes the shown animation never leaves a stale key; the next collect chooses another. The chosen animation is written to `FileMeta::active_animation` (saved).
- **Playback** runs through `Projection::play`/`advance` (the runtime's `Instance`), so loop modes are the runtime's. A rebuild while playing stops it (the new instance is paused), and every edit pauses first anyway. Pausing, and the end of a one-shot, round the playhead to a frame. `ChangeSet` gained `time`, `mode` and `timeline`; played frames set none of them.
- **Timeline view:** fitted to the duration when the size or the animation changes (12 px padding each side); zoom 0.05–64 px per frame; panning keeps the start within the duration. Rows: layers with tracks, top-most first, each followed by its tracks in `PropPath` order; layers are expanded by default (collapsing is view state). Key marks are 6 px (layer summaries 4.5 px); hits within 6 px. Box select picks keys whose marks are inside; a summary counts as all its keys. A key drag moves every selected key by the same time delta, each landing on a frame (`move_keys`).
- **Copy/paste:** pasted keys keep their eases and are rounded to frames; a paste with no animation does nothing.
- **Measured** (native, `cargo run --release -p animate-editor --example bench`, 1,000 nodes, 300 tracks): Animate-mode drag update (keys an animated rotation) **0.105 ms** median, no rebuild (asserted); dragging all 600 keys 0.34 ms per update; a rebuild is 1.58 ms.

**Boundary (`json`, `EditorApp`):**

- Commands: `addAnimation { artboard, patch? }` ("Animation N", 1 s, 60 fps, loop; shown in Animate mode), `setAnimation { animation, patch: name, duration, fps, loop }`, `deleteAnimation`, `toggleKey { node, prop }`, `deleteKeys { keys }`, `setEase { keys, ease }` (`"linear"`, `"hold"` or points), `selectKeys { keys }`. `setNode` in Animate mode patches the shown data. Key IDs cross as decimal strings. Undo labels: "New animation", "Edit animation", "Delete animation", "Toggle key", "Delete keys", "Change interpolation", "Move keys", "Paste keys".
- Queries: `animations(artboard)`, `animate_state` (on, artboard, animation, time, fps, duration, loop, playing), `timeline_rows` (node, prop, label, type, id, expanded, selected, keyHere), `selected_keys`; `node` shows the shown values and gains `keyState` (`"key"` or `"track"` per animated property path).
- `EditorApp`: `frame(dt)` advances playback and returns whether it goes on; `set_animate`, `is_animate`, `choose_animation`, `set_time`, `step`, `go_to_start`, `go_to_end`, `play`, `pause`, `toggle_play`, `time`, `is_playing`, `copy_keys`, `paste_keys`, `set_timeline_canvas`, `set_timeline_size` (CSS px), `set_timeline_scroll`, `set_timeline_theme` (colors in `TimelineRole` order, font), `set_timeline_expanded`, `timeline_pointer_down/move/up`, `timeline_wheel`, `timeline_context_menu`, `timeline_cursor`, `set_preview_canvas`, `set_preview_size`. Dashed segments are drawn as short strokes (no `js-sys` for `setLineDash`).
- **Parity preview:** its own `CanvasRenderer` and `Scene` for the active artboard, rebuilt by projection revision, with geometry patches replayed; drawn whenever the GL canvas is, with the runtime's contain fit. Opening another document drops its scene (keys and revisions start over).

**`apps/editor`:**

- **Slices added:** `entities/animation` (animate state, animations, timeline rows, key-toggle helper), `features/switch-mode` (the Design | Animate switch, in the toolbar's right group), `features/playback` (controls, the frame field updated through a ref from `Engine.onFrame`, shortcuts), `features/edit-animation` (animation picker with new, rename, delete; duration, fps and loop fields, scrubbable as gestures), `features/edit-keys` (the keys' context menu, Ctrl/Cmd+C and V), `widgets/timeline`. `features/view-options` gained the Canvas2D preview option and `PreviewPanel` (in the viewport). `shared/ui` gained `KeyToggle`, `NumberField`'s `adornment` and `disabledReason`, and a bottom side for `SidePanel` (the timeline: 240 px, 120–560, `animate.timelineHeight`). `shared/engine` gained `mountTimeline`, `Engine.onFrame`, the timeline canvas, and `useQuery` over several topics.
- **Topics:** `animate`, `animations`, `timeline`, and `animated` (anything that changes what Animate mode shows: time, mode, keys); node queries subscribe to their node topic and `animated`. A mode change is a `project` change (the saved active animation).
- **Frame loop:** while playing, each frame asks for the next; `dt` comes from rAF timestamps, 0 on the first frame, at most 0.25 s.
- **Inspector in Animate mode:** key toggles on X, Y, rotation, scale, opacity, solid paint colors and stroke widths; W, H, R, gradient geometry, paint type, add/remove paint or stop, cap and join are disabled with "Not animatable" as the tooltip. The path section's fill rule and the artboard form stay enabled; their edits are refused with the status message.
- **Shortcuts:** Shift+Space, `,` `.` Home End (capture phase, Animate mode only; plain Space still pans), Ctrl/Cmd+C and V for keys in Animate mode.
- `--playhead` theme token (`#f24822`).

**Measured:** editor wasm 288.6 → **338.9 KB gzipped** (+50.3 KB; 832.2 KB raw), of which `animate-render-canvas2d` is **6.8 KB** (332.0 KB without it). Runtime unchanged at 152.5 KB (the runtime wasm is byte-identical to milestone 5's).

**Stress test during this milestone:** median 8.0–10.9 ms, p95 12.8–16.9 ms locally, above the 8 ms limit, while other applications kept the CPU at 38–77 %. A runtime wasm built from the milestone 5 commit in a separate worktree has the same SHA-256 as this milestone's, and the runtime's TypeScript is unchanged, so this is machine load (as in milestone 3).

**Tests:** `crates/editor/tests/animate.rs` (12: entering and leaving Animate mode, a new animation for an empty artboard, keyed drags as one step, patching without rebuild, key IDs and eases kept, resize as scale, refused structure edits, inspector JSON at the playhead, toggles, eases and deletes, playback and loop modes, frame snapping, new animations and undo), `crates/editor/tests/timeline.rs` (11: rows, the lanes display list against `tests/timeline.golden`, scrub, click and Shift-click, box select, key drag with and without snapping, replacing a key, Escape, copy and paste across layers and times, the context menu, zoom), unit tests for frame ticks; the randomized test gained an Animate-mode step (keyed edits as transactions and gestures, a refused structure edit) and a key step (eases, key moves). Vitest covers the new topics. Playwright `animate.spec.ts` (project `editor`): keyframe in Animate mode, scrub and play (pixels at two times, the frame display after pausing); key drag on the timeline with undo (pixels); the interpolation menu, a refused delete with its message, and Design mode showing base values; the Canvas2D preview against the expected pixels at two times.

### Milestone 7 — settled details

Implemented as planned in "Milestone 7 plan" (section 10), with the curve editor in its own panel and the easings.net family in the presets (both decided at review). What the plan left open or the implementation settled:

**Native (`animate-editor`):**

- **Modules:** `easing` (`PRESETS`: 30 presets in menu order, `preset_named`, `preset_of`, `same_ease` within 1e-4, `LINEAR_AS_CUBIC`), `workspace/graph` (shown tracks, value view, segments in screen space, hit testing, the Curves panel's pointer, wheel, context menu and cursor, display list). The milestone 6 `EASE_IN`/`EASE_OUT`/`EASE_IN_OUT` constants are gone (the presets replace them).
- **`move_keys(ids, dt, dv, fps)`**: a value delta for number keys; a non-zero `dv` on a color key is refused ("Color keys have no value to drag."). A value-only drag (no horizontal travel) passes no `fps`, so off-frame keys keep their times.
- **Shown tracks:** `curve_tracks()` returns the number tracks to draw and how many color tracks were left out. Track order is the track list's (layers top first, then property order), collapsed layers included. The pick (`select_track`, toggled with Shift or Ctrl/Cmd) is dropped when the node selection changes (checked in `Workspace::collect`). A click on a node row therefore shows that layer's number tracks. `select_curve_keys` (the legend) selects every key of a track.
- **Value view:** fitted when the set of shown tracks changes or the panel's height changes. The fit includes cubic handle values. When a flat segment exists, the top padding grows by the 48 px box. A single value (or all equal) gets ±max(10 %, 1) around it. Value zoom is 1e-4 to 1e6 px per unit. Grid steps are 1, 2 or 5 × 10ⁿ, at least 30 px apart, with labels at the left edge (no "-0").
- **Drawing:** a segment is one `Curve` item (controls on the ends for a straight line). Hold is a solid flat line plus a dashed vertical step. The flat extensions before the first key and after the last are dashed. Selected keys are drawn after the others, because curves often share a key's place (ease presets on equal end values). Handles are hidden on Hold segments and on zero-length segments (two keys at one time, a jump). The flat box is a `FlatBox` rect, the normalized ease is dashed in the `Handle` role, and the in handle hangs from the box's top-right corner.
- **Interactions:** a press on a segment selects both of its keys and drags them like keys. Shift-drag keeps the axis the pointer moved along most, measured from the press. The middle button or Space pans both axes (time through `timeline_wheel`, so the lanes follow). Handle drags keep the segment's frame from the press: the ends, the flat flag, and the line's screen y for the box.
- **One dirty flag for both canvases** (instead of the plan's own flag): the time view is shared, so a time pan or zoom needs both redrawn anyway; a value pan redraws the lanes too, which is cheap. `editor-wasm` draws the curves only while their size is non-zero (the panel is mounted).
- **Not done from the plan:** the slightly thicker hovered curve. The cursor already changes over keys, handles and curves.

**Boundary (`json`, `EditorApp`):**

- Queries: `ease_presets` (name, label, group, family, ease in the file's form), `key_ease` (keys, segments, the common ease or `null`, `mixed`, the matching preset name), `curve_tracks` (`tracks`: node, prop, label, layer name/type/id, color role; `colors`). `timeline_rows` gains `trackSelected` and `graph`.
- `EditorApp`: `set_curves_canvas`, `set_curves_size` (0 while hidden), `curves_pointer_down/move/up`, `curves_wheel(dx, dy, x, y, flags)`, `curves_context_menu`, `curves_cursor`, `fit_curves`, `select_track`, `select_curve_keys`, `curve_tracks`, `key_ease`, `ease_presets`. `TimelineRole` gains `grid`, `curve`, `curve-x`, `curve-y`, `handle` and `flat-box`, appended in that order, so `set_timeline_theme` takes 18 colors. `TimelineItem` gains `Curve` and `Handle`. The lanes and the curves share one replay function. Dashed curves are drawn as short strokes over 24 sampled points, with the dash phase carried across pieces.
- No new command: handle drags and the panel use `setEase` (as gestures where they drag or scrub).

**`apps/editor`:**

- **Slices:**
  - `widgets/curves` (`CurvesPanel`: a 224 px legend column matching the track list, with a Fit button in its header, and the curves canvas wrapped in the keys' context menu; hints for no animation, colors only, and nothing selected).
  - `features/edit-interpolation` (`InterpolationSection`: the Hold | Linear | Cubic switch, the preset dropdown with the "More" families as submenus, the `CurvePreview` SVG (160 × 120, range at least −0.25…1.25, frozen during a drag), four `NumberField`s with x clamped to [0, 1]; "Mixed" shows a note instead of numbers; the last key's note).
  - `entities/animation` `model/eases.ts` (`easePresets`, `usePresetMenu`, `useKeyEase`, `useCurveTracks`, `setSelectedEase`, `cubicOf`).
  - `features/view-options` (the `curves` option, `CurvesToggle`, the View menu's "Curves panel").
  - `features/edit-keys`: the presets as checkbox items, with "More" as a submenu.
  - `shared/engine/curves.ts` (`mountCurves`, which handles `F` while hovered and the middle-button pan).
  - `shared/ui` exports the menus' submenu parts and `ContextMenuCheckboxItem`.
- **Layout:** the Curves panel is a bottom `SidePanel` above the timeline (220 px, 120–600, `animate.curvesHeight`). Selecting a property row in the track list sets the curve pick: a plain click picks that row, Shift or Ctrl/Cmd adds or removes it. A dot marks rows shown in the graph. The interpolation section is the first in the inspector in Animate mode while keys are selected.
- **Theme tokens:** `--curve`, `--curve-x` (`#f2545b`) and `--curve-y` (`#3ecf8e`), as Tailwind colors too (legend swatches).

**Measured:**

- Native bench (1,000 nodes, 300 tracks): curve handle drag update **0.126 ms** median (p95 0.163), no rebuild (asserted); the curves display list with 20 shown tracks takes 0.203 ms.
- Browser (release build, SwiftShader, `easing` fixture): a handle drag update averages 0.02 ms, and with the redraw of the GL canvas, the lanes and the curves 0.46–0.76 ms.
- Editor wasm 338.9 → **354.5 KB gzipped** (+15.6 KB; 871.0 KB raw).
- Runtime unchanged at 152.5 KB; its wasm is byte-identical to milestone 6's (same SHA-256).

**Stress test during this milestone:** it failed locally on p95 (8.3–9.7 ms; medians 4.5–6.0 ms) in most runs, and passed in others (p95 4.1–4.2 ms), with the CPU at 5–38 % around the runs. A build of the milestone 6 commit in a separate worktree has a byte-identical runtime wasm and stress page. Run alternately with this milestone, it showed the same two outcomes (HEAD p95 4.2 / 8.9 / 9.5 ms; this milestone 4.2 / 9.1 / 9.7 ms). So the failures come from this machine's state, not this milestone.

**Tests:**

- `crates/editor/tests/graph.rs` (13):
  - shown tracks, the pick and the selection rule;
  - the display list against `tests/graph.golden`;
  - handle drags (overshoot, x clamped, in handle, one step, no rebuild, undo);
  - Linear to cubic; the flat box;
  - Alt for a handle on its key;
  - key drags in time and value (frame snapping, Shift, Ctrl);
  - only shown keys move;
  - segment clicks, Shift-clicks, box select;
  - Escape; the context menu;
  - zoom, pan and fit (time shared with the lanes);
  - the interpolation queries.
- Unit tests: presets (valid, unique, 21 in "More"), value steps and labels, cubic points.
- The randomized test gained a curve step: handle-drag gestures with overshooting eases, and key drags in time and value with and without frame snapping, checked against fresh builds at every update.
- Playwright `curves.spec.ts` (project `editor`, 1200 × 900 viewport):
  - the panel above the timeline, with aligned time columns and the track pick;
  - a handle drag changing the rect's pixels at frame 15, with undo;
  - a key value drag;
  - the interpolation panel's Back out preset (pixels), a "More" family, a typed X1 and a preview handle drag.
- `animate.spec.ts` now finds the presets as `menuitemcheckbox`.
- **Context menus (fix after CI):** Linux opens a context menu on press; a tall menu shifted to fit put an item under the pointer, and the right-click's release selected it (Radix items select on pointer-up). `ContextMenuContent` (`shared/ui`) now ignores right-button releases, so a right-drag-release no longer picks an item.

### Copy, paste, delete and duplicate — settled details

Added after milestone 7 at the user's request.

- **Clipboard** (`animate_editor::clipboard`, in the workspace, not the system clipboard): the selected nodes of the first node's artboard, top-level only, in paint order, each with its subtree and its tracks in every animation of that artboard.
- **Paste** goes right above the first selected node, in its parent; with no node selected, on top of the selected or active artboard (else the one copied from). The pasted nodes keep their tracks (with new key IDs) in the artboard they were copied from and lose them elsewhere. Taken IDs are replaced as in `add_node`. The pasted nodes become the selection; "Paste" is one undo step.
- **Delete** in Animate mode removes the nodes with their tracks; undo brings both back.
- **Modes:** copy, paste, delete and duplicate work in both modes (paste and duplicate insert through `insert_node`, which skips the Design-only check). A pasted node shows its base values plus its tracks at the playhead, as the original does.
- **Alt-drag** on the canvas (Alt held when the drag passes the threshold) duplicates the dragged nodes, each right above its original, and moves the copies; the originals stay. One undo step, "Duplicate"; Escape undoes all of it. `Editor::begin_with` gives a gesture a fixed first part (the duplicate) that updates do not replay, so the projection is rebuilt once and then patched (tested).
- **Ctrl/Cmd+C** copies the selected keys in Animate mode when keys are selected, else the selected layers; **Ctrl/Cmd+V** pastes whichever was copied last (keys need Animate mode, with a hint otherwise). The keys menu keeps its own Copy and Paste of keys. One handler (`features/edit-structure`, `useClipboardShortcuts`) replaced the keys-only one.
- **Selecting keys on the timeline selects their layers** (click, Shift-click, box select, right-click; top-most first). Before, the previous layer stayed selected, and pasting keys copied from one layer went onto that other layer (the paste rule: one source layer, one other selected layer). A click on an empty lane spot clears the keys and keeps the layers. The curve editor is unchanged: it only shows keys of layers already selected, and changing the selection there would change its shown curves.
- **Double-click on a key** in the lanes (or a layer row's summary) selects it with its layer and moves the playhead to its time; not an undo step. The inspector's **Key section** (above Interpolation, `features/edit-interpolation`) shows the selection's layer and property ("Rectangle rect · X"), its frame (when the keys share one) and its value (a number in the inspector's units, percent for opacity, scale and stop offsets; a hex color for color tracks; "different values" when mixed). Editing them is the `setKeys` command (one undo step, "Edit keys"): `Tx::set_keys_time` moves keys that share a time to a frame (refused otherwise), `Tx::set_key_value` sets values (the wrong kind is refused). The double-click scrolls the section into view; the inspector cannot be hidden, so there is nothing to open.
- **Menus:** the layers panel and canvas context menu start with Copy, Paste (enabled when something is copied) and Delete, then the structure groups. The Object menu is unchanged.
- **Tests:** `tests/clipboard.rs` (paste with tracks in both modes, paste into another artboard, delete in Animate mode, Alt-drag in both modes, rebuild once then patch, Escape mid-drag, paste dispatch); the randomized test gained a paste/duplicate step (gestures with updates, cancel) in either mode, and its Animate step now checks that Group is refused. Playwright: `tools.spec.ts` (copy from the canvas menu, paste and delete from the layers menu, Alt-drag with pixels and undo) and `animate.spec.ts` (delete in Animate mode with undo; Ctrl+C/V copies a layer with its track).

### Milestone 8 — settled details

Implemented as planned in "Milestone 8 plan" (section 10). What the plan left open or the implementation settled:

**Native (`animate-editor`):**

- **Modules:**
  - `svg`: `parse`, `SvgImport`, `SvgInfo`, `Placement`, `SvgTarget`, `SvgResult`, `base_name`, `Tx::import_svg`.
  - `svg::map`: the `Mapper`.
  - `svg::report`: `Kind`, `Effect`, `ReportItem`.
  - `svg::dump`: the golden text.
  - `workspace/import`: target, placement, one undo step, camera.
- **`usvg` 0.50** with `default-features = false` (no `text`, fonts, `svgz` or `writer`). Images are never loaded: both href resolvers return nothing.
- **Groups `usvg` makes:** `usvg` wraps an element that has a transform, opacity, clip, mask, filter or blend mode in an anonymous group.
  - Folded into its one child: the transform whenever the product has no skew; the opacity into a group or a single-paint shape.
  - The `viewBox` group around the whole file folds into the import group, which therefore carries the `viewBox` scale (for example `scaleX=0.5`).
- **Generated IDs:** `usvg` makes up clip paths for `<symbol>` and nested `<svg>` viewports (`clipPath1`…). A clip or mask ID names a layer only when it occurs in the source; the XML scan collects the source's IDs.
- **Report IDs:** for an anonymous wrapper group, the report lists its element's ID.
- **Report kinds:** the plan's list plus `foreign-object`. The scan counts `<text>`, `<image>` and `<foreignObject>` in the SVG namespace:
  - not under `display="none"`, and not nested in text or a `foreignObject`;
  - each element once, even when `<use>` repeats it.
  - Items list the dropped ones first, then the approximated ones.
- **Paints:**
  - A degenerate linear gradient (start = end, or a singular transform) becomes its last stop's color, as SVG paints it.
  - Stop offsets are clamped so they never decrease.
  - Stroke widths are multiplied by √|det| of the baked matrix, which is exact under uniform scale.
- **Nothing to import** (only text, for example) is refused with "Nothing in this SVG can be imported."; the dialog disables Import.
- **The active artboard:**
  - An import collects its changes at once, as JSON edits do, so the active artboard follows the new selection before the host queries it.
  - Undoing an import (or `addArtboard`) into a new artboard detached the active artboard; `Workspace::collect` now falls back to the first artboard.
- **Insert performance:** inserting copied subtrees (paste, duplicate, import) collects the artboard's IDs once in an `IdPool` and assigns fresh IDs in the same `n` + base-36 order as before. It used to scan the artboard per node: 219 → 9 ms for a 7,571-layer import (native).
- **`io::next_artboard_position`** is shared by `addArtboard` and the import.

**Boundary (`json`, `EditorApp`):**

- `inspect_svg(bytes, name)`: `SvgInfo` or `{ error }`; edits nothing.
- `import_svg(bytes, name, options)`:
  - Options: `{ target: "artboard", artboard? }`, `{ target: "new" }` or `{ target: "point", at: [x, y] }`, plus `paste`. Unknown fields and targets are errors.
  - Returns `{ info, artboard, node, newArtboard }` or `{ error }`.
- Undo labels: "Import SVG", "Paste SVG".

**`apps/editor`:**

- **`features/import-svg`:**
  - `model/import`: the import dialog's pending file, Import SVG… through `openSvgFile`, the target remembered in `animate.importTarget`, and Ctrl/Cmd+Shift+K.
  - `model/drop`: drops on the viewport.
  - `ui`: the import dialog, the report list, and Details in the status bar.
  - The dialog stays mounted when the status message times out.
- **`shared/engine`:** `Engine.inspectSvg` and `Engine.importSvg`, the store's `lastImport` with topic `import`, and `Status.details`.
  - Status text: "Imported icon.svg", or "Imported icon.svg; some of it was left out or approximated" with Details. A paste says "Pasted SVG".
- **`shared/lib`:** `openSvgFile` (shares a picker with `openFile`), `looksLikeSvg`, `isSvgFile`.
- **`shared/ui`:** shadcn's `radio-group` (its `cn` import pointed at `@/shared/lib`), and `ScrollArea` gained `viewportRef` and `onViewportScroll`.
- **Copy and paste** moved from `keydown` to the `copy` and `paste` events (`features/edit-structure`; the decision is the pure `lib/paste.ts`, tested with Vitest). A copy that copied nothing leaves the browser's default copy alone.
- **Drops:** several files are imported in order, one undo step each. A second file dropped on empty canvas lands in the artboard the first one made.

**Performance with large imports** (added at the user's report: a 5,031-path Inkscape export, 7,571 layers, "everything lags"; release build, SwiftShader, long tasks):

| Action | Before | After |
|---|---|---|
| Rows mounted with the big group expanded | 5,039 | 40 |
| Clicking a layer row | 750–2,100 ms | under 50 ms |
| Clicking the canvas | ~680 ms | under 50 ms |
| Dragging a shape | ~300 ms per pointer move | ~110 ms for the whole 15-move drag |
| Import | 445 ms | 94 ms |

- **The layers panel renders only the rows in view:** 28 px rows, 12 rows of overscan, all artboards flattened into one list. `useLayerDrag` now covers every artboard in one hook; `useLayerTrees` reads every artboard's tree in one query.
- **Context menus:** every row's `SelectionContextMenu` used to compute the structure actions, reading the selected nodes' JSON on every edit. They now mount only while a menu is open.
- **Debug builds:** `pnpm dev:editor` builds the editor wasm with `--dev`, which is 10–15× slower on the same flows: import 1.5 s, a drag or 30 hover moves about 4 s. Judge performance on a release build (`pnpm build:editor-wasm`, then `pnpm --filter @ani-mate/editor dev`).
- **Still open:** a hover or selection change redraws all artwork (section 9).

**Measured:**

- **Editor wasm:** 365.8 → **523.1 KB gzipped** (+157.3 KB; 897.4 → 1,248.3 KB raw).
  - `usvg` alone is +138.8 KB, measured with a probe export before the mapping existed.
  - Soft budget 2 MB.
- **Runtime:** unchanged at 152.5 KB. Its wasm is byte-identical to HEAD's (same SHA-256), and `cargo tree -p animate-runtime-wasm --target wasm32-unknown-unknown -i usvg` finds nothing.
- **Native bench** (`cargo run --release -p animate-editor --example bench`), with a generated SVG of 2,000 paths (226 KB, 2,241 layers):
  - Parse and map: 12.1 ms median on a quiet machine.
  - Import plus undo into the 1,000-node document: 62.7 ms before the `IdPool`, 39.1 ms after, measured at 41 % CPU load from other applications (`open` was 2.3× its quiet time in the same run).
- **The 7,571-layer example in the browser** (release): parse 78–123 ms, import 94 ms, first frame about 100 ms (SwiftShader), a full redraw about 7 ms.
- **Chrome comparison** (`svg.spec.ts`, four fixtures, three runs in a row): no pixel away from edges above 16/255; mean difference 0.6–0.95/255; 1.0–2.0 % of pixels above 16/255, all at edges.
- **Visual check** of downloaded real-world files (not committed), next to Chrome at the same scale:
  - Lucide icons (round caps, `currentColor`), the React logo (negative `viewBox`, rotated stroked ellipses), the US flag (nested `<use>`), the Brazil flag (`<use>` with a clip, text as paths), a Ford Focus drawing (566 layers of gradients) and the 7,571-layer example: no difference away from edges beyond 3 pixels.
  - Firefox logo: 10 stretched radials, approximated as reported; visibly close.
  - The SVG tiger has `height` but no `width` or `viewBox`. `usvg` frames it to its content at one unit per pixel, while Chrome's `<img>` scales it into the box; the shapes and paints match.

**Browser test failures under load during this milestone:**

- **Stress test:** it failed on this machine with other applications keeping the CPU at 49–54 %. Run alternately with a build of HEAD in a separate worktree (the runtime wasm has the same SHA-256 in both):
  - HEAD: median 8.6 and 9.8 ms, p95 23.4 and 21.9 ms;
  - this milestone: median 9.7 and 10.3 ms, p95 21.3 and 22.6 ms.
  - So the failures are machine load, as in milestones 6 and 7.
- **Editor project:** with the default worker count under the same load, one to five tests per run time out at their first step (the editor canvas not visible within 5 s), a different set each run. HEAD does the same (1 and 3 failures in alternating runs; this milestone 4, then 0). With `--workers=2` all 30 pass.

**Tests:**

- **`crates/editor/tests/svg.rs` (9):**
  - goldens of every `fixtures/svg` file (`<name>.import.golden`, `UPDATE_GOLDEN=1`);
  - only `masks`, `paints` and `unsupported` report anything;
  - every fixture into an artboard and as a new artboard: loads, exports, projections fresh, one undo step, undo and redo give back the project file;
  - targets and placement;
  - Animate mode;
  - errors;
  - IDs and names;
  - the JSON boundary;
  - the camera.
- **Unit tests** in `svg` and `svg::map`:
  - linear gradients sampled under skew;
  - radial approximations;
  - clip union and the overlap rule;
  - quadratics and closing points;
  - the scan;
  - `.svgz` and bad input.
- **The randomized test** gained an import step (four fixtures, either mode, into an artboard or a new one). It is skipped in documents over 60 layers, so the 4,000-step run stays near 8 s in debug.
- **Vitest:** `features/edit-structure/lib/paste.test.ts`.
- **Playwright `svg.spec.ts` (project `editor`, 7 tests):**
  - the four exact fixtures against Chrome;
  - the dialog and report with Ctrl+Shift+K, Details and undo;
  - paste of SVG text against the copy marker;
  - drops on an artboard, on empty canvas, and of a non-SVG file.
  - Event coordinates are whole pixels, so drop positions are checked within one screen pixel.

## 9. Open items

- **WebGL context loss** stays unhandled (Phase 1 §9, left for later by decision). The editor keeps one context open for hours, so this is a real risk there; it shows a reload message, and autosave limits the damage.
- **`usvg` size:** measured in milestone 8, +138.8 KB gzipped. The editor wasm is now 523.1 KB, under the 2 MB soft budget.
- **Redraws on hover and selection (milestone 8):** a change that only moves the overlay (hover outline, selection) redraws every artboard's artwork. With 5,000 paths that is about 7 ms of draw calls, plus GPU time; under SwiftShader, 60–110 ms per hover change. An artwork render target (redraw the artwork only when the document or camera changes, else composite the cached texture and draw the overlay) would make these constant-time. Section 8 defers this cache to Phase 4/6 unless the budgets are missed. The milestone 9 benchmarks measure it on WebGL2.
- **GL strokes draw their mesh twice** (section 6.3, milestone 1). The stress test uses Canvas2D, so this is not measured yet; the milestone 9 editor benchmarks run on WebGL2 and will show it.
- The Phase 1 open items (Chrome's intermittent blit warning, Linux baselines, stress p95) are unchanged.

## 10. Milestones

Each milestone ends with all CI checks green and a visual check in the browser (CLAUDE.md working notes).

1. ✅ **Format: clips and contours.** `contours` and `clip` in `animate-format` and the `animate-core` loader; multi-contour `build_path`; `Renderer::push_clip`/`pop_clip` in `Scene`, GL and Canvas2D; artboard clipping in `Scene` (section 6.4); fixtures, goldens, Windows snapshots, parity; `editor` feature with `Serialize` and extension keys. Measured runtime size and stress test (section 6.3).
2. ✅ **Editor core (native).** `animate-editor` document, ops, transactions, history, selection, projection, open/save/export serialization; randomized undo test; projection-equivalence tests over all fixtures. No UI. Settled details and timings in section 1.3. Commands so far: artboards, nodes (add, set, delete, move), animations, keys and tracks; the rest (group, align, clip, paste...) come with the tools that use them.
3. ✅ **App shell and viewport.** Settled details, sizes and checks in "Milestone 3 — settled details" (end of section 8). `apps/editor` scaffold (Vite, React, Tailwind, shadcn, FSD + Steiger), `editor-wasm` bindings and change-set store, WebGL2 infinite canvas with all artboards, pan/zoom, overlay, select/move/resize/rotate and marquee, layers panel, inspector (transform, opacity, fills, strokes, gradients), artboard list, undo/redo, core shortcuts.
4. ✅ **Persistence and export.** ProjectStore with IndexedDB autosave, projects page (routes in "Milestone 4 — settled details", end of section 8), open/save with File System Access and fallbacks, `.anim` export with load check.
5. ✅ **Drawing tools.** Rectangle and ellipse tools, pen tool and path editing (handle modes, contours), group/ungroup, make clip/release, convert to path, snapping with the R-tree (pixels, objects, artboards), rulers and guides with guide snapping. Plan below; settled details, sizes and tests in "Milestone 5 — settled details" (end of section 8).
6. ✅ **Animate.** Design/Animate modes, animation list, timeline (track list, key lanes, ruler, playhead, scrubbing, playback, key select/drag/copy, interpolation, frame snapping), Canvas2D parity preview. Plan below; settled details, sizes and tests in "Milestone 6 — settled details" (end of section 8).
7. ✅ **Curve editor.** Value graph in a Curves panel above the timeline, handle editing, flat-segment box, key drags in time and value, presets (with the easings.net family), interpolation panel. Plan below; settled details, sizes and tests in "Milestone 7 — settled details" (end of section 8).
8. ✅ **SVG import.** `usvg` mapping, gradient transforms, clip paths, import report, paste; size measured; browser comparison against Chrome's SVG rendering. Plan below; settled details, sizes and tests in "Milestone 8 — settled details" (end of section 8).
9. **Hardening.** Benchmark document and editor performance tests in CI, the remaining Playwright flows (WYSIWYG check), README roadmap Status and CLAUDE.md updates. Plan below.

### Milestone 5 plan — approved

Order of work. Each step ends with native tests (scripted pointer sequences, checked against the document and against undo), its JSON commands, its UI, and a look in the browser.

1. **Shape tools** (rectangle, ellipse) and the tool plumbing (tool enum, shortcuts, toolbar, cursors).
2. **Snapping** with `rstar` (pixels, objects, artboards), applied to move, resize and drawing. Measure the editor wasm before and after `rstar`.
3. **Multi-selection resize and rotate** (deferred from milestone 3), snapped like single nodes.
4. **Group / ungroup, make clip / release** (commands, JSON, shortcuts, layers-panel context menu).
5. **Pen tool and path edit mode** (vertices, handles, handle modes, contours, fill rule).
6. **Rulers and guides** (display list, Canvas2D strips, guide drags, guide snapping).
7. **Playwright flows, all checks, doc updates.**

Recommendations for the open details:

**Shape tools (R, O).**
- Drag draws from corner to corner; Shift makes a square or circle; Alt draws from the center. A click without a drag makes a 100 × 100 shape with its top-left at the click.
- While dragging, the shape is previewed in the overlay (its fill plus an accent outline); on release one transaction adds the node. No node is created per pointer move, so no rebuild per move and no burnt slot-map keys.
- The node goes on top of the root nodes of the artboard under the press point (not into a selected group; the layers panel can move it). A press outside every artboard draws nothing and says "Draw inside an artboard" in the status bar.
- Rects and ellipses are centered on their transform, so `x, y` = box center, `w, h` = box size, rotation 0. Default fill `#D9D9D9`, no stroke, no name (the layers panel shows the type).
- After one shape the tool returns to Select with the new shape selected (Figma).

**Snapping.**
- **Threshold** 6 CSS px, so it is the same at every zoom.
- **Targets:** guides; artboard edges and centers; for every visible node, the edges and center of its canvas bounding box (rotated nodes use their axis-aligned bounds). The moving nodes and their descendants are not targets. Targets are collected once when a drag starts into an `rstar` R-tree of boxes; each move queries the boxes within the viewport, so off-screen objects never snap. Point snapping (pen clicks, vertex and handle drags) also uses an R-tree of points (vertices, box corners and centers) with `nearest_neighbor`.
- **What snaps:** move (the selection box's left/center/right and top/middle/bottom), resize (the dragged edges), drawing (the current corner), pen and vertex drags (the point, to points first, then to x/y lines), guide drags. Rotation is not snapped (Shift: 15° as before). Resizing a node rotated in canvas space (not a multiple of 90°) only pixel-snaps.
- **Priority per axis:** the nearest candidate wins; at equal distance, guides beat object and artboard lines, and edges beat centers. Point snapping beats line snapping.
- **Pixel snapping** rounds to whole units in the artboard's space (the numbers the inspector shows), after object snapping, on any axis that did not object-snap.
- **Snap lines** in the overlay (red, 1 px) through the snapped edge, spanning the moving box and the target box.
- **Settings:** "Snap to pixels" and "Snap to objects" (objects, artboards and guides) toggles in a View menu, both on by default, kept per browser in `localStorage` (a viewer convenience, not project data) and passed to Rust. Holding Ctrl/Cmd during a drag turns snapping off for that move.

**Multi-selection resize and rotate.** The selection box (axis-aligned in canvas space) gets the 8 handles and the rotation zones.
- Resize scales about the opposite handle: every node's box center moves with the scale. Nodes whose canvas rotation is a multiple of 90° resize exactly (rect/ellipse `w`/`h`, path vertices, group scale, as for one node). Other nodes cannot take a non-uniform canvas-space scale without skew, so their own axes get the projected factors (`sx' = hypot(sx·cos θ, sy·sin θ)`, likewise for y); Shift (uniform) is exact for all.
- Rotate turns every node around the box center: rotation += delta (the sign flips under a mirrored parent), position rotated about the center.

**Group (Ctrl+G) / ungroup (Ctrl+Shift+G).**
- Group: the selected nodes (one artboard; locked nodes refuse) go into a new group placed where the top-most selected node was (its parent, its index), keeping their relative paint order.
- The group's transform is a translation to the center of the children's bounds (in the parent's space); children are shifted by the opposite offset, and their `x`/`y` keys by the same offset. So the group's own origin is its center, and rotating or scaling it in the timeline later pivots there. (Alternative: an identity group transform, with no shifting, but the group's pivot would then be the artboard's origin.)
- Nodes from other parents keep their canvas placement: the new local transform is `G⁻¹ · P · L`, decomposed into x/y/rotation/scale. If that needs a skew, or would change a node with rotation or scale tracks other than by a translation, grouping is refused with a status message.
- Ungroup: the children move to the group's place in its parent, with the group's transform baked in (`G · L`; same skew and track rules) and the group's opacity multiplied into theirs (differs only where children overlap, because of the group-opacity layer rule). Refused when the group itself has tracks, or contains a clip ("release the clip first"). Selection: the new group, or the former children.

**Make clip / release (Ctrl+Alt+M toggles; also in the context menu).**
- Two or more nodes: grouped as above, and the bottom-most (in paint order) becomes the clip (`clip: true`); it must be a shape, otherwise refused. One selected shape: `clip` is set on it in place (it clips its later siblings, §6.1).
- Release: on a clip shape, or a group whose first child is a clip: `clip: false`, so its paints show again; the group stays (as in Figma). The selection does not change.

**Pen tool (P).**
- Click adds a corner vertex. Press and drag adds a smooth vertex: the out handle follows the pointer, the in handle mirrors it (`mirrored`); with Alt during the drag only the out handle moves (`detached`). Shift constrains the new segment or handle to 45° steps. The overlay previews the next segment from the last vertex to the pointer.
- Click (or drag) on the first vertex of the open contour closes it (the cursor shows the close hint, within 6 px).
- Enter or Escape ends an open contour and leaves it open; the pen stays on with the path selected. Escape with no open contour returns to Select.
- With one path selected, a click on empty space starts a new contour in that path (several contours per path, §6.2); clicking an endpoint of one of its open contours continues that contour (reversing it when the endpoint is the first vertex). With no path selected, the first click creates a new path node on top of the artboard's root nodes, with its transform at the first click and the vertices relative to it. Default paint: a 1 px black stroke, no fill.
- On the selected path: clicking a segment inserts a vertex without changing the shape (de Casteljau split); clicking an interior vertex removes it (Illustrator's pen).
- Every click or drag is one undo step ("Add point"); after an undo the pen continues from the new last vertex if the contour still exists.
- Points are converted into the path's local space through its inverse world matrix, so rotated or scaled paths work.

**Path edit mode.**
- Enter by double-clicking a path with the Select tool, or Enter with a path selected; leave with Escape, Enter, a double-click on empty space, or another tool. All vertices of every contour show; handles show for selected vertices and the neighboring handles of their segments.
- Vertex selection is editor state in `Selection` (§2.2) as (contour, index). Click selects, Shift toggles, a marquee selects vertices, Delete removes the selected vertices (a contour left empty is removed; a path left without contours is deleted).
- Dragging moves the selected vertices with their handles (snapped). Dragging a handle follows the vertex's mode: `mirrored` keeps the other handle opposite with the same length, `asymmetric` opposite with its own length, `detached` independent; a `corner` vertex that has handles (from a file) behaves as `detached`. Alt-dragging a handle switches its vertex to `detached`.
- Double-clicking a vertex toggles `corner` ↔ `mirrored`. Switching to `mirrored` or `asymmetric` makes the handles collinear (mirrored: average length); if there are no handles, they are created along the neighbors' direction at a third of the distance to each neighbor. `corner` removes both handles.
- Inspector "Point" section in edit mode: the mode toggle for the selected vertices, and X/Y for a single selected vertex. The path section gets a fill-rule toggle (`fillRule` in `setNode`), needed for holes.
- **Convert to path** (agreed): a command on selected rects and ellipses that replaces the geometry with the curves `build_path` produces (same look, same transform and paints). Double-clicking a rect or ellipse does not convert it silently.

**Rulers and guides.**
- Rulers: a 20 px top and left strip, Canvas2D, replayed by `editor-wasm` from a display list built by `animate-editor` (rects, lines, text; text-golden tested). Numbers are canvas units from the active artboard's top-left. Tick steps are 1, 2 or 5 × 10ⁿ units, chosen so labels are at least 50 px apart. The selection's extent is shaded in the accent color. Colors come from theme tokens passed by TS (§5.2). Shift+R shows/hides the rulers (`localStorage`).
- Guides belong to an artboard (as the format stores them) and are drawn across that artboard only. Drag from a ruler to create one: it goes to the artboard under the pointer, else to the active artboard if its position falls inside it on that axis, else nothing. With the Select tool, hovering a guide (4 px) shows a resize cursor and dragging moves it; dragging it back onto its ruler removes it. Guides snap to pixels and object lines while dragged and are snap targets themselves (priority above).
- A guide edit is one undo step (a `setArtboard` with the new guide list; the JSON patch gains `guides`). There is no guide selection, so `Selection` stays as it is.

**Shortcuts added:** R, O, P, Enter (edit path), Ctrl+G, Ctrl+Shift+G, Ctrl+Alt+M, Shift+R. Tool switches end any pen contour or edit mode.

**Boundary additions (JSON):** commands `group`, `ungroup`, `makeClip`, `releaseClip`, `setVertexMode`, `setVertex`, and `setNode`'s `fillRule`; `setArtboard`'s `guides`. Queries: `view` reports the new tools and whether path edit mode is on; `pathSelection` (node, selected vertices, their mode and position) for the inspector. `EditorApp` gains `set_snapping`, `set_theme`, ruler canvases and ruler pointer entry points.

**Not in this milestone:** blocking structure edits in Animate mode (milestone 6 builds the mode), combining paths into one, boolean operations.

### Milestone 6 plan — approved

Order of work. As in milestone 5, each step ends with native tests (scripted pointer sequences checked against the document and undo), its JSON boundary, its UI, and a look in the browser.

1. **Mode and keying core.** Workspace state (mode, animation, playhead), the shown values at the playhead, keyed edits and the Animate-mode blocks in `Tx`, animation commands, change set `time`/`mode`. Randomized test gains Animate-mode steps.
2. **Canvas tools and inspector in Animate mode.** Move, resize (as scale) and rotate key their properties as one gesture; the inspector shows values at the playhead with key toggles.
3. **Timeline model and display list** (`workspace/timeline.rs`): rows, time ruler, playhead, keys and segments; scrubbing, key select and box select, key drag with frame snapping, delete, copy/paste, interpolation. Text golden `tests/timeline.golden`.
4. **Playback:** `frame(dt)`, loop modes, the rAF loop.
5. **`editor-wasm`:** timeline canvas replay and theme, its pointer and wheel entry points, the Canvas2D parity preview (`animate-render-canvas2d`). Measure the editor wasm before and after.
6. **App:** mode switch, `widgets/timeline` (header with the animation list and controls, DOM track list, lanes canvas), inspector key toggles, key context menu, shortcuts, parity preview panel.
7. **Playwright flows, all checks, doc updates.**

Recommendations for the open details:

**Entering and leaving Animate mode.**
- A **Design | Animate** switch in the toolbar. Animate selects the active artboard's last-used animation in this session, else the saved `activeAnimation` if it belongs to that artboard, else its first one; an artboard with no animation gets "Animation 1" (1 s, 60 fps, loop) created as one undo step ("New animation"), so Animate mode always has a timeline when it can.
- The timeline panel exists only in Animate mode. Its header holds the **animation list** (a dropdown: the artboard's animations, New animation, Rename, Delete), so choosing another timeline is choosing from that list. Design leaves Animate mode; every artboard shows base values again.
- The timeline follows the active artboard (§5.1). If the selection moves to another artboard, that artboard's animation is chosen by the same rule, except that nothing is created: an artboard without animations shows an empty timeline with a "New animation" button, and canvas edits there are refused ("Create an animation first").
- Projects always open in Design mode. Mode, chosen animation and playhead are workspace state (not undoable); the chosen animation is still written to `activeAnimation` as before.
- Entering Animate mode switches to the Select tool, ends path editing and the pen.

**What an edit does in Animate mode.** Every edit goes through `Tx` with a keying context (animation, playhead time). `set_node` compares the new data with the **shown data** (base values with the animation sampled at the playhead by `animate_core::Track::sample`, so values match the preview exactly) and turns each changed animatable property into a key at the playhead:

| Change | In Animate mode |
|---|---|
| `x, y, rotation, scaleX, scaleY, originX, originY, opacity` | key at the playhead |
| solid fill/stroke color, stroke width, gradient stop color and offset | key (`fills.N.color`, `strokes.N.width`, `…stops.M.color/offset`) |
| `w, h, r`, contours and vertices, fill rule, paint kind or count, gradient points and radius, stroke cap/join/miter, `clip` | refused: "Size isn't animatable — switch to Design mode to change it" (worded per property) |
| name, `hidden`, `locked`, layer expansion, guides, artboard position | allowed; base data, no key |
| artboard size and background | refused (not animatable) |
| structure: add, delete, reorder, group/ungroup, clips, convert to path, drawing tools, pen, path editing | refused with the hint (the proposal of §1.4, adopted) |
| animation add, rename, delete, duration, fps, loop mode | allowed (undoable) |

- A key already at the playhead (same time within 1e-6 s) gets the new value and keeps its ease and `KeyId`. A new key is linear.
- **A new track at a playhead after 0 also gets a key at 0 with the value shown before the edit**, so "go to 1 s, drag the shape" makes motion at once. (Alternative: only the key at the playhead, which leaves the property constant until a second key is added.)
- Only changed properties are keyed: a Shift-constrained horizontal move keys `x` alone.
- Base values never change in Animate mode, except for the allowed fields above.
- **Resize in Animate mode scales**: since `w`/`h` are not animatable, the handles change `scaleX`/`scaleY` for every node (as for groups in Design mode), and the multi-selection box does the same. Rotate is unchanged.
- A drag or a scrubbed number is one gesture, so one undo step ("Move", "Resize", "Rotate", "Edit") whatever keys and tracks it made. Undo restores keys and the key selection, not the playhead.
- **Inspector:** shows the shown values; non-animatable fields are disabled with the hint as a tooltip. Each animatable field (transform, opacity, solid paint color, stroke width) gets a key toggle: filled diamond when a key is at the playhead (click removes it), hollow when the property is animated elsewhere (click adds a key with the shown value), faint when not animated (click adds a key, creating the track). Gradient stop keys come from editing values and appear in the timeline.

**Playhead and time.**
- The playhead is workspace state in seconds, per workspace (kept when switching animations, clamped to the duration). Scrubbing and stepping land on frames (`frame / fps`, fps default 60); playback runs in continuous time and **pausing rounds to the nearest frame**, so keys made after a pause land on frames.
- The canvas shows the active artboard's animation at the playhead (`Projection::seek`, no rebuild); other artboards show base values.
- Change set gains `time` (playhead set by a scrub, step, seek, pause or end of playback, not every played frame) and `mode` (mode or chosen animation). The time display in the header reads `app.time()` in the frame loop and writes it through a ref (§3); nothing in React re-renders per frame.

**Timeline layout** (a bottom panel across the full width, between the main row and the status bar; height 240 px by default, 120–560 px, resized from its top edge, kept in `localStorage` like the side panels):
- **Header (DOM):** animation dropdown; play/pause, step back/forward, go to start/end; the current frame (editable); duration (seconds), fps, loop mode (one-shot, loop, ping-pong).
- **Track list (DOM, 220 px):** one row per node with tracks in the animation (top-most first, like the layers panel, flat), each expandable into its property rows (label such as "X", "Fill 1 color", "Stop 2 offset", and the key toggle). Clicking a node row selects the node. Expansion is local state (not saved, not undoable). Rows are 24 px; the DOM list scrolls and sends its scroll position to Rust; the wheel over the lanes scrolls the DOM list, so both stay aligned.
- **Lanes (Canvas2D, display list from Rust):** a 24 px time ruler with frame numbers (steps 1, 2, 5 × 10ⁿ frames, labels at least 50 px apart, the rulers' rule), the area past the duration shaded, the playhead (accent line with a handle in the ruler), keys as diamonds (linear), squares (hold) and circles (cubic), selected keys in the accent color, and a thin bar between keys of one track (dashed after a hold key). Node rows show summary keys (one per distinct time of that node's keys). The view starts fitted to the duration; Ctrl/Cmd+wheel zooms time around the pointer, Shift+wheel pans it. Colors and font come from theme tokens via `set_timeline_theme` (like `set_ruler_theme`).

**Timeline interactions** (all in `animate-editor`; times snap to frames, Ctrl/Cmd during a drag turns snapping off as on the canvas):
- **Scrub:** press or drag in the ruler moves the playhead (pauses playback).
- **Select:** click a key selects it (Shift toggles); click a summary key selects that node's keys at that time; click empty lane space clears the key selection and starts a box select (Shift adds). Selecting keys keeps the node selection; selecting nodes on the canvas or in the layers panel clears the key selection (as `Selection::nodes` does now).
- **Drag** selected keys: one gesture ("Move keys"), times snapped to frames, clamped to ≥ 0 (past the duration is allowed, shown shaded). A moved key that lands on an unselected key of the same track replaces it. Escape cancels.
- **Delete/Backspace** deletes selected keys when any are selected (before nodes; in Animate mode nodes cannot be deleted anyway).
- **Copy/paste (Ctrl/Cmd+C, V):** an internal clipboard (not the system one, which waits for node copy/paste) of the selected keys with their `(node, prop)`, times relative to the earliest. Paste puts the earliest at the playhead. If the copied keys come from one node and exactly one other node is selected, they go to that node's same properties (refused with the loader's message if it lacks a paint); otherwise to their original nodes. Pasted keys replace keys at the same times and become the selection.
- **Interpolation:** right-click on keys (selecting the key first if unselected) opens a context menu: Hold, Linear, Ease in, Ease out, Ease in-out (CSS `ease-in`, `ease-out`, `ease-in-out` cubic presets), then Copy, Paste, Delete. It sets the ease of the segments that start at the selected keys, as one step ("Change interpolation"). The curve editor and its handle dragging stay in milestone 7.

**Playback.**
- Play/pause button; shortcuts: **Shift+Space** play/pause (Space stays pan), **, / .** one frame back/forward, **Home / End** start/end. Shortcuts act only in Animate mode and not while typing.
- Playback follows the animation's loop mode, like the runtime: one-shot stops at the end (Play at the end restarts from 0), loop wraps, ping-pong bounces. Pause keeps the playhead (rounded to a frame).
- `EditorApp::frame(dt)` advances playback and returns whether it is still playing; the engine keeps requesting frames while it is, with `dt` from rAF timestamps (0 on the first frame). The canvas, overlay (selection follows the animated shapes) and timeline redraw each played frame; panels do not.
- Any edit, a press on the canvas or the lanes, undo/redo, or a mode change pauses first.

**Canvas2D parity preview.** A "Canvas2D preview" toggle in the View menu (kept in `localStorage`) shows a floating panel in the viewport's bottom-right corner (240 px wide, artboard aspect, contain fit, labelled "Canvas2D"). `editor-wasm` draws the active artboard into it with `animate-render-canvas2d` (own `Scene`, synced by projection revision like the GL scenes) from the same instance, whenever the GL canvas redraws, so it shows the playhead and playback too.

**Boundary additions.**
- Commands: `addAnimation { artboard, patch? }` (selects it in Animate mode), `setAnimation { animation, patch: name, duration, fps, loop }`, `deleteAnimation`, `toggleKey { node, prop }` (at the playhead), `deleteKeys { keys }`, `setEase { keys, ease }`; `setNode` keys as above in Animate mode.
- `EditorApp`: `set_mode`, `set_animation`, `set_time`, `play`, `pause`, `step(frames)`, `time()`, `is_playing()`, `copy_keys`, `paste_keys`, timeline `set_timeline_canvas`, `set_timeline_size`, `set_timeline_scroll`, `set_timeline_theme`, `timeline_pointer_down/move/up`, `timeline_wheel`, `timeline_context_menu`, `set_preview_canvas`.
- Queries: `animations(artboard)`, `animate` (mode, animation, time, fps, duration, loop, playing), `timelineRows` (the rows the DOM list shows, in the order the canvas draws them), `node` gains per-field `keyState` in Animate mode.

**Key edits patch the projection's tracks in place (decided at review).** §1.2 rebuilt the projection for every key edit, which in Animate mode would mean a rebuild per drag update. Instead, after an edit the projection compares each animation of its artboard with the template's: when the set of tracks (targets, in order) is unchanged, it replaces only the `times`, `values` and `eases` of the tracks that differ (key counts may change; `find_key` copes with any cursor), appends new cubic curves to `Artboard::curves`, and calls `Instance::refresh`. A full rebuild remains only when a track is added or removed (the instance sizes its per-track cursors at creation), so at most once per gesture. No `animate-core` change; playback still runs through the runtime's `advance`/`apply`. Considered and rejected: rebuilding only the animations (a new `animate-core` entry point, still O(animation) per update), and applying the document's tracks from the editor as Rive's runtime applies its live keyframe objects (needs `Instance` setters and re-implements playback outside the runtime, against "one engine everywhere"). The bench gains an Animate-mode drag update, also timed in the browser.

`animate-render-canvas2d` in the editor wasm is measured when added (estimate: 15–30 KB gzipped).

**Not in this milestone:** curve editor and handle dragging (milestone 7), node copy/paste, onion skinning, work area (v1), per-key default ease settings.

### Milestone 7 plan — approved

Order of work. As in milestones 5 and 6, each step ends with native tests (scripted pointer sequences checked against the document and undo), its JSON boundary, its UI, and a look in the browser.

1. **Graph model and display list** (`workspace/graph.rs`, next to `workspace/timeline.rs`): the shown tracks, the value view, curves, keys, handles, the flat-segment box, value labels. Text golden `tests/graph.golden`.
2. **Editing core** (`keying`): ease handle writes and key value moves as checked edits on `Tx`; projection patched in place (no rebuild per update, asserted). The randomized test gains both edits.
3. **Graph interactions:** select and box select, key drag (time and value), handle drag (Linear → cubic, flat box), pan, zoom, fit, Escape, the context menu. One undo step per gesture.
4. **Presets and the interpolation panel's boundary** (`ease_presets`, the selected keys' ease query); the timeline's key menu gets the presets.
5. **`editor-wasm`:** the curves canvas (its own canvas and entry points, new display-list items, theme roles). Measure the editor wasm before and after. Bench: handle drag update.
6. **App:** `widgets/curves` (the Curves panel), its toggle, track row selection, `features/edit-interpolation` (the panel in the inspector), presets in the key menu and the graph's context menu.
7. **Playwright flows, all checks, doc updates.**

Recommendations for the open details:

**Where the curve editor lives: a separate Curves panel (decided at review).** Keys and curves are visible at once.
- **Placement:** docked in Animate mode as a full-width bottom panel **directly above the timeline** (a second `SidePanel` with the bottom side; height 220 px by default, 120–600, resized from its top edge, kept in `localStorage` as `animate.curvesHeight`). Shown or hidden by a **Curves** toggle button in the timeline header and in the View menu (`localStorage`); hidden by default. Floating or undocking the panel is not in this milestone.
- **Layout:** a 220 px left column (the timeline track list's width) holds a DOM **legend** of the shown curves (color swatch, layer and property name; clicking one selects its keys), and to its right the curves canvas with its own 24 px time ruler and playhead. Because both panels have the same left column width, the curves canvas sits exactly above the key lanes.
- **Time axis shared with the timeline:** one time view in the `Workspace`, so zooming or panning time in either panel moves both and the columns of frames stay aligned. Scrubbing in either ruler moves the one playhead.
- **Track picking stays in the timeline's track list** (below), so there is one place to choose tracks.
- **Own canvas and entry points:** `set_curves_canvas`, `set_curves_size`, `curves_pointer_down/move/up`, `curves_wheel`, `curves_context_menu`, `curves_cursor`, and a dirty flag of its own (`take_curves_dirty`), redrawn when the timeline, time, selection or the curves view change. The display list reuses `TimelineItem` (and the replay code in `editor-wasm`) and `set_timeline_theme`'s colors.

**Which tracks show.**
- Property rows in the track list become selectable (workspace state, not undoable): click selects one track, Shift/Ctrl/Cmd-click toggles; clicking a node row still selects the node and also selects all of its number tracks. Selected property rows are highlighted.
- The graph shows the **selected number tracks**; with none selected, all number tracks of the selected nodes. Color tracks never show a curve (they keep their lanes in Keys view); if only colors are selected the graph says "Color tracks have no curve".
- The key selection is shared with the lanes (same `KeyId` set): keys selected in one panel show selected in the other.

**Value graph.**
- **One absolute value axis** for all shown tracks, in the document's units (the inspector's numbers: px, degrees, scale factors, opacity 0–1). Values grow upward. Labels at the left edge of the canvas over horizontal grid lines, steps 1, 2 or 5 × 10ⁿ, at least 30 px apart (the rulers' rule). (Alternative: a normalized −1…1 view per track, After Effects' "normalized" option; not in this milestone.)
- **Segments are drawn exactly**: a cubic ease `(x1, y1, x2, y2)` on a segment from `(t0, v0)` to `(t1, v1)` is the Bézier with control points `(t0 + x1·Δt, v0 + y1·Δv)` and `(t0 + x2·Δt, v0 + y2·Δv)` in (time, value) space (§5.3), and screen space is an affine map of it, so each segment is one cubic path item with no sampling. Linear is a straight line; Hold is a step (flat to `t1`, then vertical, dashed like the lanes' hold bar). Before the first key and after the last, the curve continues flat to the view's edges (fainter), as the runtime holds the end values.
- **Curve colors** by property: X red, Y green, others in a neutral curve color (theme roles `curve-x`, `curve-y`, `curve`); keys use the lanes' key shapes and the accent when selected; hovered curve slightly thicker. Past-end shading and the playhead as in the lanes.
- **Handles** show on segments next to a selected key: the out handle of the segment it starts, the in handle of the segment it ends (After Effects and Rive show only the selected keys' handles; all handles at once is unreadable with many keys). A handle is a small circle with a line to its key.
- **Linear segments** show their handles at `(1/3, 1/3)` and `(2/3, 2/3)` (on the line); dragging one makes the segment `cubic(1/3, 1/3, 2/3, 2/3)` with the dragged handle moved, which looks identical until moved. **Hold segments** show no handles (change them with the menu or panel).
- **Flat segments** (`|Δv| ≤ 1e-6 · max(1, |v0|)`, including after a value drag makes them so): the value line is drawn flat; above it, a box spanning `t0…t1` horizontally and 48 px tall (bottom edge on the line = ease value 0, top = 1) shows the normalized ease curve (dashed) with its handles. Handle `y` maps to the box, so it can go above or below it (overshoot). When the segment stops being flat, its handles go back to value space.

**Graph interactions** (all in `animate-editor`; one undo step per gesture, Escape cancels):
- **Hit priority:** keys, then handles, then curves, then empty space. Alt-press grabs the handle under a key (an `ease-out` handle sits on its key: `x1 = y1 = 0`).
- **Click** a key selects it (Shift toggles); click a curve selects the keys at both ends of that segment; empty space clears the key selection and starts a box select (Shift adds).
- **Key drag** ("Move keys"): moves the selected keys that are shown in the graph (selected keys of hidden tracks stay put) by the same time delta (frame-snapped, ≥ 0, Ctrl/Cmd turns snapping off, landing on an unselected key replaces it, as in the lanes) and the same value delta. Shift locks the drag to the axis it moved along most. No value snapping. Eases keep their numbers, so handles move with the keys (a curve's shape scales with `Δv`; a sign flip of `Δv` flips it, which is what the format means).
- **Handle drag** ("Edit curve"): writes the segment's ease: `x = (t − t0)/Δt` clamped to [0, 1], `y = (v − v0)/Δv` unclamped (or from the flat box). Handles of different segments are independent (no tangent linking across a key; see "not in it").
- **View:** the time axis zooms and pans as in the lanes (Ctrl/Cmd+wheel zooms time around the pointer, Shift+wheel pans time). Plain wheel pans values, Alt+wheel zooms values around the pointer, middle-drag or Space-drag pans both. **Fit** (a button in the Curves panel's corner and `F` while the pointer is over the curves canvas) frames the shown tracks' values between the view's top and bottom with 16 px padding, including handle positions so overshoots are visible; the graph fits automatically when the set of shown tracks changes. Time fit stays the lanes' (fitted to the duration).
- **Context menu** on keys or curves (selects first, as in the lanes): the presets, then Copy, Paste, Delete (the lanes' actions).
- **Scrub** in the Curves panel's ruler and playback work as in the lanes.

**Presets.** One list in Rust (`animate_editor::easing::PRESETS`, name + ease), exposed by a JSON query so the timeline's key menu, the graph's context menu and the panel share it:

| Group | Presets (cubic-bezier) |
|---|---|
| Basic | Hold, Linear |
| CSS | Ease (0.25, 0.1, 0.25, 1), Ease in (0.42, 0, 1, 1), Ease out (0, 0, 0.58, 1), Ease in-out (0.42, 0, 0.58, 1) |
| Back (overshoot) | Back in (0.36, 0, 0.66, −0.56), Back out (0.34, 1.56, 0.64, 1), Back in-out (0.68, −0.6, 0.32, 1.6) |
| More (easings.net cubic family, decided at review) | Sine in (0.12, 0, 0.39, 0), out (0.61, 1, 0.88, 1), in-out (0.37, 0, 0.63, 1); Quad in (0.11, 0, 0.5, 0), out (0.5, 1, 0.89, 1), in-out (0.45, 0, 0.55, 1); Cubic in (0.32, 0, 0.67, 0), out (0.33, 1, 0.68, 1), in-out (0.65, 0, 0.35, 1); Quart in (0.5, 0, 0.75, 0), out (0.25, 1, 0.5, 1), in-out (0.76, 0, 0.24, 1); Quint in (0.64, 0, 0.78, 0), out (0.22, 1, 0.36, 1), in-out (0.83, 0, 0.17, 1); Expo in (0.7, 0, 0.84, 0), out (0.16, 1, 0.3, 1), in-out (0.87, 0, 0.13, 1); Circ in (0.55, 0, 1, 0.45), out (0, 0.55, 0.45, 1), in-out (0.85, 0, 0.15, 1) |

The milestone 6 menu items keep their values (they are the CSS ones). Basic, CSS and Back are top-level menu items; **More** is a submenu with one entry per family (Sine, Quad, Cubic, Quart, Quint, Expo, Circ), each opening In, Out, In-out. The panel's preset dropdown uses the same groups. A preset applies to the segments that start at the selected keys ("Change interpolation"). The panel and the menu show a check on the preset that equals the current ease (within 1e-4).

**Interpolation panel** (`features/edit-interpolation`): an **Interpolation** section at the top of the inspector in Animate mode while keys are selected (Rive shows it in the same place); node sections follow as before.
- Hold | Linear | Cubic segmented control; a preset dropdown; a **curve preview** 160 px wide with the normalized curve and two draggable handles; the four numbers `x1 y1 x2 y2` as `NumberField`s (x clamped to [0, 1], y free, scrubbable).
- The preview is SVG drawn by React (one normalized cubic; no Rust display list needed). Its vertical range grows to include overshooting handles (at least −0.25…1.25). Handle drags and scrubbed numbers are panel gestures through the existing JSON gesture calls (`begin`/`update`/`commit` with `setEase`), one undo step each.
- Several selected keys with different eases show "Mixed" (empty preview, empty numbers); any edit sets all of them. Keys that start no segment (the last key of a track) are counted out; if no selected key starts a segment, the panel says "The last key has no interpolation" and is disabled.

**Editing core.**
- `set_ease` (milestone 6) is enough for handle writes: a gesture update calls it with the new ease of one key. The gesture re-runs from the state before it (`Editor::update`), and the projection is patched in place by `Projection::patch_animations` (eases and the curve table), never rebuilt; the test asserts it as milestone 6 did.
- New: `move_keys` gains a value delta (`move_keys(ids, dt, dv, fps)`, number keys only; colors refuse a value delta), so a graph drag is one edit per update and patches in place too.
- JSON: `setEase` is unchanged; new query `easePresets` (name, group, ease) and `keyEase` (for the selected keys: `none`, `mixed` or the common ease, the number of segments); `timelineRows` gains `graph` (row shown in the graph) and `trackSelected`. new query `curveTracks` (the legend: node, prop, label, color role). `EditorApp` gains the Curves panel's entry points (above), `fit_curves` and `select_tracks`. `TimelineItem` gains `Cubic { from, c1, c2, to, dashed, width, role }` and `Handle { at, role }`; `TimelineRole` gains `grid`, `curve`, `curve-x`, `curve-y`, `handle`, `flat-box`.

**Performance.** The bench gains a curve-handle drag update on the 1,000-node document (expected about the milestone 6 keyed drag, 0.1 ms: one `set_ease` plus a patch) and the graph display list for 20 shown tracks. Both reported as medians; the handle drag also timed in the browser.

**Size.** Expected editor wasm growth 10–25 KB gzipped (graph module, presets, JSON); measured before and after. The runtime is unchanged (no runtime crate is touched; the runtime wasm should stay byte-identical).

**Tests.** `crates/editor/tests/graph.rs`: the display list against `tests/graph.golden` (cubic, linear, hold and flat segments, handles of a selected key, labels, past end); handle drag writes the ease (x clamped, y overshooting) with one undo step and no rebuild; dragging out of Linear makes a cubic; the flat box; Hold shows no handles; Alt grabs a handle under a key; key drag in time and value with frame snapping, Shift axis lock and Ctrl without snapping; only shown keys move; box select; curve click; fit, pan and zoom; Escape; presets and the context menu; track selection rules (none selected → the selected nodes' number tracks; colors left out). JSON tests for the new queries. The randomized test gains an ease-handle step (a gesture of `set_ease` updates with random handles) and a value-drag step, checked against fresh builds as before. A test that time zoom in the curves canvas moves the lanes' view too. Playwright `curves.spec.ts` (project `editor`): open the Curves panel (checks it sits above the timeline with aligned time columns), drag a handle and check the artwork's pixels at a mid time change, then undo restores them; pick a preset in the interpolation panel and check the pixels; type a number in the panel; a key value drag in the graph.

**Elastic easing — an option, not in the plan unless you approve it.** Elastic (and bounce) can't be one cubic Bézier, so it would need a new ease kind in the format and the runtime:
- **Format:** a new ease value, for example `{"elastic": {"amplitude": 1, "period": 0.3, "mode": "out"}}`. Format version 1 has not been released, so it can be added to version 1 without a migration; after a release it would be a version bump.
- **Runtime:** an `Ease::Elastic` variant evaluated with `powf` and `sin`. Estimated +0.5–3 KB gzipped (depending on whether `powf` pulls in new libm code; `sin` is likely linked already), measured with the `size_probe` method before deciding. Both backends are unaffected (easing is evaluation only).
- **Tests and docs:** a new fixture with `.golden` and `.draw.golden` files, Windows snapshot baselines for it (both backends at start/middle/end), a loader error test for bad parameters, and a note in the Phase 1 design doc (§3.1, easing) and README's format draft.
- **Editor:** presets, the panel (amplitude and period fields instead of handles), and the graph drawing the segment as a sampled polyline with no handles.
- **Recommendation:** not now. The Back presets give overshoot with the existing format; an elastic settle can be keyed by hand. Revisit with user demand (Rive and Lottie authors mostly use keyed bounces).

**Not in this milestone:** elastic and bounce (above, unless approved), tangent linking across a key (smooth/auto-Bézier keys whose in and out handles stay aligned), a normalized per-track value view, value snapping, editing a key's time or value in number fields, curves for colors, a speed graph, path morphing and W/H/R animation (v1, decided).

### Milestone 8 plan — approved

Order of work. As before, each step ends with native tests, its boundary, its UI and a look in the browser.

1. **Size probe first.** Add `usvg` 0.50 (the current release) to `animate-editor` with the features below, call `Tree::from_data` from a temporary `editor-wasm` export, build the editor wasm and report the growth before writing the mapping (thresholds under "Size").
2. **Parsing and mapping** (`animate_editor::svg`, native): `usvg` tree → an import tree plus the report. Fixtures in `fixtures/svg/` with text goldens.
3. **Import command:** `Tx::import_svg` (one transaction), the `Workspace` entry points (target, placement, selection, camera), JSON and `EditorApp`, the randomized test's import step, the bench.
4. **App:** `features/import-svg` (menu item, import dialog, drop on the canvas, report dialog), paste through the `paste` event, the shared import helper in `shared/engine`.
5. **Playwright flows** (with the comparison against Chrome's rendering), a visual check with real-world SVGs, all checks, doc updates.

**Mapping from `usvg`'s tree.** `usvg` resolves CSS (`<style>` classes), `<use>`/`<symbol>`, inherited attributes, units, basic shapes (all arrive as paths), arcs (as cubics), markers (as ordinary paths, so they import as shapes) and `objectBoundingBox` units (paint servers and clip paths arrive in user space). A path carries no transform of its own: an element's `transform` or `opacity` arrives as a group around it.

- **Groups:** a `usvg` group becomes a `group` node with its opacity (group opacity composites the subtree as a layer in both renderers, as SVG does). Groups `usvg` keeps only for a shape's own transform or opacity (no ID, one child path) are folded into that path: the transform always, the opacity only when the path has a single paint (with both fill and stroke, node opacity would differ from SVG's group opacity where they overlap, so the group stays).
- **Transforms:** each group's matrix is split into the node transform with `geom::decompose` (origin 0, 0). A matrix with skew cannot be a node transform: the group gets the identity and its matrix is pushed into its children, down to paths, where it is baked into the vertices and paints. Non-uniform scale and mirroring stay node transforms, so strokes under them are exact (both renderers stroke in node space; checked with a fixture). A stroke under a baked non-similarity matrix gets width × √|det| and is reported as approximated.
- **Paths:** each `MoveTo` starts a contour; `LineTo` adds a vertex without handles; `QuadTo` is raised to a cubic (exact); `CubicTo` sets the out and in handles; `Close` closes the contour, merging a last vertex equal to the first into it. Contours with fewer than two points are dropped. Handle modes are inferred as Convert to path does (`path` module). One `path` node per SVG shape, with all of its contours. Open contours with a fill are filled as if closed, in SVG and in both renderers (a fixture checks it).
- **Fill rule:** `fill-rule` becomes the node's `fillRule`.
- **Solid paints:** the color with `fill-opacity` or `stroke-opacity` multiplied into its alpha, as `Rgba8`.
- **Linear gradients:** exact under any affine `gradientTransform` G, skew included: the gradient parameter t(q) = ((G⁻¹q − p₁)·d)/|d|² is affine in q, so start = G·p₁ and end = start + n/|n|², where n = G⁻ᵀd/|d|² is t's gradient. Stop colors are multiplied by `stop-opacity` and the paint's opacity.
- **Radial gradients:** center = G·c. When G is a similarity (uniform scale, rotation, mirror), radius = r·s, which is exact. Otherwise the radius is r·√|det G| (same area) and the gradient is reported as approximated. A focal point (`fx`/`fy` away from the center, or `fr` > 0) is dropped (the format's radials are centered) and reported.
- **Spread:** `reflect` and `repeat` become pad (the format's only spread mode) and are reported.
- **Patterns:** left out and reported. A shape left with no paint at all is not imported.
- **Strokes:** width, cap (`butt`, `round`, `square`), join (`miter`, `round`, `bevel`; `usvg`'s `miter-clip` becomes `miter` and is reported) and `stroke-miterlimit` map directly. A dash array is dropped (the stroke is drawn solid) and reported. `paint-order: stroke` splits the shape into two nodes with the same contours, the stroke below the fill. This is exact, so it is not reported.
- **Blend modes:** dropped (drawn normal) and reported. `isolation` is ignored, since it does nothing without blending.

**Clip paths (§6.1, mask-first-child).**
- A group with `clip-path` becomes a `group` node (with the group's transform and opacity) whose first child is a `path` with `clip: true`, followed by the group's children. The clip's contours are those of the `clipPath`'s children, with the `clipPath`'s transform and each child's transform baked in, in the group's local space. So the clip node has the identity transform and no paints.
- **One shape:** its `clip-rule` becomes the clip's `fillRule`. This is exact.
- **Several shapes are merged into one multi-contour clip path** with `nonzero`. A shape whose contours have a negative total signed area is reversed as a whole, so every shape adds positive winding and the result is the union. This is exact when the shapes' bounding boxes don't overlap, or when the overlapping shapes are single contours. Where overlapping shapes have holes (`evenodd`, or contours wound the other way), it is reported as approximated.
- **Nested clips:** `clip-path` on the `<clipPath>` itself becomes a second clip sibling. Clip siblings intersect (§6.1), so this is exact. `clip-path` on a child inside a `<clipPath>` is ignored and reported.
- **Clip nesting** deeper than `MAX_CLIP_DEPTH` (64): the innermost clips are dropped and reported.
- **Empty clip path:** a `clipPath` with nothing in it (for example, only text) hides everything in SVG. The group is imported as a hidden layer.

**Masks.**
- A mask whose content is only shapes with solid, fully opaque fills (no strokes, gradients, opacity or nested mask; white fills for a luminance mask, any color for an alpha mask) is equivalent to a clip. It becomes a clip sibling, plus a second clip sibling for the mask's region rectangle (`x`, `y`, `width`, `height`; −10 %/120 % by default). This is exact. Figma and Illustrator often write masks this way.
- Any other mask (alpha or luminance with gradients, partial opacity and so on): the content is imported unmasked, and the mask is reported.

**Content that is not imported.**
- Filters: the content is imported without the filter, and the filter is reported.
- Images: dropped and reported.
- Text and `foreignObject`: dropped and reported. With `text` off, `usvg` skips text silently, so a scan of the XML with `roxmltree` counts these elements, and also external images that `usvg` cannot load. `usvg` re-exports `roxmltree`, so the scan adds no dependency.

**Units, `viewBox` and where the import lands.**
- `usvg` converts units to px at 96 dpi (`mm`, `pt`, `em` and so on). It folds `viewBox` and `preserveAspectRatio` into a root transform, which is always scale plus translate, so it decomposes. The SVG's size is `Tree::size()`: `width`/`height` in px, or the `viewBox` size when they are missing or percentages. One px is one artboard unit.
- **The import is always one top-level group**, named after the file without `.svg` ("Pasted SVG" for a paste). It holds the SVG's top-level elements. Its transform is the placement translation composed with the `viewBox` transform.
- **Into an artboard:** on top of the artboard's root layers, not inside the selected node's group (a clip group there would hide it). The group's center goes to the artboard's center, or to the drop point for a drop. The SVG is not scaled to fit.
- **As a new artboard:** sized to the SVG's size and named after the file, with a transparent background (an SVG has none), and the group at (0, 0). It is placed right of the other artboards with the 80-unit gap (`addArtboard`'s rule), or with its top-left corner at the drop point for a drop on empty canvas. The camera pans to show it if it is off-screen (not undoable, as with other camera moves).
- **How the choice is offered:**
  - **Menu:** the import dialog has two options, "Into ‹active artboard›" and "As a new artboard (W × H)". The last choice is remembered per browser (`localStorage`, `animate.importTarget`). Without any artboard, only the second option exists.
  - **Drop:** dropping onto an artboard imports into it. Dropping on empty canvas makes a new artboard.
  - **Paste:** imports into the active artboard, or into a new artboard when the document has none.

**IDs and names.**
- An element's `id` becomes the node's ID when the loader accepts it and it is free in the artboard. Otherwise the node gets a fresh `n…` ID, as paste does. Content repeated through `<use>` therefore gets fresh IDs after the first copy.
- The node's name is also the element's `id`, since IDs are never shown as names (§1.1). So the layers panel shows "star" and "background", and elements without an ID stay unnamed ("Path n12"). The top-level group's name is the file name.
- `data-name` and Inkscape labels are not read in this milestone, because `usvg` does not keep them. Figma writes layer names as IDs already.

**Hidden elements.**
- `display="none"` (and `<defs>`, unused `<symbol>`) never reach `usvg`'s tree. They are not imported, which matches Chrome, and are not reported.
- `visibility="hidden"` shapes that have a paint are imported as hidden layers (editor `hidden`: not projected, not exported), so they can be turned on.
- Shapes with neither fill nor stroke are not imported.
- `opacity="0"` is imported as it is.

**The import report.**
- Built in Rust, so the text goldens cover its wording.
- Same shape for the dry run and the import:

  ```ts
  type SvgInfo = {
    name: string;              // "icon.svg", or "Pasted SVG"
    width: number; height: number;  // the SVG's size in px
    layers: number;            // layers the import creates
    items: SvgReportItem[];    // empty: imported exactly
  };
  type SvgReportItem = {
    kind: "text" | "image" | "filter" | "mask" | "pattern" | "dash" | "radial-shape"
        | "radial-focal" | "spread" | "blend" | "join" | "skewed-stroke"
        | "clip-union" | "clip-child" | "clip-depth";
    effect: "dropped" | "approximated";
    count: number;
    message: string;   // e.g. "2 text elements were left out: text isn't supported yet."
    ids: string[];     // up to 5 element IDs, to find them in the source
  };
  // import result: { info: SvgInfo, artboard: Key, nodes: Key[] }
  ```

- **How the app shows it:**
  - The import dialog lists the items before importing.
  - After any import, the status bar says "Imported icon.svg", or "Imported icon.svg with 3 changes · Details". Details opens the report dialog: the items grouped into "Left out" and "Approximated", each with its count, message and IDs.
  - The last report is kept in the change-set store (topic `import`) until the next import.
  - An SVG that does not parse changes nothing, and `usvg`'s message goes to the status bar as an error.

**Entry points.**
- **"Import SVG…"** sits in the toolbar's file menu after Open file…, with Ctrl/Cmd+Shift+K (Figma's import shortcut; Ctrl+Shift+I opens DevTools).
  - The file is chosen with the File System Access picker filtered to `.svg` (`image/svg+xml`), falling back to `<input type="file" accept=".svg,image/svg+xml">`. `shared/lib/files.ts` gains an `openFile` variant taking the picker type.
  - Then the **import dialog** (shadcn `Dialog`, plus `radio-group` added to `shared/ui`) shows the file name, size, layer count, the report items, the target choice, and Import / Cancel.
  - The dialog comes from a dry run, `inspect_svg`, which parses and maps without editing. Import parses again, which takes milliseconds and keeps no state between the two calls.
- **Drop on the canvas:** `dragover` accepts files, and `drop` imports each `.svg` file (by MIME type or extension) at the drop point, one undo step per file. Other files are ignored with a status message ("Only SVG files can be dropped here"). It is a hook in `features/import-svg` that `widgets/viewport` attaches to its element.
- **Paste of SVG text:** see the next section.
- `.svgz` is refused with a message, because `svgz` is off (see "Size").

**Paste and the internal clipboard.**
- Today `useClipboardShortcuts` (`features/edit-structure`) handles Ctrl/Cmd+V on `keydown` and calls `preventDefault`. That also cancels the browser's `paste` event, so the system clipboard is never read.
- **Change:** listen to the window's `copy` and `paste` events instead of `keydown` for C and V, with the same "not while typing" rule, so fields keep native copy and paste. The `paste` event gives `clipboardData` without a permission prompt in every browser. `navigator.clipboard.readText()` would prompt in Firefox and Safari.
- **On copy** (layers or keys): the handler copies internally as today. It also writes a marker into the `copy` event's `clipboardData`: type `application/x-animate`, holding a token made per copy in this session.
- **On paste:**
  1. If the clipboard holds the marker with the current token, paste internally as today.
  2. Otherwise, if it holds SVG, import it into the active artboard ("Paste SVG"). SVG means `image/svg+xml`, or `text/plain` whose trimmed text starts with `<svg`, or with `<?xml` or a comment and contains `<svg`.
  3. Otherwise, paste internally as today (whatever was copied last; nothing if nothing was).
- **So the most recent copy wins.** Copying SVG text in another app after copying layers here replaces the marker, so the next paste imports the SVG. Copying layers here afterwards replaces the SVG.
- **Context menus:** their Paste item stays internal-only. There is no `paste` event there, and reading the system clipboard from a menu click would prompt.
- **FSD:** features must not import each other, so the paste handler cannot call `features/import-svg`. The import call (`importSvg(engine, bytes, options)`) and the last report (topic `import`) live in `shared/engine`. `features/import-svg` owns the menu item, the dialogs and the drop hook, and `widgets/status-bar` shows its Details button.

**Import in Animate mode — recommendation: allowed into an existing artboard, as paste is; a new artboard stays Design-only.**
- **Why:** an import inserts layers without tracks through `insert_node`, which skips the Design-only check, exactly as paste and duplicate do ("Copy, paste, delete and duplicate — settled details"). It adds no keys and leaves the timeline as it is.
- Blocking it would also make Ctrl/Cmd+V behave differently for SVG text and for copied layers.
- A new artboard is refused in Animate mode, as `addArtboard` is:
  - The dialog's option is disabled with "Switch to Design mode to add artboards".
  - A drop on empty canvas, or a paste into a document with no artboard, shows that message.

**Undo and selection.**
- One import is one transaction, labelled "Import SVG" ("Paste SVG" for a paste). It includes the new artboard if there is one.
- The artboard's projection is rebuilt once through the export path, as for any structural edit.
- The imported top-level group becomes the selection, and its artboard becomes the active one. Undo removes everything and restores the previous selection.

**Native API.**
- `animate_editor::svg::parse(bytes, name) -> Result<SvgImport, String>`: `usvg`, the scan, and the mapping. It is pure (no document) and unit-testable.
- `SvgImport { info: SvgInfo, root: ClipNode }` reuses `clipboard::ClipNode` with no tracks, so insertion goes through `insert_clip` (IDs replaced as for paste).
- `Tx::import_svg(&SvgImport, Target)`, where `Target` is `Artboard { artboard, center }` or `NewArtboard { at }`.
- `Workspace::inspect_svg` and `Workspace::import_svg(bytes, name, options)`. Options: target `"artboard"` or `"new"`, an optional screen point for drops, and `paste: bool` for the label.
- `EditorApp::inspect_svg(bytes: &[u8], name) -> String` and `EditorApp::import_svg(bytes, name, options_json) -> String` (the result, or `{ error }`). A refused edit sets the status, as other commands do.
- Inputs over 10 MB are refused before parsing. `usvg`'s default nesting limit applies.

**`usvg` features and size.**
- `usvg = { version = "0.50", default-features = false }`: no `text`, `system-fonts`, `memmap-fonts`, `svgz` or `writer`.
  - `svgz` would pull in `flate2`.
  - `writer` writes SVG, which we don't need.
- What remains: `roxmltree`, `svgtypes`, `simplecss`, `kurbo`, `tiny-skia-path`, `data-url`, `imagesize`, `strict-num`, `siphasher` and `log`. (`pico-args` is only for `usvg`'s binary.)
- **Expected growth:** 120–250 KB gzipped (editor wasm about 359 → 480–610 KB, under the 2 MB soft budget).
- **Thresholds:** if the probe in step 1 shows a growth above 400 KB, or a total above 1 MB, I stop and present options with numbers. Options include import in a separate lazily loaded wasm module, or a smaller parser built on `roxmltree` and `svgtypes`.
- **The runtime does not depend on it:**
  - `usvg` is a dependency of `animate-editor` only.
  - `cargo tree -p animate-runtime-wasm -i usvg` must find nothing.
  - The runtime wasm must stay byte-identical (same SHA-256), at 152.5 KB.

**Performance.** The bench gains an import of a generated SVG with 2,000 paths (parse, map, insert, rebuild), reported as a median; the expectation is tens of ms natively. The visual check times a real-world import in the browser.

**Tests.**
- **Fixtures** (`fixtures/svg/`, hand-written, small):
  - `shapes`: rect with `rx`, circle, ellipse, line, polyline, polygon, a path with arcs and quadratics, `mm` units, `viewBox` with `preserveAspectRatio`.
  - `transforms`: nested, skewed and mirrored transforms; `<symbol>` and `<use>`; CSS classes in `<style>`.
  - `paints`: opacities; linear gradients in user space and bounding-box units, with a rotated and a non-uniform `gradientTransform`; radials (uniform, skewed, focal); reflect; caps, joins and miter limits; a dash array; `paint-order`.
  - `clips`: one shape; several shapes, overlapping and not; `objectBoundingBox` clip units; `clip-path` on a `clipPath`; an opaque mask that becomes a clip; a gradient mask that is reported.
  - `hidden`: `display:none`, `visibility="hidden"`, `opacity="0"`.
  - `unsupported`: text, an image, a filter, a pattern, a blend mode.
- **Goldens:** `fixtures/svg/<name>.import.golden` holds the report, then a compact tree dump: one line per node (type, ID, name, transform, opacity, clip, fill rule), one per paint, and contours written as path strings with 3 decimals. `UPDATE_GOLDEN=1` rewrites them.
- **Per fixture:** importing into an artboard and as a new artboard loads through the normal projection path; undo gives back the project file from before; redo gives back the one after.
- **Unit tests:**
  - Linear gradients under skew, checked by sampling t at points before and after conversion.
  - The radial approximations.
  - Contour conversion (quadratic elevation, close merging, single-point contours).
  - Clip union orientation and the overlap rule.
  - The mask-as-clip rule.
  - Folding anonymous groups.
  - ID reuse and replacement.
- **Workspace tests:** the targets and placement (center, drop point, new artboard and its gap), the Animate-mode rules, the selection, one undo step, the camera pan.
- **JSON:** `inspect_svg` and `import_svg` results, errors, and refused edits leaving the status.
- **Randomized test:** a new import step that imports a random fixture (embedded with `include_str!`) into a random artboard, or as a new artboard in Design mode, in either mode. It is checked against fresh builds as before, and its undo and redo are covered by the test's end checks.
- **Vitest:** the SVG sniffing and the paste decision (marker and token, SVG, fallback).
- **Playwright `svg.spec.ts`** (project `editor`):
  - **Comparison with Chrome:** for each fixture without report items (`shapes`, `transforms`, `clips` without the gradient mask, and the exact parts of `paints`, split out as `paints-exact`):
    - Import through the menu (file input fallback) into a new artboard.
    - Set its background to white with `setArtboard`, clear the selection, turn the rulers off, and set the camera to zoom 1 at DPR 1.
    - Screenshot the artboard's rectangle.
    - Compare it with Chrome drawing the same file in an `<img>` at its size on white, using the parity rule from §6.3: at most 4 pixels above 16/255 away from edges, and a mean difference of at most 1/255.
  - **Dialog and report:** `unsupported.svg` through the dialog shows the report's items, and Details shows them again after the import.
  - **Paste:** a dispatched `ClipboardEvent` carrying SVG text imports it. One carrying the marker pastes the copied layers instead.
  - **Drop:** a dispatched `DragEvent` drops a file onto an artboard and onto empty canvas.
  - **Undo** of each import.
  - **If a comparison fails** beyond anti-aliasing (thin strokes, gradient dithering), I stop and present the numbers.
- **Visual check:** real-world SVGs downloaded to a scratch folder (not committed), each next to Chrome's rendering:
  - stroke icons with round caps (Lucide or Tabler, MIT);
  - an icon sprite using `<symbol>` and `<use>`;
  - a Figma export with clips and masks;
  - an Illustrator or Inkscape file with CSS classes;
  - a Wikimedia flag or emblem with gradients and clip paths.

**Not in this milestone:**
- Text (as outlines it would need fonts), images, filters, dashes, elliptical or focal radial gradients, pattern fills, blend modes.
- `data-name` and Inkscape labels as layer names.
- `.svgz`.
- A drop highlight, and several dropped files as one undo step.
- SVG export (Phase 4).

### Milestone 9 plan — approved

Order of work. Each step ends with its tests and the checks it touches; the last step runs every check in CLAUDE.md.

1. **Test stability first:** the readiness signal, shared spec helpers, and the local test runner (below). The later specs build on the helpers.
2. **Benchmark generators and the timing harness** (`tests/browser/bench/`), the `editor-perf` project and its specs, and the release-build check.
3. **Measurements** on a release build: locally, then in the CI image with Docker (`--cpus=4`), so CI's numbers are known before any commit. The open items (strokes, redraws) are measured here. **Stop point:** I present the numbers. If a budget or a proposed threshold is missed, I stop with options; nothing changes silently.
4. **Changes the measurements call for**, only as approved in step 3.
5. **WebGL context loss:** the message, the autosave flush, and its test.
6. **The WYSIWYG check**, and the `files.ts` Vitest.
7. **CI step, all checks, doc updates:** "Milestone 9 — settled details", milestone 9 ✅, this doc's status done, README roadmap, CLAUDE.md.

**The benchmark document (§8.3).**
- **Generator:** TypeScript, `tests/browser/bench/document.ts`. It exports `benchmarkDocument(): string` (a project file) and `largeSvg(paths): string` (see "Large-import case"). It uses a seeded PRNG (mulberry32), so every run on every machine gets the same bytes.
- **Why TS, not Rust:** the browser job runs in the Playwright image without a Rust toolchain (it downloads the wasm builds). A TS generator runs in the spec's own process, so CI needs no extra artifact and no checked-in file. The native bench keeps its own generator (`crates/editor/examples/bench.rs`).
- **How runs get the file:**
  - The perf specs generate it in memory at test time (a few ms). They open it the way a user does: Open file… on the projects page, with `setFiles` and a buffer, so `check_file`, `ProjectStore` and the route all run. As in `projects.spec.ts`, the File System Access API is removed so the file input fallback is used.
  - Nothing is written to disk or committed, in CI or locally.
  - For manual profiling, `pnpm --filter @ani-mate/browser-tests bench:files` writes `benchmark.animate` and `large.svg` to `tests/browser/bench/out/` (gitignored), to open in `pnpm --filter @ani-mate/editor dev`. It runs `node bench/write.ts`, which works because Node strips TypeScript types from 22.18 on (local: 22.20). CI never runs it.
- Before measuring, a spec checks the counts through the editor's queries: 10 artboards, 1,000 nodes, 5,000 keys.
- **Contents:**
  - **Artboards:** 10 white artboards, 400 × 300, in a 5 × 2 grid with the 80-unit gap (`editor.x`/`y`). There is no saved view, so opening zooms to fit (about 0.33 in a 1280 × 800 window). Every node is then drawn in every frame, the worst case for per-frame CPU.
  - **Nodes:** 100 per artboard, as 10 groups of 9 shapes.
    - Shapes: rects with corner radii, ellipses, and cubic paths of 6–12 vertices, rotated and scaled.
    - Fills: 60 % solid, 20 % linear, 20 % radial.
    - Strokes: half of the shapes, 1–3 px wide; a tenth of the strokes are translucent.
    - In each artboard, one group is a clip group (its first child has `clip: true`) and one group has opacity 0.8 (drawn as a layer).
  - **Animations:** one per artboard ("Main", 2 s, 60 fps, loop) with 50 tracks of 10 keys. That is 500 keys per artboard, 5,000 in all.
    - Properties: `x`, `y`, `rotation`, `scaleX`, `opacity`, `fills.0.color`, `strokes.0.width`.
    - Eases: linear, hold, and cubic presets.
  - About 0.5 MB of JSON.

**How the editor is timed (all perf specs).**
- **Release builds only.** `editor-wasm` exports `debug_build()` (`cfg!(debug_assertions)`). On a debug build the perf specs fail at once with "run `pnpm build:editor-wasm` first". CI always has the release build.
- **The timers live in the test, not the app.** An init script (`page.addInitScript`) installs the probes:
  - **Input:** a window capture listener starts a timer and a window bubble listener stops it, for pointer, wheel, key, input, click and context-menu events. Between the two run our handlers (canvas, timeline) and React's root listeners, including the synchronous React work of discrete events.
  - **Frames:** `window.requestAnimationFrame` is wrapped, so each callback is timed from its start until a microtask queued after it returns. React 19 queues its `useSyncExternalStore` updates in a microtask during `Engine.flush`, so the timing microtask runs after React's render and commit.
  - **One sample per frame:** the input time since the previous frame, plus that frame's callbacks. That covers event handling, `app.frame` (drawing and GL submission), the change set and the React commit: §8.3's "per-frame CPU".
  - **Not counted:** the browser's style, layout and paint of the DOM, and the GPU process, where SwiftShader rasterizes.
  - **Recorded for information:** the frame interval (from rAF timestamps), and draw calls per frame (from a wrapper around `drawElements`).
  - The app ships nothing for tests; `debug_build` is the only addition.
- **Discrete actions** (clicks, imports, expanding a group) are timed as busy time: the samples summed from the action to the first frame that draws its result.
- **Open** is timed as wall time in the page: from the click to the `data-ready` signal (see "Test stability"), observed with a `MutationObserver`.
- **The input is real:** `page.mouse` (through CDP), so pointer capture and coalesced events behave as they do for a user. There is one move per frame: after each move, the spec waits for the next rAF.
- **Statistics:** median and p95 over the samples, computed as in the stress test. Each spec prints one line per measurement and adds it as a test annotation.
- **Window:** 1280 × 800 at DPR 1, WebGL2 on SwiftShader, as in the other editor specs.

**Editor performance tests (project `editor-perf`, `specs/perf.spec.ts`).**

| Test | Steps | Samples | Fails (CI and local) | Local warning |
|---|---|---|---|---|
| Drag, Design mode | Benchmark open at fit; click a group (10 nodes) in artboard 1; drag it back and forth | 20 warm-up frames, then 200 | p95 > 16 ms | median > 8 ms |
| Drag, Animate mode | Same, in Animate mode at 1 s: each update keys `x`/`y` and patches the 500-key animation | 20 + 200 | p95 > 16 ms | median > 8 ms |
| Drag start | The first frame of each drag (gesture begin, snapper build), not part of the 200 | 1 per drag | > 100 ms | — |
| Inspector edit | Select a shape; type an X value (not timed); Enter, then the frame that draws it | 5 + 30 | p95 > 16 ms | median > 8 ms |
| Scrub | Animate mode with the timeline shown and a node selected (the inspector follows the playhead); scrub the lanes' ruler across the 2 s and back | 10 + 120 | p95 > 16 ms | median > 8 ms |
| Hover | Design mode at fit; pointer moves across shapes, so the hover target changes on most frames | 10 + 120 | p95 > 16 ms | median > 8 ms |
| Selection | Click shapes one after another (only the selection changes) | 3 + 20 | max > 100 ms | — |
| Open | From the click on the project in the projects list to `data-ready`, with the layers panel rendered; the engine is warm (another project was opened first) | 5, median | never | median > 500 ms |
| Open, cold | A page load of the project's URL (wasm compile, WebGL2 context) to `data-ready` | 1 | never | reported |

- **Hover and selection** are not in §8.3's table.
  - Hover is input-to-pixel, so it gets the input budget.
  - Discrete actions (clicks, expanding a group) get 100 ms, the point below which a response feels immediate.
  - Together they measure §9's open item.
- **Gates:** above 16 ms fails everywhere, as the stress test fails locally too. Above 8 ms only warns, and only locally.

**Large-import case (same project, `specs/perf-import.spec.ts`).**
- **Generator:** `largeSvg(5000)`, in the same module. One top-level `<g id="layer1">` holds 4,500 paths directly. That mirrors milestone 8's 7,571-layer Inkscape file, whose biggest group had about 5,000 children. It also holds 50 groups of 10 paths each: transformed, every fifth one clipped, with linear gradients. In all: about 5,000 paths, 5,600 layers and 0.6 MB.
- **Steps:** the SVG is imported into the `shapes` fixture as a new artboard. That is milestone 8's case, so the numbers compare with its table.

| Step | Measure | Fails |
|---|---|---|
| Import (from the Import button to the first frame with the import) | busy time | > 1,000 ms |
| Hover over the artwork at fit | per frame, 10 + 60 | p95 > 16 ms |
| Click a path (selects its group) | busy time, 5 clicks | max > 100 ms |
| Drag the selection | per frame, 10 + 60 | p95 > 16 ms |
| Expand `layer1` in the layers panel | busy time | > 100 ms |
| Rows mounted with `layer1` expanded | count of `treeitem`s | > 60 |
| Click a row in the middle of the list (after scrolling to it) | busy time | > 100 ms |

- Every value in milestone 8's "Before" column fails these: 5,039 rows, 750–2,100 ms per row click, 680 ms per canvas click, about 300 ms per drag move. The one exception is the import's 445 ms, which would pass the 1 s threshold; that regression stays visible only in the native bench.

**Keeping timings apart.**
- `editor-perf` has `workers: 1` and runs alone. In CI it is its own step after the editor step (`--project=editor-perf --no-deps`), like the stress test.
- **Locally today**, `playwright test` can run the stress test while editor tests are still running, because the stress test waits only for the snapshots. So the `test` script becomes a small runner, `tests/browser/run.mjs`, that does what CI does, in order:
  1. snapshots and editor, in parallel;
  2. stress, alone;
  3. editor-perf, alone.

  It runs all three even when one fails, and exits non-zero if any failed. A bare `playwright test` keeps working: `dependencies` run editor-perf after stress.
- **CI time:** the browser job takes 1 m 48 s now, of which the editor step is 29 s. Expected additions: 40–60 s for `editor-perf`, and 10–15 s in the editor step for the new specs.

**Open items (§9), measured in step 3.**
- **GL strokes draw their mesh twice.**
  - **Draw calls:** counted per frame, split into color passes and clearing passes (the `drawElements` wrapper; clearing passes run with color writes off).
  - **A/B:** against a temporary build without the clearing pass. That build is wrong only where a translucent stroke overlaps itself, so its cost is representative. The drag and hover benchmarks run three times on each build, alternating. Reported: CPU per frame and frame interval.
  - **Recommendation:** adopt the change below if the clearing passes cost 10 % or more of a benchmark's median frame CPU, or if a budget is missed and they are a large part of it.
    - The change: **opaque strokes draw in one pass.** A stroke whose colors all have alpha 255, drawn at opacity 1, blends the same opaque color where its triangles overlap, so it needs no stencil marks. Translucent strokes keep both passes.
    - It changes `GlRenderer`, so the runtime wasm changes too (expected: under 0.1 KB). The GL snapshots must pass without `test:update`.
  - Otherwise it stays in §9, with the numbers.
- **Hover and selection redraw all artwork.**
  - Measured by the Hover and Selection tests, on the benchmark document and on the large import.
  - If they pass, it stays in §9 with the numbers.
  - If one fails, I stop and propose the artwork render target, with numbers:
    - **How it works:** the artwork is drawn into an offscreen MSAA target when the document, playhead, camera or size changes. A frame that changes only the overlay composites that texture and draws the overlay over it.
    - **Costs:** one canvas-sized target (4 bytes per pixel per sample), and `needs_render` split into artwork and overlay.
    - **Limit:** a drag still redraws everything.
  - **Caveat:** under SwiftShader, the main thread can wait for the GPU process when the command buffer fills. If hover samples include such waits, the frame interval and draw counts will show it, and I report it as such.
- **WebGL context loss: there is no message today.** The app has no `webglcontextlost` listener, although the scope table says the editor shows one. To add:
  - `Engine` listens for `webglcontextlost` on its canvas and publishes a `context` topic.
  - `EditorApp::frame` skips GL drawing once `is_context_lost()` is true. The timeline, curves and rulers are Canvas2D and keep working.
  - GL object creation in `animate-render` returns `None` or `Err` instead of panicking, so the wasm instance cannot trap. Autosave can still read the project.
  - `features/autosave` saves at once on the topic.
  - `widgets/viewport` covers the canvas with "The graphics context was lost. Your work is saved in this browser." and a **Reload** button (`location.reload()`); canvas input is ignored behind it.
  - No feature imports another.
  - Restoring the context stays deferred (Phase 4).
  - **Test** (`editor.spec.ts`): make an edit, then call `WEBGL_lose_context.loseContext()`. The message shows, autosave reports saved, and there are no page errors. Reload opens the project with the edit.

**Remaining Playwright flows.** §8.2 checked against the existing tests:

| §8.2 item | Status |
|---|---|
| Draw a rectangle, undo/redo; pen path; group, clip and release | done: `tools.spec.ts` |
| Keyframe in Animate mode, scrub and play | done: `animate.spec.ts` |
| Curve handle drag | done: `curves.spec.ts` |
| SVG import compared with Chrome | done: `svg.spec.ts` |
| Autosave survives a reload | done: `projects.spec.ts` |
| **WYSIWYG check** | missing: `wysiwyg.spec.ts` (next section) |
| Native: tools, marquee, handle modes, snapping; projection equivalence; display-list and SVG goldens | done: `tools.rs`, `workspace.rs`, `fixtures.rs` (compares templates, which is stricter than the goldens), goldens |
| Format: the six new fixtures and the three invalid ones | done |
| Vitest: change-set store, `ProjectStore` | done |
| **Vitest: file fallbacks** | missing. `projects.spec.ts` covers them in a browser. I'll add `shared/lib/files.test.ts` with a stubbed DOM: without the File System Access API, `saveFile` downloads with the right name and type, and `openFile` uses the file input. It also covers `fileName` and `baseName`. |

**WYSIWYG check (`specs/wysiwyg.spec.ts`, project `editor`).**
- **Cases:**
  - In Design mode: `paints`, `clip-with-layers`, `compound-path`, `group-opacity`.
  - In Animate mode: `easing` at frame 30, against the runtime at 0.5 s.
  - An edited document: a rectangle drawn with the tool, given a linear fill and a stroke, and rotated, plus a hidden layer (left out on both sides).
- **Editor side:**
  - Set up the view: the artboard background is set to white where it is transparent (the export carries it), nothing is selected, the pointer is off the canvas, the rulers are off, and the zoom is 1 with the artboard on whole pixels (as `svg.spec.ts` does).
  - Screenshot the artboard's rectangle.
  - There is no switch for the overlay. With no selection and no hover, the only overlay inside the artboard is its frame, on the border, so the comparison skips a 2 px inset, as `svg.spec.ts` does.
- **Runtime side:** export with Ctrl+E (the download fallback). The snapshot page (`tests/browser`, port 4174) gains `renderData(json, { renderer, artboard, time })`, which draws the file at its size and DPR 1, paused at that time.
- **Comparison:**
  - The runtime's WebGL2 backend is the editor's own renderer, so every pixel inside the inset must match to 2/255 per channel.
  - Canvas2D, the runtime's default, must meet the §6.3 parity rule.
  - If a case fails beyond that, I stop and show the images and the numbers.

**Test stability.**
- **Cause:** every editor test starts in a fresh browser context. Before the canvas shows, it compiles the 1.25 MB wasm, creates a SwiftShader WebGL2 context, compiles shaders and tessellates. This machine has 12 logical CPUs, so Playwright runs 6 workers by default, each with its own Chromium and GPU process. Under load, the first step runs past `expect`'s 5 s timeout. GitHub's runners have 4 vCPUs, so CI runs 2 workers, and CI has not failed this way.
- **Fix (recommended): a readiness signal, and a longer wait for that first step only.**
  - `mountCanvas` sets `data-ready` on the viewport after the first frame it draws at a non-zero size, and clears it on unmount. It is also the end point of the Open timing.
  - **Shared helpers:** `tests/browser/specs/lib/editor.ts` collects the helpers the specs copy today (`canvas`, `toPage`, `pixel`, `call`, `apply`, `frames`, `compare`). It adds `openProject(page, fixture)`, which waits for the project URL and `[data-testid=viewport][data-ready]` with a 30 s timeout. Every editor spec uses it, and later steps keep 5 s.
  - The editor project's test timeout goes from 30 to 60 s, so a slow first load still leaves time for the rest of the test.
  - Workers stay at the default, so CI does not get slower; the wait returns as soon as the editor is ready.
  - **Rejected:**
    - Fewer workers would slow every local run, and would still fail on a busy enough machine.
    - A longer wait without a signal would wait on `toBeVisible`, which the canvas passes before its first frame.
- **Check:** three runs of the editor project with the default workers, before and after the fix, with the CPU load shown. If first steps still time out, I propose `workers: 4` for the editor project, locally only, with the numbers.
- **Settled in step 1** (notes for "Milestone 9 — settled details"):
  - **`data-ready`:** `mountCanvas` sets it in its resize handler, after `engine.frame()`, when the device size is non-zero, and removes it on unmount. Each project open mounts the viewport again, so the signal is per open.
  - **`specs/lib/editor.ts`:** `openProject` (returns the page's errors, collected before `goto`), `waitProject` (the URL and `data-ready`, 30 s each; also used after a reload and after opening a file), `collectErrors`, `useFileFallbacks`, `call`, `apply`, `undoLabel`, `frames`, `toPage`, `lanePoint`, `pixel`, `near`, `drag`, `compare`, and the `shapes` colors. Two copies differed:
    - `call` in `tools` and `svg` dropped non-string results; the shared one passes them through, as `animate` and `curves` did. No spec reads such a result.
    - `pixel` in `editor.spec.ts` did not wait; the call sites all waited 100 ms first. The shared one waits, and those waits are gone.
  - **Timeout:** the editor project's is 60 s. Workers stay at the default.
  - **`run.mjs`:** it starts Playwright's CLI with `node` (no shell, so forwarded arguments keep their quoting) and puts the package's `node_modules/.bin` on `PATH`, so `node run.mjs` works outside a pnpm script (the config's web server runs `vite`). Extra arguments go to every step. `editor-perf` is a commented step in `run.mjs` and a comment in the config.
  - **Measurements** (12 logical CPUs, 6 workers; full suite = snapshots, editor, stress; "load" = 6 node busy loops):
    - **HEAD, before any change:** 2 quiet runs (background 16–67 %, 98 % during the run) and 2 loaded runs (56–65 % before, 99–100 % during): 70/70 each. In every run the stress test started after the last editor test (gaps of 0.7–1.4 s), so a bare `playwright test` did not overlap them here.
    - **Mid-session, another application took 5.4 GB:** commit memory fell to 1.7 GB free, and in a 6-worker editor run a Playwright worker died with "Fatal process out of memory: Zone". So the comparison was rerun in alternation against a HEAD worktree with the same wasm builds: HEAD (`playwright test`) 3 quiet and 2 loaded runs, 70/70 each; this step (`node run.mjs`) 2 quiet and 2 loaded runs, 70/70 each. The editor project alone, 3 runs: 30/30 each.
    - **No first-step timeout in any run**, before or after. So the readiness wait is a safeguard here, not a measured fix, and the worker count stays.
    - **Once, `transforms.svg matches Chrome` failed** (mean difference 42/255, not at edges), in a 2-worker run right after the out-of-memory crash. It did not recur in 12 repeats of the four comparisons, 11 runner runs or 3 editor runs. The cause is unknown; if it comes back, look at the images (`SVG_DEBUG_DIR`).
    - **The stress test failed 4 of 11 runner runs** (p95 8.8–9.3 ms, gate 8 ms; median 4.0–4.8 ms). All 4 came in one window of 5 consecutive runs, one of them without a build before it. Right after, editor then stress as separate invocations passed 6/6 (p95 4.0–4.7 ms, with no gap and with a 10 s gap), and the runner passed its next 2 runs (p95 4.0–4.5 ms). The other runner runs: p95 4.0–7.8 ms. This matches the machine-load failures of milestones 6–8, not the runner.

**Budgets.** This plan leaves §8.3 unchanged. The thresholds for hover, selection and the large import are new, and proposed above. If step 3 shows a budget or one of these thresholds missed, locally or in the CI image, I stop and present options with numbers.

**Sizes.**
- **Editor wasm:** `debug_build` and the context-loss check add under 1 KB (now 523.1 KB gzipped).
- **Runtime:** byte-identical (same SHA-256), unless the opaque-stroke change is approved in step 3, which would add under 0.1 KB.

**Not in this milestone:**
- Restoring a lost WebGL context, and context loss in the runtime.
- The Phase 1 open items: Linux snapshot baselines, and the stress test's 4 ms p95.
- Any optimization that no missed budget calls for.
