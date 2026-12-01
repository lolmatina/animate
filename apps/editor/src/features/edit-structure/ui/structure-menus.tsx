import { ChevronDown } from "lucide-react";
import type { ReactNode } from "react";

import {
  Button,
  ContextMenu,
  ContextMenuContent,
  ContextMenuItem,
  ContextMenuSeparator,
  ContextMenuShortcut,
  ContextMenuTrigger,
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuShortcut,
  DropdownMenuTrigger,
} from "@/shared/ui";

import { useStructureActions, type StructureAction } from "../model/actions";

function useGroups(): StructureAction[][] {
  const a = useStructureActions();
  return [[a.group, a.ungroup], [a.clip], [a.convert]];
}

/** The toolbar's Object menu. */
export function ObjectMenu() {
  const groups = useGroups();
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button variant="ghost" size="sm" className="gap-1 px-2">
          Object
          <ChevronDown className="size-3.5 text-muted-foreground" />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="start" className="w-60">
        {groups.map((group, i) => (
          <div key={i}>
            {i > 0 && <DropdownMenuSeparator />}
            {group.map((a) => (
              <DropdownMenuItem key={a.label} disabled={!a.enabled} onSelect={a.run}>
                {a.label}
                {a.shortcut && <DropdownMenuShortcut>{a.shortcut}</DropdownMenuShortcut>}
              </DropdownMenuItem>
            ))}
          </div>
        ))}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

/**
 * The context menu of the layers panel and the canvas, on the selection.
 * `onOpen` runs as it opens (the layers panel selects the row under the
 * pointer; on the canvas, the engine has already selected).
 */
export function SelectionContextMenu({
  children,
  onOpen,
}: {
  children: ReactNode;
  onOpen?: () => void;
}) {
  const groups = useGroups();
  return (
    <ContextMenu onOpenChange={(open) => open && onOpen?.()}>
      <ContextMenuTrigger asChild>{children}</ContextMenuTrigger>
      <ContextMenuContent className="w-56">
        {groups.map((group, i) => (
          <div key={i}>
            {i > 0 && <ContextMenuSeparator />}
            {group.map((a) => (
              <ContextMenuItem key={a.label} disabled={!a.enabled} onSelect={a.run}>
                {a.label}
                {a.shortcut && <ContextMenuShortcut>{a.shortcut}</ContextMenuShortcut>}
              </ContextMenuItem>
            ))}
          </div>
        ))}
      </ContextMenuContent>
    </ContextMenu>
  );
}
