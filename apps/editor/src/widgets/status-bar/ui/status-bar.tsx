import { useEffect } from "react";

import { useSelection } from "@/entities/selection";
import { useAutosaveState, type AutosaveState } from "@/features/autosave";
import { ImportReportButton } from "@/features/import-svg";
import { useEngine, useStatus } from "@/shared/engine";
import { cn } from "@/shared/lib";

/** How long a status message stays. */
const STATUS_MS = 5000;

function autosaveText(s: AutosaveState): string {
  switch (s.state) {
    case "saved":
      return "Saved in this browser";
    case "pending":
    case "saving":
      return "Saving…";
    case "error":
      return `Not saved: ${s.message}`;
  }
}

/** Messages, selection size, and whether the project is saved. */
export function StatusBar() {
  const engine = useEngine();
  const status = useStatus();
  const autosave = useAutosaveState();
  const selection = useSelection();

  useEffect(() => {
    if (status === null) return;
    const timer = setTimeout(() => engine.store.clearStatus(), STATUS_MS);
    return () => clearTimeout(timer);
  }, [engine, status]);

  const count = selection.nodes.length;
  return (
    <footer className="flex h-6 shrink-0 items-center gap-4 border-t px-3 text-[11px] text-muted-foreground">
      <span
        role="status"
        className={cn("min-w-0 truncate", status?.error ? "text-amber-400" : "text-foreground")}
      >
        {status?.text}
      </span>
      <ImportReportButton shown={status?.details === "import"} />
      <span className="flex-1" />
      {count > 0 && <span>{count === 1 ? "1 layer" : `${count} layers`} selected</span>}
      <span
        data-testid="autosave"
        data-state={autosave.state}
        className={cn(autosave.state === "error" && "text-destructive")}
      >
        {autosaveText(autosave)}
      </span>
    </footer>
  );
}
