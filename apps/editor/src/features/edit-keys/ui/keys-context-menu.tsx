import type { ReactNode } from "react";

import { setSelectedEase, useKeyEase, usePresetMenu } from "@/entities/animation";
import { useEngine, type EasePreset } from "@/shared/engine";
import {
  ContextMenu,
  ContextMenuCheckboxItem,
  ContextMenuContent,
  ContextMenuItem,
  ContextMenuSeparator,
  ContextMenuShortcut,
  ContextMenuSub,
  ContextMenuSubContent,
  ContextMenuSubTrigger,
  ContextMenuTrigger,
} from "@/shared/ui";

import { copyKeys, deleteKeys, pasteKeys } from "../model/keys";

/**
 * The selected keys' menu on the timeline lanes and the curve editor:
 * interpolation presets, copy, paste, delete. The engine selects the key
 * under the pointer and decides whether it opens.
 */
export function KeysContextMenu({ children }: { children: ReactNode }) {
  const engine = useEngine();
  const menu = usePresetMenu();
  const current = useKeyEase().preset;
  const item = (p: EasePreset, label = p.label) => (
    <ContextMenuCheckboxItem
      key={p.name}
      checked={current === p.name}
      onSelect={() => setSelectedEase(engine, p.ease)}
    >
      {label}
    </ContextMenuCheckboxItem>
  );
  return (
    <ContextMenu>
      <ContextMenuTrigger asChild>{children}</ContextMenuTrigger>
      <ContextMenuContent className="w-52" data-testid="keys-menu">
        {menu.groups.map((group, i) => (
          <div key={i} role="group">
            {i > 0 && <ContextMenuSeparator />}
            {group.map((p) => item(p))}
          </div>
        ))}
        <ContextMenuSub>
          <ContextMenuSubTrigger inset>More</ContextMenuSubTrigger>
          <ContextMenuSubContent className="w-40" data-testid="ease-more">
            {menu.families.map(({ family, presets }) => (
              <ContextMenuSub key={family}>
                <ContextMenuSubTrigger inset>{family}</ContextMenuSubTrigger>
                <ContextMenuSubContent className="w-36">
                  {presets.map((p) => item(p, `${family} ${p.label.toLowerCase()}`))}
                </ContextMenuSubContent>
              </ContextMenuSub>
            ))}
          </ContextMenuSubContent>
        </ContextMenuSub>
        <ContextMenuSeparator />
        <ContextMenuItem inset onSelect={() => copyKeys(engine)}>
          Copy
          <ContextMenuShortcut>Ctrl+C</ContextMenuShortcut>
        </ContextMenuItem>
        <ContextMenuItem inset onSelect={() => pasteKeys(engine)}>
          Paste
          <ContextMenuShortcut>Ctrl+V</ContextMenuShortcut>
        </ContextMenuItem>
        <ContextMenuItem inset variant="destructive" onSelect={() => deleteKeys(engine)}>
          Delete
          <ContextMenuShortcut>Del</ContextMenuShortcut>
        </ContextMenuItem>
      </ContextMenuContent>
    </ContextMenu>
  );
}
