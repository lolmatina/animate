import type { ChangeSet } from "./contract";

/**
 * Topics panels subscribe to:
 * - `artboards`: the artboard list or any artboard's data
 * - `layers:<artboard>`: an artboard's node tree
 * - `node:<node>`: a node's values
 * - `selection`, `history`, `view`, `document`, `status`
 * - `labels`: artboard labels on the canvas (view or artboards)
 */
export type Topic = string;

/** Maps change sets to topics, and topics to subscribers and versions. */
export class ChangeStore {
  private versions = new Map<Topic, number>();
  private listeners = new Map<Topic, Set<() => void>>();
  /** Bumped when everything is stale (a new document). */
  private epoch = 0;
  /** The last refused edit's message. */
  status: string | null = null;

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
    return topics;
  }

  publish(c: ChangeSet) {
    if (c.status !== null) this.status = c.status;
    this.notify(ChangeStore.topics(c));
  }

  /** Everything is stale. */
  reset() {
    this.epoch += 1;
    this.status = null;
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
