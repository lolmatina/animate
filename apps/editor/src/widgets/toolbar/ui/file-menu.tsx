import { ChevronDown } from "lucide-react";
import { useNavigate } from "react-router";

import { useExportRuntime } from "@/features/export-runtime";
import { chooseSvgFile } from "@/features/import-svg";
import { useOpenProjectFile, useSaveProjectFile } from "@/features/open-save-project";
import { useEngine } from "@/shared/engine";
import {
  Button,
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuShortcut,
  DropdownMenuTrigger,
} from "@/shared/ui";

const MOD = /Mac|iPhone|iPad/.test(navigator.platform) ? "⌘" : "Ctrl+";

/** The app menu: projects, open, import, save, export. */
export function FileMenu({ projectId, projectName }: { projectId: string; projectName: string }) {
  const engine = useEngine();
  const navigate = useNavigate();
  const open = useOpenProjectFile();
  const save = useSaveProjectFile(projectId, projectName);
  const exportRuntime = useExportRuntime(projectName);
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button variant="ghost" size="sm" className="gap-1 px-2 font-semibold tracking-tight">
          AniMate
          <ChevronDown className="size-3.5 text-muted-foreground" />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="start" className="w-72">
        <DropdownMenuItem onSelect={() => void navigate("/projects")}>All projects</DropdownMenuItem>
        <DropdownMenuItem onSelect={() => void navigate("/projects/new")}>
          New project
        </DropdownMenuItem>
        <DropdownMenuSeparator />
        <DropdownMenuItem
          onSelect={() =>
            void open().then((error) => error && engine.store.setStatus(error, true))
          }
        >
          Open file…
          <DropdownMenuShortcut>{MOD}O</DropdownMenuShortcut>
        </DropdownMenuItem>
        <DropdownMenuItem onSelect={() => void chooseSvgFile(engine)}>
          Import SVG…
          <DropdownMenuShortcut>{MOD}Shift+K</DropdownMenuShortcut>
        </DropdownMenuItem>
        <DropdownMenuItem onSelect={() => void save()}>
          Save to file
          <DropdownMenuShortcut>{MOD}S</DropdownMenuShortcut>
        </DropdownMenuItem>
        <DropdownMenuItem onSelect={() => void save(true)}>
          Save as…
          <DropdownMenuShortcut>{MOD}Shift+S</DropdownMenuShortcut>
        </DropdownMenuItem>
        <DropdownMenuSeparator />
        <DropdownMenuItem onSelect={() => void exportRuntime()}>
          Export runtime file (.anim)…
          <DropdownMenuShortcut>{MOD}E</DropdownMenuShortcut>
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
