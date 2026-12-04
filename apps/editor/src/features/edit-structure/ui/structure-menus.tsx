import { ChevronDown } from "lucide-react";
import type { ReactNode } from "react";

import { useSelection } from "@/entities/selection";
import { useEngine } from "@/shared/engine";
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

import { clipboardActions, useStructureActions, type StructureAction } from "../model/actions";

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
  return (
    <ContextMenu onOpenChange={(open) => open && onOpen?.()}>
      <ContextMenuTrigger asChild>{children}</ContextMenuTrigger>
      <ContextMenuContent className="w-56" data-testid="selection-menu">
        <ClipboardItems />
        <StructureItems />
      </ContextMenuContent>
    </ContextMenu>
  );
}

/**
 * Group, clip and convert. Mounted only while the menu is open: every layer
 * row has a menu, and the actions read the selected nodes on every edit.
 */
function StructureItems() {
  const groups = useGroups();
  return groups.map((group, i) => (
    <div key={i}>
      <ContextMenuSeparator />
      {group.map((a) => (
        <ActionItem key={a.label} action={a} />
      ))}
    </div>
  ));
}

/**
 * Copy, Paste, Delete. Mounted when the menu opens, so Paste reads the
 * clipboard then (it changes without a React update).
 */
function ClipboardItems() {
  const engine = useEngine();
  const selection = useSelection();
  return clipboardActions(engine, selection.nodes).map((a) => (
    <ActionItem key={a.label} action={a} />
  ));
}

function ActionItem({ action: a }: { action: StructureAction }) {
  return (
    <ContextMenuItem
      disabled={!a.enabled}
      variant={a.label === "Delete" ? "destructive" : "default"}
      onSelect={a.run}
    >
      {a.label}
      {a.shortcut && <ContextMenuShortcut>{a.shortcut}</ContextMenuShortcut>}
    </ContextMenuItem>
  );
}
