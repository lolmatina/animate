import { Hand, Maximize, Minus, MousePointer2, Plus } from "lucide-react";
import type { ReactNode } from "react";

import { useView } from "@/entities/project";
import { UndoRedoButtons } from "@/features/undo-redo";
import { useEngine, type Tool } from "@/shared/engine";
import {
  Button,
  Separator,
  ToggleGroup,
  ToggleGroupItem,
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "@/shared/ui";

const TOOLS: { tool: Tool; label: string; key: string; Icon: typeof Hand }[] = [
  { tool: "select", label: "Select", key: "V", Icon: MousePointer2 },
  { tool: "hand", label: "Hand", key: "H", Icon: Hand },
];

function IconButton({
  label,
  onClick,
  children,
}: {
  label: string;
  onClick: () => void;
  children: ReactNode;
}) {
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <Button variant="ghost" size="icon" aria-label={label} onClick={onClick}>
          {children}
        </Button>
      </TooltipTrigger>
      <TooltipContent>{label}</TooltipContent>
    </Tooltip>
  );
}

export function Toolbar() {
  const engine = useEngine();
  const view = useView();
  return (
    <header className="flex h-11 shrink-0 items-center gap-2 border-b px-2">
      <span className="px-2 text-sm font-semibold tracking-tight">AniMate</span>
      <Separator orientation="vertical" className="h-5!" />
      <ToggleGroup
        type="single"
        size="sm"
        value={view.tool}
        aria-label="Tool"
        onValueChange={(tool) => tool && engine.setTool(tool as Tool)}
      >
        {TOOLS.map(({ tool, label, key, Icon }) => (
          <Tooltip key={tool}>
            <TooltipTrigger asChild>
              <ToggleGroupItem value={tool} aria-label={label}>
                <Icon />
              </ToggleGroupItem>
            </TooltipTrigger>
            <TooltipContent>
              {label} ({key})
            </TooltipContent>
          </Tooltip>
        ))}
      </ToggleGroup>
      <Separator orientation="vertical" className="h-5!" />
      <UndoRedoButtons />
      <div className="ml-auto flex items-center">
        <IconButton label="Zoom out (−)" onClick={() => engine.run((a) => a.zoom_by(0.5))}>
          <Minus />
        </IconButton>
        <Tooltip>
          <TooltipTrigger asChild>
            <Button
              variant="ghost"
              size="sm"
              className="w-14 tabular-nums"
              aria-label="Zoom to 100%"
              onClick={() => engine.run((a) => a.set_zoom(1))}
            >
              {Math.round(view.zoom * 100)}%
            </Button>
          </TooltipTrigger>
          <TooltipContent>Zoom to 100% (Ctrl+1)</TooltipContent>
        </Tooltip>
        <IconButton label="Zoom in (+)" onClick={() => engine.run((a) => a.zoom_by(2))}>
          <Plus />
        </IconButton>
        <IconButton label="Zoom to fit (Ctrl+0)" onClick={() => engine.run((a) => a.zoom_to_fit())}>
          <Maximize />
        </IconButton>
      </div>
    </header>
  );
}
