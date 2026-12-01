import type { ReactNode } from "react";

import { cn } from "@/shared/lib";

/** A titled block of a side panel, with optional header actions. */
export function PanelSection({
  title,
  actions,
  className,
  children,
}: {
  title: string;
  actions?: ReactNode;
  className?: string;
  children?: ReactNode;
}) {
  return (
    <section className={cn("flex flex-col gap-1.5 border-b px-3 py-3", className)}>
      <header className="flex h-5 items-center justify-between">
        <h3 className="font-medium">{title}</h3>
        {actions}
      </header>
      {children}
    </section>
  );
}
