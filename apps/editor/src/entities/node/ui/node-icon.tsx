import { Circle, Folder, Scissors, Spline, Square } from "lucide-react";

import type { NodeType } from "@/shared/engine";
import { cn } from "@/shared/lib";

const ICONS = { group: Folder, rect: Square, ellipse: Circle, path: Spline };

/** The icon of a node type; clip shapes show scissors. */
export function NodeIcon({
  type,
  clip,
  className,
}: {
  type: NodeType;
  clip?: boolean;
  className?: string;
}) {
  const Icon = clip ? Scissors : ICONS[type];
  return <Icon className={cn("size-3.5 shrink-0 text-muted-foreground", className)} />;
}
