import { bindField, useNodeEditor } from "@/entities/node";
import type { NodeInfo, NodePatch } from "@/shared/engine";
import { NumberField, PanelSection } from "@/shared/ui";

/** Position, size, rotation, scale and opacity of a node. */
export function TransformSection({ node }: { node: NodeInfo }) {
  const editor = useNodeEditor(node.key);
  const field = <T,>(label: string, patch: (v: T) => NodePatch) =>
    bindField<T>(editor, label, patch);

  return (
    <>
      <PanelSection title="Transform">
        <div className="grid grid-cols-2 gap-1.5">
          <NumberField label="X" value={node.x} {...field("X", (x: number) => ({ x }))} />
          <NumberField label="Y" value={node.y} {...field("Y", (y: number) => ({ y }))} />
          {node.w !== null && node.h !== null && (
            <>
              <NumberField
                label="W"
                title="Width"
                value={node.w}
                min={0}
                {...field("width", (w: number) => ({ w }))}
              />
              <NumberField
                label="H"
                title="Height"
                value={node.h}
                min={0}
                {...field("height", (h: number) => ({ h }))}
              />
            </>
          )}
          <NumberField
            label="°"
            title="Rotation"
            value={node.rotation}
            precision={1}
            {...field("rotation", (rotation: number) => ({ rotation }))}
          />
          {node.r !== null && (
            <NumberField
              label="R"
              title="Corner radius"
              value={node.r}
              min={0}
              {...field("corner radius", (r: number) => ({ r }))}
            />
          )}
          <NumberField
            label="SX"
            title="Scale X"
            value={node.scaleX}
            step={1}
            scale={100}
            precision={1}
            suffix="%"
            {...field("scale X", (scaleX: number) => ({ scaleX }))}
          />
          <NumberField
            label="SY"
            title="Scale Y"
            value={node.scaleY}
            step={1}
            scale={100}
            precision={1}
            suffix="%"
            {...field("scale Y", (scaleY: number) => ({ scaleY }))}
          />
        </div>
      </PanelSection>
      <PanelSection title="Layer">
        <NumberField
          label="O"
          title="Opacity"
          value={node.opacity}
          min={0}
          max={1}
          step={1}
          scale={100}
          precision={0}
          suffix="%"
          {...field("opacity", (opacity: number) => ({ opacity }))}
        />
      </PanelSection>
    </>
  );
}
