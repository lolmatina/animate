// What Ctrl/Cmd+V pastes: the editor's own copy (layers or keys) or SVG from
// the system clipboard, whichever was copied last (design doc "Milestone 8
// plan"). An internal copy writes a marker with a per-copy token to the
// system clipboard; a later copy elsewhere replaces it.
import { looksLikeSvg } from "@/shared/lib";

/** The clipboard type of the marker an internal copy writes. */
export const COPY_MARKER = "application/x-animate";

/** The parts of `DataTransfer` the decision reads. */
export interface ClipboardData {
  getData(type: string): string;
}

export type PasteSource = { kind: "internal" } | { kind: "svg"; text: string };

/**
 * The marker with this session's last token: our copy is the newest.
 * Otherwise SVG (`image/svg+xml`, or SVG text): import it. Otherwise the
 * internal clipboard (whatever was copied last; nothing if nothing was).
 */
export function pasteSource(data: ClipboardData | null, token: string | null): PasteSource {
  if (!data) return { kind: "internal" };
  if (token !== null && data.getData(COPY_MARKER) === token) return { kind: "internal" };
  const svg = data.getData("image/svg+xml");
  if (svg && looksLikeSvg(svg)) return { kind: "svg", text: svg };
  const text = data.getData("text/plain");
  if (looksLikeSvg(text)) return { kind: "svg", text };
  return { kind: "internal" };
}
