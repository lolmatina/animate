import { useQuery, type ArtboardInfo, type ArtboardLabel, type Key } from "@/shared/engine";

/** Every artboard, in file order. */
export function useArtboards(): ArtboardInfo[] {
  return useQuery<ArtboardInfo[]>("artboards", "", (app) => app.artboards());
}

export function useArtboard(key: Key | null): ArtboardInfo | null {
  return useArtboards().find((a) => a.key === key) ?? null;
}

/** Artboards' screen rectangles, for labels over the canvas. */
export function useArtboardLabels(): ArtboardLabel[] {
  return useQuery<ArtboardLabel[]>("labels", "", (app) => app.artboard_labels());
}
