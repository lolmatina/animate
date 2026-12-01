import { useQuery, type HistoryInfo, type ViewInfo } from "@/shared/engine";

/** Undo/redo availability and labels, and whether there are unsaved changes. */
export function useHistory(): HistoryInfo {
  return useQuery<HistoryInfo>("history", "", (app) => app.history());
}

/** Camera and tool. */
export function useView(): ViewInfo {
  return useQuery<ViewInfo>("view", "", (app) => app.view());
}
