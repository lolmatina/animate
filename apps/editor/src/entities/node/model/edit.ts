import { useMemo } from "react";

import { useEngine, type Key, type NodePatch } from "@/shared/engine";

/** Edits of one node: single edits, and gestures for scrubbing and picking. */
export interface NodeEditor {
  commit(patch: NodePatch, label?: string): boolean;
  begin(label: string): void;
  update(patch: NodePatch): void;
  end(commit: boolean): void;
}

export function useNodeEditor(key: Key): NodeEditor {
  const engine = useEngine();
  return useMemo(
    () => ({
      commit: (patch, label) => engine.apply([{ type: "setNode", node: key, patch }], label),
      begin: (label) => engine.beginGesture(label),
      update: (patch) => engine.updateGesture([{ type: "setNode", node: key, patch }]),
      end: (commit) => engine.endGesture(commit),
    }),
    [engine, key],
  );
}

/**
 * Number-field callbacks that edit one value: a typed value is one undo
 * step, and scrubbing is one gesture.
 */
export function bindField<T>(
  editor: NodeEditor,
  label: string,
  patch: (value: T) => NodePatch,
) {
  return {
    onCommit: (v: T) => editor.commit(patch(v), `Change ${label}`),
    onScrubStart: () => editor.begin(`Change ${label}`),
    onScrub: (v: T) => editor.update(patch(v)),
    onScrubEnd: (commit: boolean) => editor.end(commit),
  };
}
