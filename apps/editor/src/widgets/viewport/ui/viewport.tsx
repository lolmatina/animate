import { useEffect, useRef } from "react";

import { useArtboardLabels } from "@/entities/artboard";
import { SelectionContextMenu } from "@/features/edit-structure";
import { useSvgDrop } from "@/features/import-svg";
import { PreviewPanel } from "@/features/view-options";
import { mountCanvas, useEngine } from "@/shared/engine";
import { cn } from "@/shared/lib";

/**
 * The infinite canvas: every artboard, the overlay, and artboard names.
 * SVG files dropped on it are imported.
 */
export function Viewport() {
  const engine = useEngine();
  const container = useRef<HTMLDivElement>(null);
  const labels = useArtboardLabels();

  useEffect(() => {
    const el = container.current;
    return el ? mountCanvas(engine, el) : undefined;
  }, [engine]);
  useSvgDrop(container);

  return (
    <div className="relative min-w-0 flex-1 overflow-hidden bg-canvas">
      {/* The engine selects on right-click and decides whether this opens. */}
      <SelectionContextMenu>
        <div ref={container} className="absolute inset-0" data-testid="viewport" />
      </SelectionContextMenu>
      {labels.map((l) => (
        <button
          key={l.key}
          type="button"
          className={cn(
            "absolute max-w-60 -translate-y-full truncate pb-1 text-left text-[11px] text-muted-foreground",
            "hover:text-foreground",
            l.selected && "text-selection hover:text-selection",
          )}
          style={{ left: l.x, top: l.y, maxWidth: Math.max(l.width, 40) }}
          onPointerDown={(e) => e.stopPropagation()}
          onClick={() => engine.apply([{ type: "select", artboard: l.key }])}
        >
          {l.name}
        </button>
      ))}
      <PreviewPanel />
    </div>
  );
}
