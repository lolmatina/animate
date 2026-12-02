import { useAnimate, useAnimations } from "@/entities/animation";
import { useEngine, type AnimationPatch, type LoopMode } from "@/shared/engine";
import {
  NumberField,
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/shared/ui";

const LOOPS: { value: LoopMode; label: string }[] = [
  { value: "oneShot", label: "One shot" },
  { value: "loop", label: "Loop" },
  { value: "pingPong", label: "Ping-pong" },
];

/** The shown animation's duration (seconds), frame rate and loop mode. */
export function AnimationSettings() {
  const engine = useEngine();
  const animate = useAnimate();
  const current = useAnimations(animate.artboard).find((a) => a.key === animate.animation);
  if (!current) return null;
  const set = (patch: AnimationPatch, label: string) =>
    engine.apply([{ type: "setAnimation", animation: current.key, patch }], label);
  const scrub = (label: string, patch: (v: number) => AnimationPatch) => ({
    onCommit: (v: number) => set(patch(v), `Change ${label}`),
    onScrubStart: () => engine.beginGesture(`Change ${label}`),
    onScrub: (v: number) =>
      engine.updateGesture([{ type: "setAnimation", animation: current.key, patch: patch(v) }]),
    onScrubEnd: (commit: boolean) => engine.endGesture(commit),
  });
  return (
    <div className="flex items-center gap-1.5">
      <NumberField
        className="w-24"
        label="Dur"
        title="Duration (seconds)"
        value={current.duration}
        min={0}
        step={0.01}
        precision={2}
        suffix="s"
        {...scrub("duration", (duration) => ({ duration }))}
      />
      <NumberField
        className="w-20"
        label="FPS"
        title="Frames per second"
        value={current.fps ?? 60}
        min={1}
        max={240}
        precision={0}
        {...scrub("frame rate", (fps) => ({ fps }))}
      />
      <Select
        value={current.loop}
        onValueChange={(loop) => set({ loop: loop as LoopMode }, "Change loop mode")}
      >
        <SelectTrigger size="sm" aria-label="Loop mode" className="h-7 w-28 text-xs">
          <SelectValue />
        </SelectTrigger>
        <SelectContent>
          {LOOPS.map((l) => (
            <SelectItem key={l.value} value={l.value} className="text-xs">
              {l.label}
            </SelectItem>
          ))}
        </SelectContent>
      </Select>
    </div>
  );
}
