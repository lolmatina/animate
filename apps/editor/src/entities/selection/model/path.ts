import { useMemo } from "react";

import { useEngine, useTopic, type Key, type PathSelection } from "@/shared/engine";

/**
 * The selected path's editing state and selected vertices (with their
 * positions and modes); null unless exactly this path is selected.
 */
export function usePathSelection(node: Key): PathSelection | null {
  const engine = useEngine();
  const selection = useTopic("selection");
  const view = useTopic("view");
  const values = useTopic(`node:${node}`);
  return useMemo(() => {
    const info = JSON.parse(engine.app.path_selection()) as PathSelection | null;
    return info?.node === node ? info : null;
  }, [engine, node, selection, view, values]);
}
