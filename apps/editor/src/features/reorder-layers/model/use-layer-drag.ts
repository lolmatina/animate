import { useState, type DragEvent } from "react";

import { useEngine, type Key, type Layer } from "@/shared/engine";

import { moveFor, type DropPosition } from "../lib/drop";

const MIME = "application/x-animate-layer";

/** Drag and drop of layer rows within one artboard's tree. */
export function useLayerDrag(artboard: Key, tree: Layer[]) {
  const engine = useEngine();
  const [dragged, setDragged] = useState<Key | null>(null);
  const [target, setTarget] = useState<{ key: Key; position: DropPosition } | null>(null);

  const positionAt = (e: DragEvent<HTMLElement>, layer: Layer): DropPosition => {
    const r = e.currentTarget.getBoundingClientRect();
    const f = (e.clientY - r.top) / r.height;
    if (layer.type === "group") return f < 0.25 ? "above" : f > 0.75 ? "below" : "inside";
    return f < 0.5 ? "above" : "below";
  };

  const end = () => {
    setDragged(null);
    setTarget(null);
  };

  return {
    /** The drop indicator to show. */
    target,
    rowProps: (layer: Layer) => ({
      draggable: true,
      onDragStart: (e: DragEvent<HTMLElement>) => {
        e.dataTransfer.setData(MIME, `${artboard}/${layer.key}`);
        e.dataTransfer.effectAllowed = "move";
        setDragged(layer.key);
      },
      onDragOver: (e: DragEvent<HTMLElement>) => {
        // Rows of another artboard's tree never accept the drop.
        if (dragged === null) return;
        const position = positionAt(e, layer);
        if (!moveFor(tree, dragged, layer.key, position)) {
          setTarget(null);
          return;
        }
        e.preventDefault();
        e.dataTransfer.dropEffect = "move";
        if (target?.key !== layer.key || target.position !== position) {
          setTarget({ key: layer.key, position });
        }
      },
      onDrop: (e: DragEvent<HTMLElement>) => {
        e.preventDefault();
        const move = dragged && moveFor(tree, dragged, layer.key, positionAt(e, layer));
        if (dragged && move) {
          engine.apply([{ type: "moveNode", node: dragged, ...move }], "Move layer");
        }
        end();
      },
      onDragEnd: end,
    }),
  };
}
