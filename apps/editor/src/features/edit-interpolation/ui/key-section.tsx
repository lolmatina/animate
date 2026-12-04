import { setSelectedKeys, useKeyInfo } from "@/entities/animation";
import { nodeLabel } from "@/entities/node";
import { useEngine } from "@/shared/engine";
import { ColorField, NumberField, PanelSection } from "@/shared/ui";

/** How the inspector shows a property's values (percent, degrees). */
function unitsOf(path: string | null): { scale?: number; suffix?: string; precision: number } {
  if (path === "opacity" || path === "scaleX" || path === "scaleY") {
    return { scale: 100, suffix: "%", precision: 1 };
  }
  if (path === "rotation") return { suffix: "°", precision: 1 };
  if (path?.endsWith(".offset")) return { scale: 100, suffix: "%", precision: 1 };
  return { precision: 2 };
}

/**
 * Animate mode, with keys selected: where they are (layer and property),
 * their frame and their value, editable. A double-click on a key in the
 * timeline selects it and brings this panel into view.
 */
export function KeySection() {
  const engine = useEngine();
  const info = useKeyInfo();
  if (info.keys === 0) return null;
  const title = info.keys === 1 ? "Key" : `${info.keys} keys`;
  const where = [info.layer && nodeLabel(info.layer), info.prop].filter(Boolean).join(" · ");
  const units = unitsOf(info.path);
  return (
    <PanelSection title={title} className="gap-2">
      <div data-testid="key-panel" className="flex flex-col gap-2">
        {where && <p className="truncate text-muted-foreground">{where}</p>}
        <div className="grid grid-cols-2 gap-1.5">
          {info.frame !== null ? (
            <NumberField
              label="F"
              title="Key frame"
              value={info.frame}
              step={1}
              min={0}
              precision={0}
              onCommit={(frame) => setSelectedKeys(engine, { frame: Math.round(frame) })}
            />
          ) : (
            <p className="col-span-2 text-muted-foreground">The keys are at different frames.</p>
          )}
          {info.kind === "number" && typeof info.value === "number" && (
            <NumberField
              label="V"
              title="Key value"
              value={info.value}
              precision={units.precision}
              {...(units.scale ? { scale: units.scale } : {})}
              {...(units.suffix ? { suffix: units.suffix } : {})}
              onCommit={(value) => setSelectedKeys(engine, { value })}
            />
          )}
        </div>
        {info.kind === "color" && typeof info.value === "string" && (
          <ColorField value={info.value} onCommit={(value) => setSelectedKeys(engine, { value })} />
        )}
        {info.value === null && (
          <p className="text-muted-foreground">The selected keys have different values.</p>
        )}
      </div>
    </PanelSection>
  );
}
