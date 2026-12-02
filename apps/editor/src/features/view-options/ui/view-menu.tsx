import { ChevronDown } from "lucide-react";

import {
  Button,
  DropdownMenu,
  DropdownMenuCheckboxItem,
  DropdownMenuContent,
  DropdownMenuSeparator,
  DropdownMenuShortcut,
  DropdownMenuTrigger,
} from "@/shared/ui";

import { setViewOptions, useViewOptions } from "../model/options";

/** Snapping switches and rulers. */
export function ViewMenu() {
  const options = useViewOptions();
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button variant="ghost" size="sm" className="gap-1 px-2">
          View
          <ChevronDown className="size-3.5 text-muted-foreground" />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="start" className="w-56">
        <DropdownMenuCheckboxItem
          checked={options.snapPixels}
          onCheckedChange={(v) => setViewOptions({ snapPixels: v })}
        >
          Snap to pixels
        </DropdownMenuCheckboxItem>
        <DropdownMenuCheckboxItem
          checked={options.snapObjects}
          onCheckedChange={(v) => setViewOptions({ snapObjects: v })}
        >
          Snap to objects
        </DropdownMenuCheckboxItem>
        <DropdownMenuSeparator />
        <DropdownMenuCheckboxItem
          checked={options.rulers}
          onCheckedChange={(v) => setViewOptions({ rulers: v })}
        >
          Rulers
          <DropdownMenuShortcut>Shift+R</DropdownMenuShortcut>
        </DropdownMenuCheckboxItem>
        <DropdownMenuCheckboxItem
          checked={options.preview}
          onCheckedChange={(v) => setViewOptions({ preview: v })}
        >
          Canvas2D preview
        </DropdownMenuCheckboxItem>
        <DropdownMenuCheckboxItem
          checked={options.curves}
          onCheckedChange={(v) => setViewOptions({ curves: v })}
        >
          Curves panel
        </DropdownMenuCheckboxItem>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
