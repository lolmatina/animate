import { useState, type DragEvent } from "react";

import { useEngine, type Key, type Layer } from "@/shared/engine";

import { moveFor, type DropPosition } from "../lib/drop";

const MIME = "application/x-animate-layer";

/**
 * Drag and drop of layer rows, each within its own artboard's tree.
 * `trees` maps every artboard to its tree.
 */
export function useLayerDrag(trees: ReadonlyMap<Key, Layer[]>) {
  const engine = useEngine();
  const [dragged, setDragged] = useState<{ artboard: Key; key: Key } | null>(null);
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

  /** The move for a drop on `layer`, when it stays in the dragged layer's artboard. */
  const moveTo = (artboard: Key, layer: Layer, position: DropPosition) => {
    if (dragged?.artboard !== artboard) return null;
    return moveFor(trees.get(artboard) ?? [], dragged.key, layer.key, position);
  };

  return {
    /** The drop indicator to show. */
    target,
    rowProps: (artboard: Key, layer: Layer) => ({
      draggable: true,
      onDragStart: (e: DragEvent<HTMLElement>) => {
        e.dataTransfer.setData(MIME, `${artboard}/${layer.key}`);
        e.dataTransfer.effectAllowed = "move";
        setDragged({ artboard, key: layer.key });
      },
      onDragOver: (e: DragEvent<HTMLElement>) => {
        if (dragged === null) return;
        const position = positionAt(e, layer);
        // Rows of another artboard's tree never accept the drop.
        if (!moveTo(artboard, layer, position)) {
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
        const move = moveTo(artboard, layer, positionAt(e, layer));
        if (dragged && move) {
          engine.apply([{ type: "moveNode", node: dragged.key, ...move }], "Move layer");
        }
        end();
      },
      onDragEnd: end,
    }),
  };
}
