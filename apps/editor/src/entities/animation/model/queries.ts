import {
  useQuery,
  type AnimateInfo,
  type AnimationInfo,
  type Key,
  type TimelineRow,
} from "@/shared/engine";

/** Design/Animate mode, the shown animation, the playhead and playback. */
export function useAnimate(): AnimateInfo {
  return useQuery<AnimateInfo>("animate", "", (app) => app.animate_state());
}

/** An artboard's animations, in file order. */
export function useAnimations(artboard: Key | null): AnimationInfo[] {
  return useQuery<AnimationInfo[]>(
    ["animations", "artboards"],
    artboard ?? "",
    (app) => (artboard ? app.animations(artboard) : "[]"),
  );
}

/** The timeline's track list, top to bottom. */
export function useTimelineRows(): TimelineRow[] {
  return useQuery<TimelineRow[]>(["timeline", "animate"], "", (app) => app.timeline_rows());
}
