import { useQuery, type Key, type Layer, type NodeInfo } from "@/shared/engine";

/**
 * A node's values (at the playhead in Animate mode); null once it is gone.
 */
export function useNode(key: Key): NodeInfo | null {
  return useQuery<NodeInfo | null>([`node:${key}`, "animated"], key, (app) => app.node(key));
}

/** An artboard's node tree (paint order, bottom first); null once it is gone. */
export function useLayers(artboard: Key): Layer[] | null {
  return useQuery<Layer[] | null>(`layers:${artboard}`, artboard, (app) => app.layers(artboard));
}

/** The node trees of several artboards, in order (null for one that is gone). */
export function useLayerTrees(artboards: readonly Key[]): (Layer[] | null)[] {
  return useQuery<(Layer[] | null)[]>(
    artboards.map((a) => `layers:${a}`),
    artboards.join(","),
    (app) => `[${artboards.map((a) => app.layers(a)).join(",")}]`,
  );
}
