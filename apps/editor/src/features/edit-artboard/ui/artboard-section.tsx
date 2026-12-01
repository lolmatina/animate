import { useArtboardEditor } from "@/entities/artboard";
import type { ArtboardInfo } from "@/shared/engine";
import { Button, ColorField, Input, NumberField, PanelSection } from "@/shared/ui";

/** Name, size, position and background of an artboard. */
export function ArtboardSection({ artboard }: { artboard: ArtboardInfo }) {
  const edit = useArtboardEditor(artboard.key);
  return (
    <>
      <PanelSection title="Artboard">
        <Input
          key={artboard.name}
          aria-label="Artboard name"
          className="h-7 text-xs"
          defaultValue={artboard.name}
          onKeyDown={(e) => {
            if (e.key === "Enter") e.currentTarget.blur();
            if (e.key === "Escape") {
              e.currentTarget.value = artboard.name;
              e.currentTarget.blur();
            }
          }}
          onBlur={(e) => {
            const name = e.currentTarget.value.trim();
            if (name && name !== artboard.name) edit.commit({ name }, "Rename artboard");
            else e.currentTarget.value = artboard.name;
          }}
        />
        <div className="grid grid-cols-2 gap-1.5">
          <NumberField label="X" value={artboard.x} {...edit.field("X", (x) => ({ x }))} />
          <NumberField label="Y" value={artboard.y} {...edit.field("Y", (y) => ({ y }))} />
          <NumberField
            label="W"
            title="Width"
            value={artboard.width}
            min={0}
            {...edit.field("width", (width) => ({ width }))}
          />
          <NumberField
            label="H"
            title="Height"
            value={artboard.height}
            min={0}
            {...edit.field("height", (height) => ({ height }))}
          />
        </div>
      </PanelSection>
      <PanelSection title="Background">
        {artboard.background === null ? (
          <Button
            variant="ghost"
            size="sm"
            className="h-7 self-start text-xs"
            onClick={() => edit.commit({ background: "#FFFFFF" }, "Add background")}
          >
            Transparent — add a color
          </Button>
        ) : (
          <div className="flex items-center gap-1.5">
            <ColorField
              className="flex-1"
              value={artboard.background}
              {...edit.color("background", (background) => ({ background }))}
            />
            <Button
              variant="ghost"
              size="sm"
              className="h-7 text-xs"
              onClick={() => edit.commit({ background: null }, "Remove background")}
            >
              Clear
            </Button>
          </div>
        )}
      </PanelSection>
    </>
  );
}
