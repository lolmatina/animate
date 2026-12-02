import { Spline } from "lucide-react";

import { Toggle } from "@/shared/ui";

import { setViewOptions, useViewOptions } from "../model/options";

/** Shows or hides the Curves panel (also in the View menu). */
export function CurvesToggle() {
  const { curves } = useViewOptions();
  return (
    <Toggle
      size="sm"
      variant="outline"
      className="h-7 gap-1.5 px-2 text-xs"
      pressed={curves}
      onPressedChange={(v) => setViewOptions({ curves: v })}
      aria-label="Curves panel"
      title="Curves panel"
    >
      <Spline className="size-3.5" />
      Curves
    </Toggle>
  );
}
