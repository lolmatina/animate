import { keyStateOf, useAnimate, useToggleKey } from "@/entities/animation";
import { bindField, useNodeEditor } from "@/entities/node";
import type { NodeInfo, NodePatch } from "@/shared/engine";
import { KeyToggle, NumberField, PanelSection } from "@/shared/ui";

const NOT_ANIMATABLE = "Not animatable: switch to Design mode to change it";

/** Position, size, rotation, scale and opacity of a node. */
export function TransformSection({ node }: { node: NodeInfo }) {
  const editor = useNodeEditor(node.key);
  const animate = useAnimate();
  const toggleKey = useToggleKey(node.key);
  const field = <T,>(label: string, patch: (v: T) => NodePatch) =>
    bindField<T>(editor, label, patch);
  // In Animate mode, animatable fields get a key toggle; the others are
  // disabled.
  const keyed = (prop: string, label: string) =>
    animate.on && animate.animation !== null
      ? {
          adornment: (
            <KeyToggle
              state={keyStateOf(node, prop)}
              label={label}
              onToggle={() => toggleKey(prop)}
            />
          ),
        }
      : {};
  const fixed = animate.on ? { disabled: true, disabledReason: NOT_ANIMATABLE } : {};

  return (
    <>
      <PanelSection title="Transform">
        <div className="grid grid-cols-2 gap-1.5">
          <NumberField
            label="X"
            value={node.x}
            {...field("X", (x: number) => ({ x }))}
            {...keyed("x", "X")}
          />
          <NumberField
            label="Y"
            value={node.y}
            {...field("Y", (y: number) => ({ y }))}
            {...keyed("y", "Y")}
          />
          {node.w !== null && node.h !== null && (
            <>
              <NumberField
                label="W"
                title="Width"
                value={node.w}
                min={0}
                {...field("width", (w: number) => ({ w }))}
                {...fixed}
              />
              <NumberField
                label="H"
                title="Height"
                value={node.h}
                min={0}
                {...field("height", (h: number) => ({ h }))}
                {...fixed}
              />
            </>
          )}
          <NumberField
            label="°"
            title="Rotation"
            value={node.rotation}
            precision={1}
            {...field("rotation", (rotation: number) => ({ rotation }))}
            {...keyed("rotation", "rotation")}
          />
          {node.r !== null && (
            <NumberField
              label="R"
              title="Corner radius"
              value={node.r}
              min={0}
              {...field("corner radius", (r: number) => ({ r }))}
              {...fixed}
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
            {...keyed("scaleX", "scale X")}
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
            {...keyed("scaleY", "scale Y")}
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
          {...keyed("opacity", "opacity")}
        />
      </PanelSection>
    </>
  );
}
