// Group, ungroup, clips and convert to path, on the selected layers.
import { useEffect, useMemo } from "react";

import { useSelection } from "@/entities/selection";
import { useEngine, useTopic, type Command, type Key, type NodeInfo } from "@/shared/engine";
import { hasMod, isTyping } from "@/shared/lib";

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
