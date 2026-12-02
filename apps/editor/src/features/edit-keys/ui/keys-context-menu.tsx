import type { ReactNode } from "react";

import { useEngine } from "@/shared/engine";
import {
  ContextMenu,
  ContextMenuContent,
  ContextMenuItem,
  ContextMenuSeparator,
  ContextMenuShortcut,
  ContextMenuTrigger,
} from "@/shared/ui";

import { copyKeys, deleteKeys, EASES, pasteKeys, setEase } from "../model/keys";

/**
 * The selected keys' menu on the timeline lanes: interpolation, copy,
 * paste, delete. The engine selects the key under the pointer and decides
 * whether it opens.
 */
export function KeysContextMenu({ children }: { children: ReactNode }) {
  const engine = useEngine();
  return (
    <ContextMenu>
      <ContextMenuTrigger asChild>{children}</ContextMenuTrigger>
      <ContextMenuContent className="w-52" data-testid="keys-menu">
        {EASES.map(({ label, ease }) => (
          <ContextMenuItem key={label} onSelect={() => setEase(engine, ease)}>
            {label}
          </ContextMenuItem>
        ))}
        <ContextMenuSeparator />
        <ContextMenuItem onSelect={() => copyKeys(engine)}>
          Copy
          <ContextMenuShortcut>Ctrl+C</ContextMenuShortcut>
        </ContextMenuItem>
        <ContextMenuItem onSelect={() => pasteKeys(engine)}>
          Paste
          <ContextMenuShortcut>Ctrl+V</ContextMenuShortcut>
        </ContextMenuItem>
        <ContextMenuItem variant="destructive" onSelect={() => deleteKeys(engine)}>
          Delete
          <ContextMenuShortcut>Del</ContextMenuShortcut>
        </ContextMenuItem>
      </ContextMenuContent>
    </ContextMenu>
  );
}
