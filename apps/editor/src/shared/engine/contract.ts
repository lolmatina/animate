// The JSON contract with `animate-editor` (crates/editor/src/json.rs).
// Keys are opaque strings that survive ID edits, undo and deletes.

export type Key = string;

export type NodeType = "group" | "rect" | "ellipse" | "path";
export type FillRule = "nonzero" | "evenodd";
/** How a path vertex's handles move together. */
export type HandleMode = "corner" | "mirrored" | "asymmetric" | "detached";
export type StrokeCap = "butt" | "round" | "square";
export type StrokeJoin = "miter" | "round" | "bevel";

export interface GradientStop {
  offset: number;
  color: string;
}

/** A fill or stroke in the file's paint form. */
export interface Paint {
  type: "solid" | "linear" | "radial";
  color?: string;
  start?: [number, number];
  end?: [number, number];
  center?: [number, number];
  radius?: number;
  stops?: GradientStop[];
  width?: number;
  cap?: StrokeCap;
  join?: StrokeJoin;
  miterLimit?: number;
}

export interface NodeInfo {
  key: Key;
  artboard: Key;
  parent: Key | null;
  id: string;
  name: string | null;
  type: NodeType;
  x: number;
  y: number;
  rotation: number;
  scaleX: number;
  scaleY: number;
  originX: number;
  originY: number;
  opacity: number;
  w: number | null;
  h: number | null;
  r: number | null;
  fills: Paint[];
  /** Every stroke setting is present. */
  strokes: Paint[];
  hidden: boolean;
  locked: boolean;
  clip: boolean;
  /** A group whose first child is a clip. */
  clipGroup: boolean;
  /** Paths only. */
  fillRule: FillRule | null;
  /**
   * Animate mode: per animated property path (`x`, `fills.0.color`...),
   * `"key"` (a key at the playhead) or `"track"` (animated, no key here).
   */
  keyState: Record<string, KeyState>;
}

/** A property's keys at the playhead: none, elsewhere only, or here. */
export type KeyState = "key" | "track";

export type LoopMode = "oneShot" | "loop" | "pingPong";

export interface AnimationInfo {
  key: Key;
  id: string;
  name: string;
  /** Seconds. */
  duration: number;
  fps: number | null;
  loop: LoopMode;
}

/** Mode, shown animation, playhead and playback. */
export interface AnimateInfo {
  on: boolean;
  /** The active artboard (the timeline's). */
  artboard: Key | null;
  animation: Key | null;
  /** Seconds. */
  time: number;
  fps: number;
  duration: number;
  loop: LoopMode | null;
  playing: boolean;
}

/** A row of the timeline's track list. */
export interface TimelineRow {
  node: Key;
  /** The track's property path; null on a layer row. */
  prop: string | null;
  /** The property's label, or the layer's name. */
  label: string | null;
  type: NodeType;
  id: string;
  expanded: boolean;
  selected: boolean;
  /** Track rows: a key at the playhead. */
  keyHere: boolean;
  /** Track rows: picked for the curve editor. */
  trackSelected: boolean;
  /** Track rows: shown in the curve editor. */
  graph: boolean;
}

/** An ease in the file's form: `"linear"`, `"hold"` or cubic-bezier points. */
export type Ease = "linear" | "hold" | [number, number, number, number];

/** A named ease (crates/editor/src/easing.rs). */
export interface EasePreset {
  name: string;
  label: string;
  group: "basic" | "css" | "back" | "more";
  /** The family within "More" ("Sine", "Quad"...). */
  family: string | null;
  ease: Ease;
}

/** The selected keys' ease, for the interpolation panel. */
/** The selected keys, for the inspector's key panel. */
export interface KeyInfo {
  keys: number;
  /** The animation they are in, for `setKeys`. */
  animation: string | null;
  /** Their common frame; null when they are at different times. */
  frame: number | null;
  kind: "number" | "color" | "mixed";
  /** Their common value (a number, or a hex color); null when mixed. */
  value: number | string | null;
  /** The property label and path, when they are all on one. */
  prop: string | null;
  path: string | null;
  /** The layer, when they are all on one. */
  layer: { name: string | null; type: NodeType; id: string } | null;
}

export interface KeyEase {
  /** Selected keys. */
  keys: number;
  /** Selected keys that start a segment (not the last of their track). */
  segments: number;
  /** The segments' common ease; null when none or mixed. */
  ease: Ease | null;
  mixed: boolean;
  /** The preset equal to the common ease. */
  preset: string | null;
}

/** A curve the curve editor shows. */
export interface CurveTrack {
  node: Key;
  prop: string;
  /** The property's label ("X"). */
  label: string;
  /** The layer's name, type and ID. */
  name: string | null;
  type: NodeType;
  id: string;
  role: "curve" | "curve-x" | "curve-y";
}

export interface CurveTracks {
  tracks: CurveTrack[];
  /** Color tracks among the chosen ones (they have no curve). */
  colors: number;
}

export type AnimationPatch = Partial<{
  name: string;
  duration: number;
  fps: number;
  loop: LoopMode;
}>;

export interface Layer {
  key: Key;
  id: string;
  name: string | null;
  type: NodeType;
  hidden: boolean;
  locked: boolean;
  expanded: boolean;
  clip: boolean;
  /** Paint order: bottom first. */
  children: Layer[];
}

export interface ArtboardInfo {
  key: Key;
  id: string;
  name: string;
  width: number;
  height: number;
  background: string | null;
  x: number;
  y: number;
  active: boolean;
}

export interface ArtboardLabel {
  key: Key;
  name: string;
  /** Screen rectangle, CSS px. */
  x: number;
  y: number;
  width: number;
  height: number;
  selected: boolean;
}

export interface SelectionInfo {
  nodes: Key[];
  artboard: Key | null;
  activeArtboard: Key | null;
}

export interface HistoryInfo {
  canUndo: boolean;
  canRedo: boolean;
  undoLabel: string | null;
  redoLabel: string | null;
  dirty: boolean;
}

export type Tool = "select" | "hand" | "rect" | "ellipse" | "pen";

export interface ViewInfo {
  x: number;
  y: number;
  zoom: number;
  tool: Tool;
  /** Path edit mode is on. */
  editing: boolean;
}

export interface VertexInfo {
  contour: number;
  index: number;
  /** Path space. */
  x: number;
  y: number;
  mode: HandleMode;
}

/** The one selected path and its selected vertices. */
export interface PathSelection {
  node: Key;
  editing: boolean;
  vertices: VertexInfo[];
}

/** A guide in artboard coordinates: `x` is a vertical line at some x. */
export interface Guide {
  axis: "x" | "y";
  position: number;
}

/** One line of an SVG import's report: what was left out or approximated. */
export interface SvgReportItem {
  kind:
    | "text"
    | "foreign-object"
    | "image"
    | "filter"
    | "mask"
    | "pattern"
    | "dash"
    | "blend"
    | "clip-child"
    | "clip-depth"
    | "radial-shape"
    | "radial-focal"
    | "spread"
    | "join"
    | "skewed-stroke"
    | "clip-union";
  effect: "dropped" | "approximated";
  count: number;
  message: string;
  /** Up to five element IDs, to find them in the source. */
  ids: string[];
}

/** What an SVG import creates, and its report (empty when exact). */
export interface SvgInfo {
  /** The file name, or "Pasted SVG". */
  name: string;
  width: number;
  height: number;
  /** Layers the import creates, the top-level group included. */
  layers: number;
  items: SvgReportItem[];
}

/** Where an SVG import goes. */
export type SvgTarget =
  | { target: "artboard"; artboard?: Key }
  | { target: "new" }
  /** A drop at a canvas point (CSS px). */
  | { target: "point"; at: [number, number] };

export interface SvgImportResult {
  info: SvgInfo;
  artboard: Key;
  /** The imported group. */
  node: Key;
  newArtboard: boolean;
}

/** What changed since the last call (design doc §3). */
export interface ChangeSet {
  artboardList: boolean;
  artboards: Key[];
  structure: Key[];
  nodes: Key[];
  animations: Key[];
  selection: boolean;
  history: boolean;
  document: boolean;
  view: boolean;
  /** The playhead was set, or playback started or stopped. */
  time: boolean;
  /** Design/Animate mode or the shown animation. */
  mode: boolean;
  /** The timeline's rows. */
  timeline: boolean;
  /** A refused edit's message. */
  status: string | null;
}

export type NodePatch = Partial<{
  name: string | null;
  x: number;
  y: number;
  rotation: number;
  scaleX: number;
  scaleY: number;
  originX: number;
  originY: number;
  opacity: number;
  w: number;
  h: number;
  r: number;
  fills: Paint[];
  strokes: Paint[];
  hidden: boolean;
  locked: boolean;
  fillRule: FillRule;
}>;

export type ArtboardPatch = Partial<{
  name: string;
  width: number;
  height: number;
  background: string | null;
  x: number;
  y: number;
  guides: Guide[];
}>;

/** One edit; an array of them is one undo step. */
export type Command =
  | { type: "setNode"; node: Key; patch: NodePatch }
  | { type: "deleteNodes"; nodes: Key[] }
  | { type: "moveNode"; node: Key; parent: Key | null; index: number }
  | { type: "setArtboard"; artboard: Key; patch: ArtboardPatch }
  | { type: "addArtboard"; patch?: ArtboardPatch }
  | { type: "deleteArtboard"; artboard: Key }
  | { type: "select"; nodes?: Key[]; artboard?: Key | null }
  | { type: "group" | "ungroup" | "makeClip" | "releaseClip" | "toggleClip"; nodes: Key[] }
  | { type: "convertToPath"; nodes: Key[] }
  | { type: "setVertexMode"; node: Key; vertices: [number, number][]; mode: HandleMode }
  | { type: "setVertex"; node: Key; contour: number; index: number; x: number; y: number }
  | { type: "addAnimation"; artboard: Key; patch?: AnimationPatch }
  | { type: "setAnimation"; animation: Key; patch: AnimationPatch }
  | { type: "deleteAnimation"; animation: Key }
  | { type: "toggleKey"; node: Key; prop: string }
  | { type: "deleteKeys"; keys: string[] }
  | { type: "setEase"; keys: string[]; ease: Ease }
  | { type: "selectKeys"; keys: string[] }
  | {
      type: "setKeys";
      keys: string[];
      animation: string;
      frame?: number;
      value?: number | string;
    };
