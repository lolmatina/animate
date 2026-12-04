import { useState } from "react";

import { useEngine, useTopic } from "@/shared/engine";
import {
  Button,
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/shared/ui";

import { ReportList } from "./report-list";

/**
 * "Details" in the status bar after an import (while `shown`): opens its
 * report. The dialog stays open when the status message times out.
 */
export function ImportReportButton({ shown }: { shown: boolean }) {
  const engine = useEngine();
  useTopic("import");
  const info = engine.store.lastImport;
  const [open, setOpen] = useState(false);
  if (!info) return null;
  return (
    <>
      {shown && (
        <Button
          variant="link"
          size="sm"
          className="h-auto shrink-0 p-0 text-[11px]"
          onClick={() => setOpen(true)}
        >
          Details
        </Button>
      )}
      <Dialog open={open} onOpenChange={setOpen}>
        <DialogContent className="sm:max-w-md">
          <DialogHeader>
            <DialogTitle>Imported {info.name}</DialogTitle>
            <DialogDescription>
              {info.layers} {info.layers === 1 ? "layer" : "layers"}. Undo removes the whole import.
            </DialogDescription>
          </DialogHeader>
          <ReportList items={info.items} />
          <DialogFooter>
            <DialogClose asChild>
              <Button>Close</Button>
            </DialogClose>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </>
  );
}
