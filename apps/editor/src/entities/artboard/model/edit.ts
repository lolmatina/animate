import { useMemo } from "react";

import { useEngine, type ArtboardPatch, type Key } from "@/shared/engine";

/** Edits of one artboard: single edits, and gestures for scrubbing. */
export function useArtboardEditor(key: Key) {
  const engine = useEngine();
  return useMemo(() => {
    const command = (patch: ArtboardPatch) => [
      { type: "setArtboard" as const, artboard: key, patch },
    ];
    return {
      commit: (patch: ArtboardPatch, label?: string) => engine.apply(command(patch), label),
      /** Number-field callbacks for one value. */
      field: (label: string, patch: (v: number) => ArtboardPatch) => ({
        onCommit: (v: number) => engine.apply(command(patch(v)), `Change ${label}`),
        onScrubStart: () => engine.beginGesture(`Change ${label}`),
        onScrub: (v: number) => engine.updateGesture(command(patch(v))),
        onScrubEnd: (commit: boolean) => engine.endGesture(commit),
      }),
      /** Color-field callbacks for one color. */
      color: (label: string, patch: (hex: string) => ArtboardPatch) => ({
        onCommit: (hex: string) => engine.apply(command(patch(hex)), `Change ${label}`),
        onPickStart: () => engine.beginGesture(`Change ${label}`),
        onPick: (hex: string) => engine.updateGesture(command(patch(hex))),
        onPickEnd: () => engine.endGesture(true),
      }),
    };
  }, [engine, key]);
}
