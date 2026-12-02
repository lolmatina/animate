import { useAnimate } from "@/entities/animation";
import { useEngine } from "@/shared/engine";
import { ToggleGroup, ToggleGroupItem } from "@/shared/ui";

/**
 * Design mode edits base values; Animate mode shows the timeline and keys
 * every change at the playhead.
 */
export function ModeSwitch() {
  const engine = useEngine();
  const animate = useAnimate();
  return (
    <ToggleGroup
      type="single"
      size="sm"
      variant="outline"
      value={animate.on ? "animate" : "design"}
      aria-label="Mode"
      onValueChange={(mode) => {
        if (mode) engine.run((app) => app.set_animate(mode === "animate"));
      }}
    >
      <ToggleGroupItem value="design" className="px-2.5 text-xs">
        Design
      </ToggleGroupItem>
      <ToggleGroupItem value="animate" className="px-2.5 text-xs">
        Animate
      </ToggleGroupItem>
    </ToggleGroup>
  );
}
