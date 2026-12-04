import { ChevronRight, Eye, EyeOff, Frame, Lock, Plus, Trash2, Unlock } from "lucide-react";
import { useEffect, useMemo, useRef, useState, type CSSProperties, type MouseEvent } from "react";

import { useArtboards } from "@/entities/artboard";
import { NodeIcon, nodeLabel, useLayerTrees, useNode, useNodeEditor } from "@/entities/node";
import { useSelection } from "@/entities/selection";
import { SelectionContextMenu } from "@/features/edit-structure";
import { useLayerDrag, type DropPosition } from "@/features/reorder-layers";
import { useEngine, type ArtboardInfo, type Key, type Layer } from "@/shared/engine";
import { cn } from "@/shared/lib";
import { Button, PanelSection, ScrollArea } from "@/shared/ui";

const INDENT = 12;
/** Every row is this tall (`h-7`), so the list can render only what is in view. */
const ROW = 28;
/** Rows rendered above and below the visible ones. */
const OVERSCAN = 12;

const DROP_LINE: Record<DropPosition, string> = {
  above: "shadow-[inset_0_2px_0_var(--selection)]",
  below: "shadow-[inset_0_-2px_0_var(--selection)]",
  inside: "ring-1 ring-inset ring-selection",
};

/** One line of the list: an artboard, or a layer at a depth. */
type Row =
  | { kind: "artboard"; artboard: ArtboardInfo }
  | { kind: "layer"; artboard: Key; layer: Layer; depth: number };

/** Artboards with their layers, top-most first, expanded groups opened. */
function flatten(artboards: ArtboardInfo[], trees: (Layer[] | null)[]) {
  const rows: Row[] = [];
  const groups: { artboard: ArtboardInfo; start: number; end: number }[] = [];
  artboards.forEach((artboard, i) => {
    const start = rows.length;
    rows.push({ kind: "artboard", artboard });
    const walk = (layers: Layer[], depth: number) => {
      for (let j = layers.length - 1; j >= 0; j--) {
        const layer = layers[j]!;
        rows.push({ kind: "layer", artboard: artboard.key, layer, depth });
        if (layer.expanded) walk(layer.children, depth + 1);
      }
    };
    walk(trees[i] ?? [], 1);
    groups.push({ artboard, start, end: rows.length });
  });
  return { rows, groups };
}

function LayerRow({
  layer,
  depth,
  style,
  expanded,
  onToggle,
  selected,
  drop,
  onSelect,
  onContextMenu,
  dragProps,
}: {
  layer: Layer;
  depth: number;
  style: CSSProperties;
  expanded: boolean;
  onToggle: () => void;
  selected: boolean;
  drop: DropPosition | null;
  onSelect: (e: MouseEvent) => void;
  /** The context menu opens on this row. */
  onContextMenu: () => void;
  dragProps: ReturnType<ReturnType<typeof useLayerDrag>["rowProps"]>;
}) {
  // Name, visibility and lock change without a structure change.
  const node = useNode(layer.key);
  const edit = useNodeEditor(layer.key);
  if (!node) return null;
  const isGroup = layer.children.length > 0 || node.type === "group";
  return (
    <SelectionContextMenu onOpen={onContextMenu}>
      <div
        role="treeitem"
        aria-selected={selected}
        aria-expanded={isGroup ? expanded : undefined}
        data-key={layer.key}
        className={cn(
          "group/row flex h-7 cursor-default items-center gap-1 rounded-sm pr-1",
          selected ? "bg-selection/25" : "hover:bg-accent/60",
          node.hidden && "text-muted-foreground",
          drop && DROP_LINE[drop],
        )}
        style={{ ...style, paddingLeft: 4 + depth * INDENT }}
        onClick={onSelect}
        {...dragProps}
      >
        <button
          type="button"
          aria-label={expanded ? "Collapse" : "Expand"}
          className={cn("grid size-4 place-items-center", !isGroup && "invisible")}
          onClick={(e) => {
            e.stopPropagation();
            onToggle();
          }}
        >
          <ChevronRight className={cn("size-3 transition-transform", expanded && "rotate-90")} />
        </button>
        <NodeIcon type={node.type} clip={node.clip} />
        <span className="min-w-0 flex-1 truncate">{nodeLabel(node)}</span>
        <button
          type="button"
          aria-label={node.hidden ? "Show" : "Hide"}
          className={cn(
            "grid size-5 place-items-center rounded-sm hover:bg-accent",
            !node.hidden && "invisible group-hover/row:visible",
          )}
          onClick={(e) => {
            e.stopPropagation();
            edit.commit({ hidden: !node.hidden }, node.hidden ? "Show" : "Hide");
          }}
        >
          {node.hidden ? <EyeOff className="size-3.5" /> : <Eye className="size-3.5" />}
        </button>
        <button
          type="button"
          aria-label={node.locked ? "Unlock" : "Lock"}
          className={cn(
            "grid size-5 place-items-center rounded-sm hover:bg-accent",
            !node.locked && "invisible group-hover/row:visible",
          )}
          onClick={(e) => {
            e.stopPropagation();
            edit.commit({ locked: !node.locked }, node.locked ? "Unlock" : "Lock");
          }}
        >
          {node.locked ? <Lock className="size-3.5" /> : <Unlock className="size-3.5" />}
        </button>
      </div>
    </SelectionContextMenu>
  );
}

function ArtboardRow({
  artboard,
  style,
  selected,
}: {
  artboard: ArtboardInfo;
  style: CSSProperties;
  selected: boolean;
}) {
  const engine = useEngine();
  return (
    <div
      role="treeitem"
      aria-selected={selected}
      className={cn(
        "group/row flex h-7 cursor-default items-center gap-1.5 rounded-sm px-1 font-medium",
        selected ? "bg-selection/25" : "hover:bg-accent/60",
      )}
      style={style}
      onClick={() => engine.apply([{ type: "select", artboard: artboard.key }])}
    >
      <Frame className="size-3.5 shrink-0 text-muted-foreground" />
      <span className="min-w-0 flex-1 truncate">{artboard.name}</span>
      <button
        type="button"
        aria-label="Delete artboard"
        className="invisible grid size-5 place-items-center rounded-sm group-hover/row:visible hover:bg-accent"
        onClick={(e) => {
          e.stopPropagation();
          engine.apply([{ type: "deleteArtboard", artboard: artboard.key }]);
        }}
      >
        <Trash2 className="size-3.5" />
      </button>
    </div>
  );
}

/** The scroll position and height of the list's viewport, in px. */
function useViewport() {
  const ref = useRef<HTMLDivElement>(null);
  const [view, setView] = useState({ top: 0, height: 800 });
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    const read = () => setView({ top: el.scrollTop, height: el.clientHeight });
    read();
    const observer = new ResizeObserver(read);
    observer.observe(el);
    return () => observer.disconnect();
  }, []);
  const onScroll = () => {
    const el = ref.current;
    if (el) setView({ top: el.scrollTop, height: el.clientHeight });
  };
  return { ref, view, onScroll };
}

/**
 * Artboards as roots, with their layers top-most first. Only the rows in
 * view are rendered, so a tree of thousands of layers stays fast.
 */
export function LayersPanel() {
  const engine = useEngine();
  const artboards = useArtboards();
  const keys = useMemo(() => artboards.map((a) => a.key), [artboards]);
  const trees = useLayerTrees(keys);
  const selection = useSelection();
  const selected = useMemo(() => new Set(selection.nodes), [selection.nodes]);
  const treeMap = useMemo(
    () => new Map(keys.map((k, i) => [k, trees[i] ?? []] as const)),
    [keys, trees],
  );
  const drag = useLayerDrag(treeMap);
  const { rows, groups } = useMemo(() => flatten(artboards, trees), [artboards, trees]);
  const { ref, view, onScroll } = useViewport();

  const first = Math.max(0, Math.floor(view.top / ROW) - OVERSCAN);
  const last = Math.min(rows.length, Math.ceil((view.top + view.height) / ROW) + OVERSCAN);

  /** Click selects, Shift or Ctrl/Cmd toggles. */
  const select = (key: Key, e: MouseEvent) => {
    const toggle = e.shiftKey || e.ctrlKey || e.metaKey;
    const nodes = toggle
      ? selection.nodes.includes(key)
        ? selection.nodes.filter((k) => k !== key)
        : [...selection.nodes, key]
      : [key];
    engine.apply([{ type: "select", nodes }]);
  };

  const renderRow = (i: number, groupStart: number) => {
    const row = rows[i]!;
    const style: CSSProperties = {
      position: "absolute",
      top: (i - groupStart) * ROW,
      left: 0,
      right: 0,
    };
    if (row.kind === "artboard") {
      return (
        <ArtboardRow
          key={row.artboard.key}
          artboard={row.artboard}
          style={style}
          selected={selection.artboard === row.artboard.key}
        />
      );
    }
    const { layer } = row;
    return (
      <LayerRow
        key={layer.key}
        layer={layer}
        depth={row.depth}
        style={style}
        expanded={layer.expanded}
        // Editor state saved with the project, not an undo step.
        onToggle={() => engine.run((app) => app.set_expanded(layer.key, !layer.expanded))}
        selected={selected.has(layer.key)}
        drop={drag.target?.key === layer.key ? drag.target.position : null}
        onSelect={(e) => select(layer.key, e)}
        onContextMenu={() => {
          // Right-click on an unselected row acts on that row alone.
          if (!selected.has(layer.key)) engine.apply([{ type: "select", nodes: [layer.key] }]);
        }}
        dragProps={drag.rowProps(row.artboard, layer)}
      />
    );
  };

  return (
    <aside className="flex min-h-0 flex-1 flex-col" aria-label="Layers">
      <PanelSection
        title="Layers"
        className="min-h-0 flex-1 border-b-0"
        actions={
          <Button
            variant="ghost"
            size="icon"
            className="size-6"
            aria-label="Add artboard"
            onClick={() => engine.apply([{ type: "addArtboard" }])}
          >
            <Plus />
          </Button>
        }
      >
        <ScrollArea className="-mx-1 min-h-0 flex-1" viewportRef={ref} onViewportScroll={onScroll}>
          <div role="tree" className="relative" style={{ height: rows.length * ROW }}>
            {groups.map((g) => {
              const from = Math.max(first, g.start);
              const to = Math.min(last, g.end);
              return (
                // Room for the scrollbar, which overlays the rows (`right-2`).
                <div
                  key={g.artboard.key}
                  role="group"
                  aria-label={g.artboard.name}
                  className="absolute right-2 left-0"
                  style={{ top: g.start * ROW, height: (g.end - g.start) * ROW }}
                >
                  {Array.from({ length: Math.max(0, to - from) }, (_, j) =>
                    renderRow(from + j, g.start),
                  )}
                </div>
              );
            })}
          </div>
        </ScrollArea>
      </PanelSection>
    </aside>
  );
}
