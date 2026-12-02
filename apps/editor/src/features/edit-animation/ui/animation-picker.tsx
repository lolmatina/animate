import { Check, ChevronDown, Plus } from "lucide-react";
import { useState } from "react";

import { useAnimate, useAnimations } from "@/entities/animation";
import { useEngine, type AnimationInfo, type Key } from "@/shared/engine";
import {
  Button,
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
  Input,
} from "@/shared/ui";

function RenameDialog({
  animation,
  onClose,
}: {
  animation: AnimationInfo;
  onClose: () => void;
}) {
  const engine = useEngine();
  const [name, setName] = useState(animation.name);
  const save = () => {
    const trimmed = name.trim();
    if (trimmed && trimmed !== animation.name) {
      engine.apply(
        [{ type: "setAnimation", animation: animation.key, patch: { name: trimmed } }],
        "Rename animation",
      );
    }
    onClose();
  };
  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent className="sm:max-w-sm">
        <DialogHeader>
          <DialogTitle>Rename animation</DialogTitle>
        </DialogHeader>
        <Input
          autoFocus
          aria-label="Animation name"
          value={name}
          onChange={(e) => setName(e.currentTarget.value)}
          onKeyDown={(e) => e.key === "Enter" && save()}
        />
        <DialogFooter>
          <Button variant="ghost" onClick={onClose}>
            Cancel
          </Button>
          <Button onClick={save}>Rename</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

/** The active artboard's animations: choose, add, rename, delete. */
export function AnimationPicker() {
  const engine = useEngine();
  const animate = useAnimate();
  const list = useAnimations(animate.artboard);
  const [renaming, setRenaming] = useState<AnimationInfo | null>(null);
  const current = list.find((a) => a.key === animate.animation) ?? null;
  const add = (artboard: Key) => engine.apply([{ type: "addAnimation", artboard }]);

  if (!animate.artboard) return null;
  if (!current) {
    return (
      <Button variant="secondary" size="sm" className="h-7" onClick={() => add(animate.artboard!)}>
        <Plus /> New animation
      </Button>
    );
  }
  return (
    <>
      <DropdownMenu>
        <DropdownMenuTrigger asChild>
          <Button
            variant="ghost"
            size="sm"
            className="h-7 max-w-48 gap-1 px-2"
            aria-label="Animation"
            data-testid="animation-picker"
          >
            <span className="truncate">{current.name}</span>
            <ChevronDown className="size-3.5 shrink-0 text-muted-foreground" />
          </Button>
        </DropdownMenuTrigger>
        <DropdownMenuContent align="start" className="w-56">
          {list.map((a) => (
            <DropdownMenuItem
              key={a.key}
              onSelect={() => engine.run((app) => app.choose_animation(a.key))}
            >
              <Check className={a.key === current.key ? "" : "invisible"} />
              <span className="truncate">{a.name}</span>
            </DropdownMenuItem>
          ))}
          <DropdownMenuSeparator />
          <DropdownMenuItem onSelect={() => add(animate.artboard!)}>
            <Plus /> New animation
          </DropdownMenuItem>
          <DropdownMenuItem onSelect={() => setRenaming(current)}>Rename…</DropdownMenuItem>
          <DropdownMenuItem
            variant="destructive"
            onSelect={() =>
              engine.apply([{ type: "deleteAnimation", animation: current.key }])
            }
          >
            Delete animation
          </DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenu>
      {renaming && <RenameDialog animation={renaming} onClose={() => setRenaming(null)} />}
    </>
  );
}
