import { useEffect } from "react";

import { useHistory } from "@/entities/project";
import { useSelection } from "@/entities/selection";
import { useEngine, useStatus } from "@/shared/engine";

/** How long a refused edit's message stays. */
const STATUS_MS = 5000;

/** Refused edits, selection size, and whether there are unsaved changes. */
export function StatusBar() {
  const engine = useEngine();
  const status = useStatus();
  const history = useHistory();
  const selection = useSelection();

  useEffect(() => {
    if (status === null) return;
    const timer = setTimeout(() => engine.store.clearStatus(), STATUS_MS);
    return () => clearTimeout(timer);
  }, [engine, status]);

  const count = selection.nodes.length;
  return (
    <footer className="flex h-6 shrink-0 items-center gap-4 border-t px-3 text-[11px] text-muted-foreground">
      <span role="status" className="min-w-0 flex-1 truncate text-amber-400">
        {status}
      </span>
      {count > 0 && <span>{count === 1 ? "1 layer" : `${count} layers`} selected</span>}
      <span>{history.dirty ? "Unsaved changes" : "No changes"}</span>
    </footer>
  );
}
