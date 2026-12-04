import type { ChangeSet, SvgInfo } from "./contract";

/**
 * Topics panels subscribe to:
 * - `artboards`: the artboard list or any artboard's data
 * - `layers:<artboard>`: an artboard's node tree
 * - `node:<node>`: a node's values
 * - `selection`, `history`, `view`, `document`, `status`
 * - `labels`: artboard labels on the canvas (view or artboards)
 * - `project`: anything saved in the project file (autosave)
 * - `animate`: mode, shown animation, playhead and playback (not every
 *   played frame; the time display reads the engine each frame)
 * - `animations`: any animation's data, tracks or keys
 * - `timeline`: the timeline's rows (also on selection and time changes)
 * - `animated`: anything that changes what Animate mode shows for a node
 *   (time, mode, keys); node queries subscribe to it with `node:<key>`
 * - `import`: the last SVG import's report
 */
export type Topic = string;

/** A message for the status bar: a refused edit, or the result of an action. */
export interface Status {
  text: string;
  error: boolean;
  /** Offers the last SVG import's report. */
  details?: "import";
}

/** Maps change sets to topics, and topics to subscribers and versions. */
export class ChangeStore {
  private versions = new Map<Topic, number>();
  private listeners = new Map<Topic, Set<() => void>>();
  /** Bumped when everything is stale (a new document). */
  private epoch = 0;
  /** The last message (refused edits are errors). */
  status: Status | null = null;
  /** The last SVG import's report, until the next import. */
  lastImport: SvgInfo | null = null;

  subscribe(topic: Topic, listener: () => void): () => void {
    let set = this.listeners.get(topic);
    if (!set) {
      set = new Set();
      this.listeners.set(topic, set);
    }
    set.add(listener);
    return () => {
      set.delete(listener);
    };
  }

  /** Changes whenever the topic does; a `useSyncExternalStore` snapshot. */
  version(topic: Topic): string {
    return `${this.epoch}:${this.versions.get(topic) ?? 0}`;
  }

  /** The topics a change set touches. */
  static topics(c: ChangeSet): Set<Topic> {
    const topics = new Set<Topic>();
    if (c.artboardList || c.artboards.length > 0) {
      topics.add("artboards");
      topics.add("labels");
    }
    for (const a of c.structure) topics.add(`layers:${a}`);
    for (const n of c.nodes) topics.add(`node:${n}`);
    if (c.selection) topics.add("selection");
    if (c.history) topics.add("history");
    if (c.view) {
      topics.add("view");
      topics.add("labels");
    }
    if (c.document) topics.add("document");
    if (c.status !== null) topics.add("status");
    const animations = c.animations.length > 0;
    if (animations) topics.add("animations");
    if (c.time || c.mode || animations) {
      topics.add("animate");
      topics.add("animated");
      topics.add("timeline");
    }
    if (c.timeline || c.selection) topics.add("timeline");
    // The project file holds the document plus the camera, the expansion
    // of layers and the active artboard.
    if (
      c.document ||
      c.view ||
      c.mode ||
      c.selection ||
      c.artboardList ||
      c.artboards.length > 0 ||
      c.structure.length > 0
    ) {
      topics.add("project");
    }
    return topics;
  }

  publish(c: ChangeSet) {
    if (c.status !== null) this.status = { text: c.status, error: true };
    this.notify(ChangeStore.topics(c));
  }

  /** Shows a message in the status bar. */
  setStatus(text: string, error = false) {
    this.status = { text, error };
    this.notify(new Set(["status"]));
  }

  /** Keeps an import's report and says what was imported (or pasted). */
  setImport(info: SvgInfo, paste = false) {
    this.lastImport = info;
    const exact = info.items.length === 0;
    const what = paste ? "Pasted SVG" : `Imported ${info.name}`;
    this.status = {
      text: exact ? what : `${what}; some of it was left out or approximated`,
      error: false,
      details: exact ? undefined : "import",
    };
    this.notify(new Set(["import", "status"]));
  }

  /** Everything is stale. */
  reset() {
    this.epoch += 1;
    this.status = null;
    this.lastImport = null;
    for (const set of this.listeners.values()) for (const l of [...set]) l();
  }

  /** Clears the status message. */
  clearStatus() {
    if (this.status !== null) {
      this.status = null;
      this.notify(new Set(["status"]));
    }
  }

  private notify(topics: Set<Topic>) {
    for (const t of topics) this.versions.set(t, (this.versions.get(t) ?? 0) + 1);
    for (const t of topics) {
      const set = this.listeners.get(t);
      if (set) for (const l of [...set]) l();
    }
  }
}
