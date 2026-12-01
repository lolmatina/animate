import { Redo2, Undo2 } from "lucide-react";

import { useHistory } from "@/entities/project";
import { useEngine } from "@/shared/engine";
import { Button, Tooltip, TooltipContent, TooltipTrigger } from "@/shared/ui";

const MOD = /Mac|iPhone|iPad/.test(navigator.platform) ? "⌘" : "Ctrl+";

export function UndoRedoButtons() {
  const engine = useEngine();
  const history = useHistory();
  return (
    <div className="flex items-center">
      <Tooltip>
        <TooltipTrigger asChild>
          <Button
            variant="ghost"
            size="icon"
            aria-label="Undo"
            disabled={!history.canUndo}
            onClick={() => engine.run((app) => app.undo())}
          >
            <Undo2 />
          </Button>
        </TooltipTrigger>
        <TooltipContent>
          Undo {history.undoLabel ?? ""} ({MOD}Z)
        </TooltipContent>
      </Tooltip>
      <Tooltip>
        <TooltipTrigger asChild>
          <Button
            variant="ghost"
            size="icon"
            aria-label="Redo"
            disabled={!history.canRedo}
            onClick={() => engine.run((app) => app.redo())}
          >
            <Redo2 />
          </Button>
        </TooltipTrigger>
        <TooltipContent>
          Redo {history.redoLabel ?? ""} ({MOD}Shift+Z)
        </TooltipContent>
      </Tooltip>
    </div>
  );
}
