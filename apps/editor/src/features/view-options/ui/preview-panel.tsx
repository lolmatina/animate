import { X } from "lucide-react";
import { useEffect, useRef } from "react";

import { useArtboard } from "@/entities/artboard";
import { useSelection } from "@/entities/selection";
import { useEngine } from "@/shared/engine";
import { Button } from "@/shared/ui";

import { setViewOptions, useViewOptions } from "../model/options";

/** Width of the preview in CSS px. */
const WIDTH = 240;

/**
 * The parity preview (design doc §5.1): the active artboard as the runtime
 * draws it with Canvas2D, its default backend, from the same animation
 * state as the WebGL2 canvas.
 */
export function PreviewPanel() {
  const options = useViewOptions();
  return options.preview ? <Preview /> : null;
}

function Preview() {
  const engine = useEngine();
  const canvas = useRef<HTMLCanvasElement>(null);
  const selection = useSelection();
  const artboard = useArtboard(selection.activeArtboard);
  const aspect = artboard && artboard.width > 0 ? artboard.height / artboard.width : 0.75;
  const height = Math.round(Math.min(Math.max(WIDTH * aspect, 60), 320));

  useEffect(() => {
    const el = canvas.current;
    if (!el) return;
    engine.run((app) => app.set_preview_canvas(el));
    return () => engine.run((app) => app.set_preview_canvas(undefined));
  }, [engine]);

  useEffect(() => {
    const el = canvas.current;
    if (!el) return;
    const ratio = window.devicePixelRatio || 1;
    el.width = Math.round(WIDTH * ratio);
    el.height = Math.round(height * ratio);
    engine.run((app) => app.set_preview_size(el.width, el.height));
  }, [engine, height]);

  return (
    <div
      className="absolute right-3 bottom-3 z-10 overflow-hidden rounded-md border bg-background shadow-lg"
      data-testid="preview"
    >
      <div className="flex h-6 items-center justify-between border-b pr-0.5 pl-2 text-[11px] text-muted-foreground">
        Canvas2D
        <Button
          variant="ghost"
          size="icon"
          className="size-5"
          aria-label="Close preview"
          onClick={() => setViewOptions({ preview: false })}
        >
          <X className="size-3" />
        </Button>
      </div>
      <canvas ref={canvas} className="block bg-canvas" style={{ width: WIDTH, height }} />
    </div>
  );
}
