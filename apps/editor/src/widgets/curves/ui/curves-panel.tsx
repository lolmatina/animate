import { Maximize } from "lucide-react";
import { useEffect, useRef } from "react";

import { useAnimate, useCurveTracks } from "@/entities/animation";
import { nodeLabel } from "@/entities/node";
import { KeysContextMenu } from "@/features/edit-keys";
import { mountCurves, TIMELINE_RULER, useEngine, type CurveTrack } from "@/shared/engine";
import { cn } from "@/shared/lib";
import { Button } from "@/shared/ui";

const SWATCH: Record<CurveTrack["role"], string> = {
  curve: "bg-curve",
  "curve-x": "bg-curve-x",
  "curve-y": "bg-curve-y",
};

/**
 * The curve editor (Animate mode): a legend of the shown curves and the
 * value graph (a canvas drawn by Rust), above the timeline, whose time axis
 * it shares.
 */
export function CurvesPanel() {
  const engine = useEngine();
  const animate = useAnimate();
  const { tracks, colors } = useCurveTracks();
  const graph = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const el = graph.current;
    if (!el) return;
    return mountCurves(engine, el);
  }, [engine]);

  let hint: string | null = null;
  if (animate.animation === null) hint = "This artboard has no animation yet.";
  else if (tracks.length === 0 && colors > 0) hint = "Color tracks have no curve.";
  else if (tracks.length === 0) hint = "Select a layer or a property in the timeline.";

  return (
    <section className="flex min-h-0 flex-1" aria-label="Curves" data-testid="curves">
      <div className="flex w-56 shrink-0 flex-col overflow-y-auto border-r">
        <div
          className="sticky top-0 flex shrink-0 items-center justify-between border-b bg-background pr-0.5 pl-2 font-medium"
          style={{ height: TIMELINE_RULER }}
        >
          Curves
          <Button
            variant="ghost"
            size="icon"
            className="size-5"
            title="Fit curves (F)"
            aria-label="Fit curves"
            onClick={() => engine.run((app) => app.fit_curves())}
          >
            <Maximize className="size-3.5" />
          </Button>
        </div>
        {tracks.map((t) => (
          <button
            key={`${t.node}/${t.prop}`}
            type="button"
            className="flex h-6 shrink-0 items-center gap-2 px-2 text-left hover:bg-accent/50"
            title="Select this curve's keys"
            data-testid="curve-legend"
            onClick={() => engine.run((app) => app.select_curve_keys(t.node, t.prop))}
          >
            <span className={cn("h-0.5 w-3 shrink-0 rounded-full", SWATCH[t.role])} />
            <span className="truncate text-muted-foreground">
              {nodeLabel({ name: t.name, type: t.type, id: t.id })}
            </span>
            <span className="ml-auto shrink-0">{t.label}</span>
          </button>
        ))}
      </div>
      <KeysContextMenu>
        <div ref={graph} className="relative min-w-0 flex-1">
          {hint && (
            <p className="pointer-events-none absolute inset-x-0 top-1/2 text-center text-muted-foreground">
              {hint}
            </p>
          )}
        </div>
      </KeysContextMenu>
    </section>
  );
}
