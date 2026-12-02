import { useMemo } from "react";

import { useEngine, type Key, type NodeInfo } from "@/shared/engine";

/** A property's keys at the playhead, as a key toggle shows them. */
export type KeyToggleState = "key" | "track" | "none";

export function keyStateOf(node: NodeInfo, prop: string): KeyToggleState {
  return node.keyState[prop] ?? "none";
}

/** Adds a key at the playhead with the shown value, or removes the one there. */
export function useToggleKey(node: Key): (prop: string) => void {
  const engine = useEngine();
  return useMemo(
    () => (prop: string) => {
      engine.apply([{ type: "toggleKey", node, prop }]);
    },
    [engine, node],
  );
}

/** Frames, for display: the playhead's frame at `fps`. */
export function frameOf(time: number, fps: number): number {
  return Math.round(time * fps);
}
