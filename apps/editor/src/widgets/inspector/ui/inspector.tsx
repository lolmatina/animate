import { useAnimate } from "@/entities/animation";
import { useArtboard } from "@/entities/artboard";
import { NodeIcon, typeName, useNode, useNodeEditor } from "@/entities/node";
import { useSelection } from "@/entities/selection";
import { ArtboardSection } from "@/features/edit-artboard";
import { InterpolationSection, KeySection } from "@/features/edit-interpolation";
import { PathSection } from "@/features/edit-path";
import { PaintsSection } from "@/features/edit-paint";
import { TransformSection } from "@/features/edit-transform";
import type { Key } from "@/shared/engine";
import { Input, ScrollArea } from "@/shared/ui";

function NodeInspector({ nodeKey }: { nodeKey: Key }) {
  const node = useNode(nodeKey);
  const edit = useNodeEditor(nodeKey);
  if (!node) return null;
  const shown = node.name ?? "";
  return (
    <>
      <div className="flex items-center gap-2 border-b px-3 py-2.5">
        <NodeIcon type={node.type} clip={node.clip} />
        <Input
          key={`${node.key}:${shown}`}
          aria-label="Layer name"
          className="h-7 text-xs"
          placeholder={`${typeName(node.type)} ${node.id}`}
          defaultValue={shown}
          onKeyDown={(e) => {
            if (e.key === "Enter") e.currentTarget.blur();
            if (e.key === "Escape") {
              e.currentTarget.value = shown;
              e.currentTarget.blur();
            }
          }}
          onBlur={(e) => {
            const name = e.currentTarget.value.trim();
            if (name !== shown) edit.commit({ name: name || null }, "Rename");
          }}
        />
      </div>
      <TransformSection node={node} />
      {node.type === "path" && <PathSection node={node} />}
      {node.type !== "group" && (
        <>
          <PaintsSection node={node} list="fills" />
          <PaintsSection node={node} list="strokes" />
        </>
      )}
    </>
  );
}

function ArtboardInspector({ artboardKey }: { artboardKey: Key }) {
  const artboard = useArtboard(artboardKey);
  return artboard ? <ArtboardSection artboard={artboard} /> : null;
}

/** The selected node's or artboard's properties. */
export function Inspector() {
  const selection = useSelection();
  const animate = useAnimate();
  const [first] = selection.nodes;
  let body;
  if (selection.nodes.length === 1 && first) {
    body = <NodeInspector key={first} nodeKey={first} />;
  } else if (selection.nodes.length > 1) {
    body = <p className="p-3 text-muted-foreground">{selection.nodes.length} layers selected</p>;
  } else if (selection.artboard) {
    body = <ArtboardInspector artboardKey={selection.artboard} />;
  } else {
    body = <p className="p-3 text-muted-foreground">Select a layer or an artboard.</p>;
  }
  return (
    <aside className="flex min-h-0 flex-1 flex-col" aria-label="Inspector" data-testid="inspector">
      <ScrollArea className="min-h-0 flex-1">
        {/* The selected keys' ease comes first (Rive's place for it). */}
        {animate.on && <KeySection />}
        {animate.on && <InterpolationSection />}
        {body}
      </ScrollArea>
    </aside>
  );
}
