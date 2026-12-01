import { useQuery, type Key, type Layer, type NodeInfo } from "@/shared/engine";

/** A node's values; null once it is gone. */
export function useNode(key: Key): NodeInfo | null {
  return useQuery<NodeInfo | null>(`node:${key}`, key, (app) => app.node(key));
}

/** An artboard's node tree (paint order, bottom first); null once it is gone. */
export function useLayers(artboard: Key): Layer[] | null {
  return useQuery<Layer[] | null>(`layers:${artboard}`, artboard, (app) => app.layers(artboard));
}
