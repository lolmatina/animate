import { ChevronDown, ChevronRight } from "lucide-react";
import { useEffect, useRef } from "react";

import { useAnimate, useTimelineRows, useToggleKey } from "@/entities/animation";
import { NodeIcon, nodeLabel } from "@/entities/node";
import { AnimationPicker, AnimationSettings } from "@/features/edit-animation";
import { KeysContextMenu } from "@/features/edit-keys";
import { PlaybackControls } from "@/features/playback";
import { CurvesToggle } from "@/features/view-options";
import {
  mountTimeline,
  TIMELINE_ROW,
  TIMELINE_RULER,
  useEngine,
  type TimelineRow,
} from "@/shared/engine";
import { cn } from "@/shared/lib";
import { KeyToggle } from "@/shared/ui";

function Row({ row }: { row: TimelineRow }) {
  const engine = useEngine();
  const toggleKey = useToggleKey(row.node);
  const select = () => engine.apply([{ type: "select", nodes: [row.node] }]);
  if (row.prop === null) {
    const Chevron = row.expanded ? ChevronDown : ChevronRight;
    return (
      <div
        className={cn(
          "flex items-center gap-1 pr-2 pl-1",
          row.selected && "bg-selection/15",
        )}
        style={{ height: TIMELINE_ROW }}
        data-testid="timeline-row"
        onClick={select}
      >
        <button
          type="button"
          className="grid size-4 place-items-center text-muted-foreground hover:text-foreground"
          aria-label={row.expanded ? "Collapse" : "Expand"}
          onClick={(e) => {
            e.stopPropagation();
            engine.run((app) => app.set_timeline_expanded(row.node, !row.expanded));
          }}
        >
          <Chevron className="size-3.5" />
        </button>
        <NodeIcon type={row.type} clip={false} />
        <span className="truncate">{nodeLabel({ name: row.label, type: row.type, id: row.id })}</span>
      </div>
    );
  }
  const prop = row.prop;
  // A click picks the track for the curve editor (Shift, Ctrl/Cmd: add or
  // remove it).
  return (
    <div
      className={cn(
        "flex items-center gap-1 pr-2 pl-8 text-muted-foreground",
        row.selected && "bg-selection/15",
        row.trackSelected && "bg-selection/30 text-foreground",
      )}
      style={{ height: TIMELINE_ROW }}
      data-testid="timeline-row"
      data-prop={prop}
      data-track-selected={row.trackSelected || undefined}
      onClick={(e) =>
        engine.run((app) => app.select_track(row.node, prop, e.shiftKey || e.ctrlKey || e.metaKey))
      }
    >
      <span className="flex-1 truncate">{row.label}</span>
      {row.graph && (
        <span className="size-1.5 shrink-0 rounded-full bg-curve" title="Shown in the curve editor" />
      )}
      <KeyToggle
        state={row.keyHere ? "key" : "track"}
        label={row.label ?? prop}
        onToggle={() => toggleKey(prop)}
      />
    </div>
  );
}

/**
 * The timeline (Animate mode): the animation list and settings, playback,
 * the track list (DOM) and the key lanes (a canvas drawn by Rust).
 */
export function Timeline() {
  const engine = useEngine();
  const animate = useAnimate();
  const rows = useTimelineRows();
  const list = useRef<HTMLDivElement>(null);
  const lanes = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const el = lanes.current;
    if (!el) return;
    return mountTimeline(engine, el, {
      scrollRows: (dy) => {
        if (list.current) list.current.scrollTop += dy;
      },
      // Bring the inspector's key panel (shown for the selection) into view.
      onKeyDoubleClick: () =>
        requestAnimationFrame(() =>
          document
            .querySelector("[data-testid=key-panel]")
            ?.scrollIntoView({ block: "nearest", behavior: "smooth" }),
        ),
    });
  }, [engine]);

  let hint: string | null = null;
  if (animate.animation === null) hint = "This artboard has no animation yet.";
  else if (rows.length === 0) hint = "Move the playhead and change a layer to add keys.";

  return (
    <section className="flex min-h-0 flex-1 flex-col" aria-label="Timeline" data-testid="timeline">
      <div className="flex h-9 shrink-0 items-center gap-2 border-b px-2">
        <AnimationPicker />
        <PlaybackControls />
        <div className="ml-auto flex items-center gap-2">
          <AnimationSettings />
          <CurvesToggle />
        </div>
      </div>
      <div className="flex min-h-0 flex-1">
        <div
          ref={list}
          className="w-56 shrink-0 overflow-x-hidden overflow-y-auto border-r [scrollbar-width:none]"
          onScroll={(e) => {
            const y = e.currentTarget.scrollTop;
            engine.run((app) => app.set_timeline_scroll(y));
          }}
        >
          <div
            className="sticky top-0 z-10 border-b bg-background"
            style={{ height: TIMELINE_RULER }}
          />
          {rows.map((row) => (
            <Row key={`${row.node}/${row.prop ?? ""}`} row={row} />
          ))}
          {hint && <p className="p-2 text-muted-foreground">{hint}</p>}
          {/* Room to scroll the last row clear of the bottom edge. */}
          <div style={{ height: TIMELINE_ROW * 2 }} />
        </div>
        <KeysContextMenu>
          <div ref={lanes} className="relative min-w-0 flex-1" />
        </KeysContextMenu>
      </div>
    </section>
  );
}
