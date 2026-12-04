import { useMemo, useState } from "react";

import { useEngine, type ArtboardInfo, type Key } from "@/shared/engine";
import {
  Button,
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  Label,
  RadioGroup,
  RadioGroupItem,
} from "@/shared/ui";

import {
  closeImportDialog,
  savedTarget,
  saveTarget,
  usePendingImport,
  type ImportTarget,
  type PendingImport,
} from "../model/import";
import { ReportList } from "./report-list";

const size = (n: number) => String(Math.round(n * 100) / 100);

function ImportForm({ file }: { file: PendingImport }) {
  const engine = useEngine();
  // Read once: the dialog is modal, nothing changes underneath.
  const { active, animate } = useMemo(() => {
    const artboards = JSON.parse(engine.app.artboards()) as ArtboardInfo[];
    return {
      active: artboards.find((a) => a.active) ?? artboards[0] ?? null,
      animate: engine.app.is_animate(),
    };
  }, [engine]);
  const [choice, setChoice] = useState<ImportTarget>(savedTarget);
  // A new artboard is Design-only; without artboards it is the only target.
  const target: ImportTarget = !active ? "new" : animate ? "artboard" : choice;
  const { info } = file;
  const empty = info.layers <= 1;
  const blocked = target === "new" && animate;

  const run = () => {
    if (active && !animate) saveTarget(target);
    const result = engine.importSvg(
      file.bytes,
      file.name,
      target === "new" ? { target: "new" } : { target: "artboard", artboard: active?.key as Key },
    );
    if (result) closeImportDialog();
  };

  return (
    <form
      className="contents"
      onSubmit={(e) => {
        e.preventDefault();
        run();
      }}
    >
      <DialogHeader>
        <DialogTitle>Import {info.name}</DialogTitle>
        <DialogDescription>
          {size(info.width)} × {size(info.height)} px ·{" "}
          {empty ? "nothing to import" : `${info.layers} ${info.layers === 1 ? "layer" : "layers"}`}
        </DialogDescription>
      </DialogHeader>
      <ReportList items={info.items} />
      <RadioGroup
        value={target}
        onValueChange={(v) => setChoice(v as ImportTarget)}
        aria-label="Import into"
        className="gap-2"
      >
        <div className="flex items-center gap-2">
          <RadioGroupItem value="artboard" id="svg-into-artboard" disabled={!active} />
          <Label htmlFor="svg-into-artboard" className="font-normal">
            {active ? `Into ${active.name}` : "Into an artboard (there is none)"}
          </Label>
        </div>
        <div className="flex items-center gap-2">
          <RadioGroupItem value="new" id="svg-new-artboard" disabled={animate} />
          <Label htmlFor="svg-new-artboard" className="font-normal">
            As a new artboard ({size(info.width)} × {size(info.height)})
          </Label>
        </div>
        {animate && (
          <p className="text-xs text-muted-foreground">
            Switch to Design mode to add artboards.
          </p>
        )}
      </RadioGroup>
      <DialogFooter>
        <DialogClose asChild>
          <Button type="button" variant="ghost">
            Cancel
          </Button>
        </DialogClose>
        <Button type="submit" disabled={empty || blocked}>
          Import
        </Button>
      </DialogFooter>
    </form>
  );
}

/** Shown after a file is chosen with Import SVG…: the report and where to put it. */
export function ImportSvgDialog() {
  const file = usePendingImport();
  return (
    <Dialog open={file !== null} onOpenChange={(open) => !open && closeImportDialog()}>
      <DialogContent className="sm:max-w-md">{file && <ImportForm file={file} />}</DialogContent>
    </Dialog>
  );
}
