// The JSON contract with `animate-editor` (crates/editor/src/json.rs).
// Keys are opaque strings that survive ID edits, undo and deletes.

export type Key = string;

export type NodeType = "group" | "rect" | "ellipse" | "path";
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
  expanded: boolean;
  clip: boolean;
}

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

export type Tool = "select" | "hand";

export interface ViewInfo {
  x: number;
  y: number;
  zoom: number;
  tool: Tool;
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
  expanded: boolean;
}>;

export type ArtboardPatch = Partial<{
  name: string;
  width: number;
  height: number;
  background: string | null;
  x: number;
  y: number;
}>;

/** One edit; an array of them is one undo step. */
export type Command =
  | { type: "setNode"; node: Key; patch: NodePatch }
  | { type: "deleteNodes"; nodes: Key[] }
  | { type: "moveNode"; node: Key; parent: Key | null; index: number }
  | { type: "setArtboard"; artboard: Key; patch: ArtboardPatch }
  | { type: "addArtboard"; patch?: ArtboardPatch }
  | { type: "deleteArtboard"; artboard: Key }
  | { type: "select"; nodes?: Key[]; artboard?: Key | null };
