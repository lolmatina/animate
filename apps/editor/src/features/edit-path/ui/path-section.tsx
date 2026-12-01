import { useNodeEditor } from "@/entities/node";
import { usePathSelection } from "@/entities/selection";
import { useEngine, type FillRule, type HandleMode, type NodeInfo } from "@/shared/engine";
import { NumberField, PanelSection, ToggleGroup, ToggleGroupItem } from "@/shared/ui";

const MODES: { mode: HandleMode; label: string; title: string }[] = [
  { mode: "corner", label: "Corner", title: "Corner: no handles" },
  { mode: "mirrored", label: "Mirror", title: "Mirrored: opposite, same length" },
  { mode: "asymmetric", label: "Asym", title: "Asymmetric: opposite, own lengths" },
  { mode: "detached", label: "Free", title: "Detached: independent handles" },
];

/** A path's fill rule, and in path edit mode its selected points. */
export function PathSection({ node }: { node: NodeInfo }) {
  const engine = useEngine();
  const editor = useNodeEditor(node.key);
  const path = usePathSelection(node.key);
  const vertices = path?.editing ? path.vertices : [];
  const [single] = vertices.length === 1 ? vertices : [];
  const modes = new Set(vertices.map((v) => v.mode));
  const [mode] = modes.size === 1 ? [...modes] : [];

  const setVertex = (patch: { x?: number; y?: number }) =>
    single
      ? [
          {
            type: "setVertex" as const,
            node: node.key,
            contour: single.contour,
            index: single.index,
            x: patch.x ?? single.x,
            y: patch.y ?? single.y,
          },
        ]
      : [];
  const vertexField = (label: string, axis: "x" | "y") => ({
    onCommit: (v: number) => engine.apply(setVertex({ [axis]: v }), `Move point`),
    onScrubStart: () => engine.beginGesture(`Change point ${label}`),
    onScrub: (v: number) => engine.updateGesture(setVertex({ [axis]: v })),
    onScrubEnd: (commit: boolean) => engine.endGesture(commit),
  });

  return (
    <>
      <PanelSection title="Path">
        <ToggleGroup
          type="single"
          size="sm"
          variant="outline"
          aria-label="Fill rule"
          value={node.fillRule ?? "nonzero"}
          onValueChange={(rule) =>
            rule && editor.commit({ fillRule: rule as FillRule }, "Change fill rule")
          }
        >
          <ToggleGroupItem value="nonzero" className="flex-1 text-xs" title="Nonzero winding">
            Nonzero
          </ToggleGroupItem>
          <ToggleGroupItem value="evenodd" className="flex-1 text-xs" title="Even-odd: overlaps make holes">
            Even-odd
          </ToggleGroupItem>
        </ToggleGroup>
        {path && !path.editing && (
          <p className="text-muted-foreground">Double-click or press Enter to edit points.</p>
        )}
      </PanelSection>
      {path?.editing && (
        <PanelSection title={vertices.length > 1 ? `${vertices.length} points` : "Point"}>
          {vertices.length === 0 ? (
            <p className="text-muted-foreground">Select points to edit them.</p>
          ) : (
            <>
              <ToggleGroup
                type="single"
                size="sm"
                variant="outline"
                aria-label="Point type"
                value={mode ?? ""}
                onValueChange={(m) =>
                  m &&
                  engine.apply(
                    [
                      {
                        type: "setVertexMode",
                        node: node.key,
                        vertices: vertices.map((v) => [v.contour, v.index]),
                        mode: m as HandleMode,
                      },
                    ],
                    "Change point",
                  )
                }
              >
                {MODES.map((m) => (
                  <ToggleGroupItem
                    key={m.mode}
                    value={m.mode}
                    title={m.title}
                    aria-label={m.title}
                    className="flex-1 px-1 text-xs"
                  >
                    {m.label}
                  </ToggleGroupItem>
                ))}
              </ToggleGroup>
              {single && (
                <div className="grid grid-cols-2 gap-1.5">
                  <NumberField label="X" title="Point X (path space)" value={single.x} {...vertexField("X", "x")} />
                  <NumberField label="Y" title="Point Y (path space)" value={single.y} {...vertexField("Y", "y")} />
                </div>
              )}
            </>
          )}
        </PanelSection>
      )}
    </>
  );
}
