import { Circle, Hand, Maximize, Minus, MousePointer2, PenTool, Plus, Square } from "lucide-react";
import type { ReactNode } from "react";

import { useAnimate } from "@/entities/animation";
import { useView } from "@/entities/project";
import { ObjectMenu } from "@/features/edit-structure";
import { ProjectNameField } from "@/features/manage-projects";
import { ModeSwitch } from "@/features/switch-mode";
import { UndoRedoButtons } from "@/features/undo-redo";
import { ViewMenu } from "@/features/view-options";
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

import { FileMenu } from "./file-menu";

const TOOLS: { tool: Tool; label: string; key: string; Icon: typeof Hand }[] = [
  { tool: "select", label: "Select", key: "V", Icon: MousePointer2 },
  { tool: "hand", label: "Hand", key: "H", Icon: Hand },
  { tool: "rect", label: "Rectangle", key: "R", Icon: Square },
  { tool: "ellipse", label: "Ellipse", key: "O", Icon: Circle },
  { tool: "pen", label: "Pen", key: "P", Icon: PenTool },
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

/** The open project, as the toolbar shows it. */
export interface ToolbarProject {
  id: string;
  name: string;
}

export function Toolbar({ project }: { project: ToolbarProject }) {
  const engine = useEngine();
  const view = useView();
  const animate = useAnimate();
  return (
    <header className="relative flex h-11 shrink-0 items-center gap-2 border-b px-2">
      <FileMenu projectId={project.id} projectName={project.name} />
      <ObjectMenu />
      <ViewMenu />
      <Separator orientation="vertical" className="h-5!" />
      <ToggleGroup
        type="single"
        size="sm"
        value={view.tool}
        aria-label="Tool"
        onValueChange={(tool) => tool && engine.setTool(tool as Tool)}
      >
        {TOOLS.map(({ tool, label, key, Icon }) => {
          // Drawing adds layers, which Animate mode does not allow.
          const drawing = tool !== "select" && tool !== "hand";
          return (
            <Tooltip key={tool}>
              <TooltipTrigger asChild>
                <ToggleGroupItem
                  value={tool}
                  aria-label={label}
                  disabled={drawing && animate.on}
                >
                  <Icon />
                </ToggleGroupItem>
              </TooltipTrigger>
              <TooltipContent>
                {label} ({key})
              </TooltipContent>
            </Tooltip>
          );
        })}
      </ToggleGroup>
      <Separator orientation="vertical" className="h-5!" />
      <UndoRedoButtons />
      <div className="absolute left-1/2 -translate-x-1/2">
        <ProjectNameField id={project.id} name={project.name} />
      </div>
      <div className="ml-auto flex items-center">
        <ModeSwitch />
        <Separator orientation="vertical" className="mx-2 h-5!" />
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
