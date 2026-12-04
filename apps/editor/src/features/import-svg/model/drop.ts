// Dropping SVG files on the canvas: onto an artboard imports into it at the
// drop point; onto empty canvas makes a new artboard there.
import { useEffect, type RefObject } from "react";

import { useEngine } from "@/shared/engine";
import { isSvgFile } from "@/shared/lib";

function hasFiles(e: DragEvent): boolean {
  return e.dataTransfer?.types.includes("Files") ?? false;
}

/** Accepts SVG files dropped on `target` (the canvas's container). */
export function useSvgDrop(target: RefObject<HTMLElement | null>) {
  const engine = useEngine();
  useEffect(() => {
    const el = target.current;
    if (!el) return;
    const onDragOver = (e: DragEvent) => {
      if (!hasFiles(e)) return;
      e.preventDefault();
      if (e.dataTransfer) e.dataTransfer.dropEffect = "copy";
    };
    const onDrop = (e: DragEvent) => {
      if (!hasFiles(e)) return;
      e.preventDefault();
      const files = [...(e.dataTransfer?.files ?? [])];
      const svgs = files.filter(isSvgFile);
      if (svgs.length === 0) {
        engine.store.setStatus("Only SVG files can be dropped here", true);
        return;
      }
      const rect = el.getBoundingClientRect();
      const at: [number, number] = [e.clientX - rect.left, e.clientY - rect.top];
      // One undo step per file, in order.
      void (async () => {
        for (const file of svgs) {
          const bytes = new Uint8Array(await file.arrayBuffer());
          engine.importSvg(bytes, file.name, { target: "point", at });
        }
      })();
    };
    el.addEventListener("dragover", onDragOver);
    el.addEventListener("drop", onDrop);
    return () => {
      el.removeEventListener("dragover", onDragOver);
      el.removeEventListener("drop", onDrop);
    };
  }, [engine, target]);
}
