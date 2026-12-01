import { ChevronRight, Eye, EyeOff, Frame, Lock, Plus, Trash2, Unlock } from "lucide-react";
import type { MouseEvent } from "react";

import { useArtboards } from "@/entities/artboard";
import { NodeIcon, nodeLabel, useLayers, useNode, useNodeEditor } from "@/entities/node";
import { useSelection } from "@/entities/selection";
import { SelectionContextMenu } from "@/features/edit-structure";
import { useLayerDrag, type DropPosition } from "@/features/reorder-layers";
import { useEngine, type ArtboardInfo, type Key, type Layer } from "@/shared/engine";
import { cn } from "@/shared/lib";
import { Button, PanelSection, ScrollArea } from "@/shared/ui";

const INDENT = 12;

const DROP_LINE: Record<DropPosition, string> = {
  above: "shadow-[inset_0_2px_0_var(--selection)]",
  below: "shadow-[inset_0_-2px_0_var(--selection)]",
  inside: "ring-1 ring-inset ring-selection",
};

/** Row selection: click selects, Shift or Ctrl/Cmd toggles. */
function useSelect() {
  const engine = useEngine();
  const selection = useSelection();
  return {
    selected: new Set(selection.nodes),
    artboard: selection.artboard,
    select: (key: Key, e: MouseEvent) => {
      const toggle = e.shiftKey || e.ctrlKey || e.metaKey;
      const nodes = toggle
        ? selection.nodes.includes(key)
          ? selection.nodes.filter((k) => k !== key)
          : [...selection.nodes, key]
        : [key];
      engine.apply([{ type: "select", nodes }]);
    },
  };
}

function LayerRow({
  layer,
  depth,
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
        style={{ paddingLeft: 4 + depth * INDENT }}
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

function ArtboardTree({ artboard }: { artboard: ArtboardInfo }) {
  const engine = useEngine();
  const tree = useLayers(artboard.key) ?? [];
  const { selected, artboard: selectedArtboard, select } = useSelect();
  const drag = useLayerDrag(artboard.key, tree);

  const rows: { layer: Layer; depth: number }[] = [];
  const walk = (layers: Layer[], depth: number) => {
    // Top-most first.
    for (let i = layers.length - 1; i >= 0; i--) {
      const layer = layers[i]!;
      rows.push({ layer, depth });
      if (layer.expanded) walk(layer.children, depth + 1);
    }
  };
  walk(tree, 1);

  return (
    <div role="group" aria-label={artboard.name}>
      <div
        role="treeitem"
        aria-selected={selectedArtboard === artboard.key}
        className={cn(
          "group/row flex h-7 cursor-default items-center gap-1.5 rounded-sm px-1 font-medium",
          selectedArtboard === artboard.key ? "bg-selection/25" : "hover:bg-accent/60",
        )}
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
      {rows.map(({ layer, depth }) => (
        <LayerRow
          key={layer.key}
          layer={layer}
          depth={depth}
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
          dragProps={drag.rowProps(layer)}
        />
      ))}
    </div>
  );
}

/** Artboards as roots, with their layers top-most first. */
export function LayersPanel() {
  const engine = useEngine();
  const artboards = useArtboards();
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
        <ScrollArea className="-mx-1 min-h-0 flex-1">
          {/* Room for the scrollbar, which overlays the rows. */}
          <div role="tree" className="pr-2">
            {artboards.map((a) => (
              <ArtboardTree key={a.key} artboard={a} />
            ))}
          </div>
        </ScrollArea>
      </PanelSection>
    </aside>
  );
}
