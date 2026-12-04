// Copy, paste, delete, group, ungroup, clips and convert to path, on the
// selected layers.
import { useEffect, useMemo } from "react";

import { useSelection } from "@/entities/selection";
import {
  useEngine,
  useTopic,
  type Command,
  type Engine,
  type Key,
  type NodeInfo,
} from "@/shared/engine";
import { hasMod, isTyping } from "@/shared/lib";

import { COPY_MARKER, pasteSource } from "../lib/paste";

export interface StructureAction {
  label: string;
  /** Shortcut text, for menus. */
  shortcut?: string;
  enabled: boolean;
  run: () => void;
}

export interface StructureActions {
  group: StructureAction;
  ungroup: StructureAction;
  clip: StructureAction;
  convert: StructureAction;
}

const MOD = typeof navigator !== "undefined" && /Mac|iPhone|iPad/.test(navigator.platform)
  ? "⌘"
  : "Ctrl+";
const ALT = MOD === "⌘" ? "⌥" : "Alt+";

const plural = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`;

/** Copies the selected layers (with their tracks) and says so. */
export function copyLayers(engine: Engine) {
  const n = engine.app.copy_nodes();
  if (n > 0) engine.store.setStatus(`Copied ${plural(n, "layer", "layers")}`);
}

/** Copy, paste and delete for the layer and canvas context menus. */
export function clipboardActions(engine: Engine, nodes: Key[]): StructureAction[] {
  return [
    {
      label: "Copy",
      shortcut: `${MOD}C`,
      enabled: nodes.length > 0,
      run: () => copyLayers(engine),
    },
    {
      label: "Paste",
      shortcut: `${MOD}V`,
      enabled: engine.app.can_paste_nodes(),
      run: () => engine.run((app) => app.paste_nodes()),
    },
    {
      label: "Delete",
      shortcut: "Del",
      enabled: nodes.length > 0,
      run: () => engine.apply([{ type: "deleteNodes", nodes }], "Delete"),
    },
  ];
}

/** The token of this session's last copy (see `pasteSource`). */
let copyToken: string | null = null;
let copies = 0;

/**
 * Ctrl/Cmd+C copies the selected keys (Animate mode) or layers and marks
 * the system clipboard as ours; Ctrl/Cmd+V pastes whichever was copied
 * last: our copy, or SVG copied elsewhere (imported into the active
 * artboard). Through the `copy` and `paste` events, so the system
 * clipboard is readable without a permission prompt; fields keep their own
 * copy and paste.
 */
export function useClipboardShortcuts() {
  const engine = useEngine();
  useEffect(() => {
    const onCopy = (e: ClipboardEvent) => {
      if (isTyping(e.target)) return;
      const [what, count] = engine.app.copy().split(":");
      // Nothing copied: the browser copies any selected text as usual.
      if (what !== "keys" && what !== "nodes") return;
      e.preventDefault();
      copies += 1;
      copyToken = `${Date.now().toString(36)}-${copies}`;
      e.clipboardData?.setData(COPY_MARKER, copyToken);
      const n = Number(count);
      engine.store.setStatus(
        `Copied ${what === "keys" ? plural(n, "key", "keys") : plural(n, "layer", "layers")}`,
      );
    };
    const onPaste = (e: ClipboardEvent) => {
      if (isTyping(e.target)) return;
      e.preventDefault();
      const source = pasteSource(e.clipboardData, copyToken);
      if (source.kind === "svg") {
        const bytes = new TextEncoder().encode(source.text);
        engine.importSvg(bytes, "Pasted SVG", { target: "artboard" }, true);
      } else {
        engine.run((app) => app.paste());
      }
    };
    document.addEventListener("copy", onCopy);
    document.addEventListener("paste", onPaste);
    return () => {
      document.removeEventListener("copy", onCopy);
      document.removeEventListener("paste", onPaste);
    };
  }, [engine]);
}

/** The structure commands for the current selection. */
export function useStructureActions(): StructureActions {
  const engine = useEngine();
  const selection = useSelection();
  const document = useTopic("document");
  // `document` changes with every edit (types, clips).
  const nodes = useMemo(
    () =>
      selection.nodes
        .map((k) => JSON.parse(engine.app.node(k)) as NodeInfo | null)
        .filter((n): n is NodeInfo => n !== null),
    [engine, selection, document],
  );
  return useMemo(() => {
    const keys: Key[] = nodes.map((n) => n.key);
    const run = (type: Extract<Command, { nodes: Key[] }>["type"], label: string) => () =>
      engine.apply([{ type, nodes: keys } as Command], label);
    const holdsClip = nodes.some((n) => n.clip || n.clipGroup);
    return {
      group: {
        label: "Group",
        shortcut: `${MOD}G`,
        enabled: nodes.length > 0,
        run: run("group", "Group"),
      },
      ungroup: {
        label: "Ungroup",
        shortcut: `${MOD}Shift+G`,
        enabled: nodes.some((n) => n.type === "group"),
        run: run("ungroup", "Ungroup"),
      },
      clip: {
        label: holdsClip ? "Release clip" : "Make clip",
        shortcut: `${MOD}${ALT}M`,
        enabled: holdsClip || (nodes.length > 0 && nodes.some((n) => n.type !== "group")),
        run: run(holdsClip ? "releaseClip" : "makeClip", holdsClip ? "Release clip" : "Make clip"),
      },
      convert: {
        label: "Convert to path",
        enabled: nodes.some((n) => n.type === "rect" || n.type === "ellipse"),
        run: run("convertToPath", "Convert to path"),
      },
    };
  }, [engine, nodes]);
}

/** Ctrl/Cmd+G, Ctrl/Cmd+Shift+G and Ctrl/Cmd+Alt+M. */
export function useStructureShortcuts() {
  const engine = useEngine();
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (!hasMod(e) || isTyping(e.target)) return;
      const nodes = (JSON.parse(engine.app.selection()) as { nodes: Key[] }).nodes;
      // Letters by key code, so layouts and Alt combinations still match.
      if (e.code === "KeyG" && !e.altKey) {
        e.preventDefault();
        if (nodes.length > 0) engine.apply([{ type: e.shiftKey ? "ungroup" : "group", nodes }]);
      } else if (e.code === "KeyM" && e.altKey && !e.shiftKey) {
        e.preventDefault();
        if (nodes.length > 0) engine.apply([{ type: "toggleClip", nodes }]);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [engine]);
}
