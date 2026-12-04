import { useMemo } from "react";

import {
  useEngine,
  useQuery,
  type CurveTracks,
  type Ease,
  type EasePreset,
  type Engine,
  type KeyEase,
  type KeyInfo,
} from "@/shared/engine";

let presets: EasePreset[] | undefined;

/** Every ease preset, in menu order (one list in crates/editor/src/easing.rs). */
export function easePresets(engine: Engine): EasePreset[] {
  presets ??= JSON.parse(engine.app.ease_presets()) as EasePreset[];
  return presets;
}

export interface PresetMenu {
  /** Hold, Linear; the CSS curves; the Back curves. */
  groups: EasePreset[][];
  /** "More": In, Out, In-out per family. */
  families: { family: string; presets: EasePreset[] }[];
}

/** The presets grouped as the menus show them. */
export function usePresetMenu(): PresetMenu {
  const engine = useEngine();
  return useMemo(() => {
    const all = easePresets(engine);
    const groups = (["basic", "css", "back"] as const).map((g) => all.filter((p) => p.group === g));
    const families: PresetMenu["families"] = [];
    for (const p of all) {
      if (p.group !== "more" || !p.family) continue;
      let entry = families.find((f) => f.family === p.family);
      if (!entry) {
        entry = { family: p.family, presets: [] };
        families.push(entry);
      }
      entry.presets.push(p);
    }
    return { groups, families };
  }, [engine]);
}

/** The selected keys' ease (the interpolation panel). */
export function useKeyEase(): KeyEase {
  return useQuery<KeyEase>(["selection", "animations"], "", (app) => app.key_ease());
}

/** The selected keys' frame, value, property and layer (the key panel). */
export function useKeyInfo(): KeyInfo {
  return useQuery<KeyInfo>(["selection", "animations"], "", (app) => app.key_info());
}

/** Moves the selected keys to a frame and/or sets their value (one step). */
export function setSelectedKeys(engine: Engine, edit: { frame?: number; value?: number | string }) {
  const keys = JSON.parse(engine.app.selected_keys()) as string[];
  const info = JSON.parse(engine.app.key_info()) as KeyInfo;
  if (keys.length > 0 && info.animation) {
    engine.apply([{ type: "setKeys", keys, animation: info.animation, ...edit }], "Edit keys");
  }
}

/** The curves the curve editor shows, for its legend. */
export function useCurveTracks(): CurveTracks {
  return useQuery<CurveTracks>(["timeline", "animate"], "", (app) => app.curve_tracks());
}

/** Sets the ease of the segments starting at the selected keys (one step). */
export function setSelectedEase(engine: Engine, ease: Ease) {
  const keys = JSON.parse(engine.app.selected_keys()) as string[];
  if (keys.length > 0) engine.apply([{ type: "setEase", keys, ease }]);
}

/** The cubic numbers an ease is edited as (Linear: the thirds). */
export function cubicOf(ease: Ease): [number, number, number, number] {
  if (ease === "linear") return [1 / 3, 1 / 3, 2 / 3, 2 / 3];
  if (ease === "hold") return [0.42, 0, 0.58, 1];
  return ease;
}
