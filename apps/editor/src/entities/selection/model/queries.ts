import { useQuery, type SelectionInfo } from "@/shared/engine";

/** Selected nodes (in selection order) or artboard, and the active artboard. */
export function useSelection(): SelectionInfo {
  return useQuery<SelectionInfo>("selection", "", (app) => app.selection());
}
