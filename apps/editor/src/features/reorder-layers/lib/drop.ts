import type { Key, Layer } from "@/shared/engine";

/** Where a row is dropped relative to the row under the pointer. */
export type DropPosition = "above" | "below" | "inside";

interface Found {
  layer: Layer;
  parent: Layer | null;
  /** The list the layer sits in (paint order). */
  siblings: Layer[];
}

function find(tree: Layer[], key: Key, parent: Layer | null = null): Found | null {
  for (const layer of tree) {
    if (layer.key === key) return { layer, parent, siblings: tree };
    const inner = find(layer.children, key, layer);
    if (inner) return inner;
  }
  return null;
}

function contains(layer: Layer, key: Key): boolean {
  return layer.children.some((c) => c.key === key || contains(c, key));
}

/**
 * The `moveNode` arguments for dropping `node` on `target` in an artboard's
 * tree, or null when the drop does nothing or is not allowed. Rows show the
 * top-most layer first, so "above" means later in paint order. Indices count
 * in the list without the moved node (as `moveNode` expects).
 */
export function moveFor(
  tree: Layer[],
  node: Key,
  target: Key,
  position: DropPosition,
): { parent: Key | null; index: number } | null {
  const moved = find(tree, node);
  const at = find(tree, target);
  if (!moved || !at || node === target || contains(moved.layer, target)) return null;
  if (position === "inside") {
    if (at.layer.type !== "group") return null;
    const children = at.layer.children.filter((c) => c.key !== node);
    return { parent: at.layer.key, index: children.length };
  }
  const siblings = at.siblings.filter((s) => s.key !== node);
  const i = siblings.findIndex((s) => s.key === target);
  const index = position === "above" ? i + 1 : i;
  const parent = at.parent?.key ?? null;
  const current = moved.siblings.findIndex((s) => s.key === node);
  if ((moved.parent?.key ?? null) === parent && current === index) return null;
  return { parent, index };
}
